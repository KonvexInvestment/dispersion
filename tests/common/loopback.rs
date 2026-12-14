//! Test-only, one-connection TWS protocol fixture. No account, external host,
//! broker port or application state is used. Only market data messages can pass.
use super::*;
use crate::{
    common::fixture,
    report::{analyze, mark_frozen},
};
use prost::Message;
use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
};

// Minimal fields used by the TWS protobuf frames in these tests. Unknown
// fields are skipped by prost. Nothing here is linked into a production build.
#[derive(Message, Clone, PartialEq)]
struct Instrument {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(string, tag = "2")]
    symbol: String,
    #[prost(string, tag = "3")]
    kind: String,
    #[prost(string, tag = "4")]
    date: String,
    #[prost(double, tag = "5")]
    strike: f64,
    #[prost(string, tag = "6")]
    right: String,
    #[prost(double, tag = "7")]
    multiplier: f64,
    #[prost(string, tag = "11")]
    local: String,
    #[prost(string, tag = "12")]
    class: String,
}
#[derive(Message)]
struct Subscription {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(message, required, tag = "2")]
    contract: Instrument,
    #[prost(string, tag = "3")]
    ticks: String,
    #[prost(bool, tag = "5")]
    paid_snapshot: bool,
}
#[derive(Message)]
struct Compute {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(message, required, tag = "2")]
    contract: Instrument,
    #[prost(double, tag = "3")]
    iv: f64,
    #[prost(double, tag = "4")]
    spot: f64,
}
#[derive(Message)]
struct Hours {
    #[prost(string, tag = "12")]
    zone: String,
    #[prost(string, tag = "14")]
    liquid: String,
}
#[derive(Message)]
struct Underlying {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(message, required, tag = "2")]
    contract: Instrument,
    #[prost(message, required, tag = "3")]
    details: Hours,
}
#[derive(Message)]
struct Code {
    #[prost(int32, tag = "1")]
    id: i32,
}
#[derive(Message)]
struct ModeChange {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(int32, tag = "2")]
    mode: i32,
}
#[derive(Message)]
struct Price {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(int32, tag = "2")]
    field: i32,
    #[prost(double, tag = "3")]
    value: f64,
    #[prost(string, tag = "4")]
    size: String,
}
#[derive(Message)]
struct Size {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(int32, tag = "2")]
    field: i32,
    #[prost(string, tag = "3")]
    value: String,
}
#[derive(Message)]
struct Greeks {
    #[prost(int32, tag = "1")]
    id: i32,
    #[prost(int32, tag = "2")]
    field: i32,
    #[prost(double, tag = "4")]
    iv: f64,
    #[prost(double, tag = "5")]
    delta: f64,
    #[prost(double, tag = "6")]
    price: f64,
    #[prost(double, tag = "8")]
    gamma: f64,
    #[prost(double, tag = "9")]
    vega: f64,
    #[prost(double, tag = "10")]
    theta: f64,
    #[prost(double, tag = "11")]
    spot: f64,
}
fn read(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length)?;
    let len = u32::from_be_bytes(length) as usize;
    assert!((1..=64_000).contains(&len));
    let mut v = vec![0; len];
    stream.read_exact(&mut v)?;
    Ok(v)
}
fn write(stream: &mut TcpStream, packet: &[u8]) -> Result<()> {
    stream.write_all(&(packet.len() as u32).to_be_bytes())?;
    stream.write_all(packet)?;
    Ok(())
}
fn send(stream: &mut TcpStream, code: i32, m: impl Message) -> Result<()> {
    let mut bytes = (200 + code).to_be_bytes().to_vec();
    m.encode(&mut bytes)?;
    write(stream, &bytes)
}
#[derive(Default, Debug)]
struct Seen {
    calendars: usize,
    oi: usize,
    quotes: usize,
    calculations: usize,
    modes: Vec<i32>,
}

fn serve(socket: TcpListener, expected: Vec<Pair>, delayed: bool) -> Result<Seen> {
    let (mut link, peer) = socket.accept()?;
    ensure!(peer.ip().is_loopback(), "Interner Test benötigt Loopback");
    drop(socket);
    link.set_read_timeout(Some(Duration::from_secs(12)))?;
    link.set_nodelay(true)?;
    let mut preamble = [0; 4];
    link.read_exact(&mut preamble)?;
    assert_eq!(&preamble, b"API\0");
    assert!(read(&mut link)?.starts_with(b"v"));
    write(&mut link, b"228\x0020261213 12:00:00 EST\0")?;
    let mut seen = Seen::default();
    let mut mode = 1;
    let tomorrow = (Utc::now().date_naive() + chrono::Days::new(2))
        .format("%Y%m%d")
        .to_string();
    loop {
        let packet = match read(&mut link) {
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
                ) =>
            {
                break;
            }
            r => r?,
        };
        let code = i32::from_be_bytes(packet[..4].try_into().unwrap()) - 200;
        let payload = &packet[4..];
        match code {
            71 => {
                send(&mut link, 9, Code { id: 101 })?;
                write(&mut link, b"\0\0\0\xd7\x0a\x04TEST")?;
            }
            9 => {
                let Subscription { id, contract, .. } = Subscription::decode(payload)?;
                assert!(expected.iter().any(|p| p.symbol == contract.symbol));
                let (zone, hours) = if contract.symbol == "SPX" {
                    ("US/Central", ("0830", "1515"))
                } else {
                    ("US/Eastern", ("0930", "1600"))
                };
                let details = Hours {
                    zone: zone.into(),
                    liquid: format!("{tomorrow}:{}-{tomorrow}:{}", hours.0, hours.1),
                };
                send(
                    &mut link,
                    10,
                    Underlying {
                        id,
                        contract,
                        details,
                    },
                )?;
                send(&mut link, 52, Code { id })?;
                seen.calendars += 1;
            }
            59 => {
                mode = Code::decode(payload)?.id;
                assert!(matches!(mode, 1 | 2));
                seen.modes.push(mode);
            }
            1 => {
                let Subscription {
                    id,
                    contract: c,
                    ticks,
                    paid_snapshot,
                } = Subscription::decode(payload)?;
                assert!(!paid_snapshot);
                let pair = expected.iter().find(|p| p.symbol == c.symbol).unwrap();
                let call = c.right == "C";
                assert!(call || c.right == "P");
                let leg = if call { &pair.call } else { &pair.put };
                assert_eq!(c.kind, "OPT");
                assert_eq!(c.local, leg.local);
                assert_eq!(c.id, leg.id);
                assert_eq!(c.class, pair.class);
                assert_eq!(c.strike, pair.strike);
                assert_eq!(c.date, pair.expiry.format("%Y%m%d").to_string());
                assert_eq!(c.multiplier, 100.);
                send(
                    &mut link,
                    58,
                    ModeChange {
                        id,
                        mode: if delayed { 3 } else { mode },
                    },
                )?;
                if delayed {
                    continue;
                }
                if mode == 1 {
                    assert_eq!(ticks, "101");
                    let field = if call { 27 } else { 28 };
                    send(
                        &mut link,
                        2,
                        Size {
                            id,
                            field: 55 - field,
                            value: "0".into(),
                        },
                    )?;
                    send(
                        &mut link,
                        2,
                        Size {
                            id,
                            field,
                            value: (leg.oi + 2).to_string(),
                        },
                    )?;
                    seen.oi += 1;
                    if seen.modes.len() == 1 && seen.calendars > 0 {
                        continue;
                    }
                } else {
                    assert!(ticks.is_empty());
                }
                for (field, v) in [(1, leg.bid), (2, leg.ask)] {
                    send(
                        &mut link,
                        1,
                        Price {
                            id,
                            field,
                            value: v + 0.07,
                            size: "2".into(),
                        },
                    )?;
                }
                send(
                    &mut link,
                    21,
                    Greeks {
                        id,
                        field: 13,
                        iv: leg.iv,
                        delta: leg.delta,
                        price: leg.model + 0.07,
                        gamma: leg.gamma,
                        vega: leg.vega * 1.01,
                        theta: leg.theta,
                        spot: leg.spot,
                    },
                )?;
                seen.quotes += 1;
            }
            55 => {
                let Compute {
                    id,
                    contract: c,
                    iv,
                    spot,
                } = Compute::decode(payload)?;
                let p = expected.iter().find(|p| p.symbol == c.symbol).unwrap();
                let t = if c.right == "C" { &p.call } else { &p.put };
                assert_eq!(t.id, c.id);
                assert_eq!(t.local, c.local);
                assert_eq!(p.strike, c.strike);
                let ds = spot - t.spot;
                let dv = 100. * (iv - t.iv);
                let vega = if p.symbol == "SPX" && dv > 0. {
                    t.vega * 1.078
                } else {
                    t.vega
                };
                let price = t.model + ds * t.delta + dv * t.vega + ds * dv * 0.01;
                assert!(price > 0.);
                send(
                    &mut link,
                    21,
                    Greeks {
                        id,
                        field: 53,
                        iv,
                        delta: t.delta,
                        price,
                        gamma: t.gamma,
                        vega,
                        theta: t.theta,
                        spot,
                    },
                )?;
                seen.calculations += 1;
            }
            2 | 57 | 106 => {}
            _ => bail!("Unerwarteter API-Aufruf {code}"),
        }
    }
    Ok(seen)
}

async fn start(pairs: &[Pair], delayed: bool) -> Result<(Feed, thread::JoinHandle<Result<Seen>>)> {
    let socket = TcpListener::bind(("127.0.0.1", 0))?;
    let port = socket.local_addr()?.port();
    let input = pairs.to_vec();
    let mock = thread::spawn(move || serve(socket, input, delayed));
    let client = timeout(
        Duration::from_secs(5),
        Client::connect(&format!("127.0.0.1:{port}"), 100),
    )
    .await??;
    let link = client.link_state();
    let feed = Feed {
        client,
        port,
        epoch: link.epoch,
        session: link.session,
    };
    Ok((feed, mock))
}

#[tokio::test]
async fn wire_fixed_frozen_and_realtime_reprice_only_identical_contracts() -> Result<()> {
    for count in [10, 15] {
        let mut s = fixture();
        let today = Utc::now().date_naive();
        s.captured = Utc::now().timestamp() - 120;
        s.expiry = today + chrono::Days::new(30);
        for p in &mut s.pairs {
            p.expiry = s.expiry;
            let len = p.history.len();
            for (i, d) in p.history.iter_mut().enumerate() {
                d.date = today - chrono::Days::new((len - i) as u64);
            }
            p.call.received = s.captured;
            p.put.received = s.captured;
            p.oi_time = s.captured;
        }
        let plan = Settings {
            count,
            ..Default::default()
        };
        let base = analyze(&s, &plan, None, None)?;
        let pinned = base.book.holdings();
        let pairs: Vec<_> = s
            .pairs
            .iter()
            .filter(|p| pinned.iter().any(|h| h.call == p.call.id))
            .cloned()
            .collect();
        let n = 2 * pairs.len();
        let (feed, mock) = start(&pairs, false).await?;
        let results = async {
            let quotes = feed.check_fixed(pairs.clone()).await?;
            assert!(quotes.frozen);
            s.sessions = quotes.sessions;
            assert_eq!(s.sessions[0].close - s.sessions[0].open, 23_400);
            let r = mark_frozen(&s, &plan, &quotes.pairs, &pinned, quotes.captured)?;
            let raw = feed.live_batch(pairs.clone()).await?;
            let live = analyze(&s, &plan, Some(&raw), Some(&pinned))?;
            for update in [&r, &live] {
                let change = crate::pnl::attribute(&base.book, &update.book, false)?;
                let expected_mid: f64 = pinned.iter().map(|h| f64::from(h.qty) * 2. * 7.).sum();
                assert!((change.total.mid - expected_mid).abs() < 1e-7);
                assert!((change.total.model - expected_mid).abs() < 1e-7);
                assert!(
                    (change.total.bid_ask() - (expected_mid - 2. * base.book.crossing)).abs()
                        < 1e-7
                );
                assert!(change.total.theta.is_none());
                assert!(update.book.holdings().iter().all(|h| pinned.contains(h)));
                for row in &update.book.rows {
                    let old = base
                        .book
                        .rows
                        .iter()
                        .find(|r| r.symbol == row.symbol)
                        .unwrap();
                    assert_eq!(row.oi, old.oi + 2);
                    assert_eq!(row.call.bid, old.call.bid + 0.07);
                    assert_eq!(row.put.ask, old.put.ask + 0.07);
                    assert_eq!(row.call.vega, old.call.vega * 1.01);
                    assert_eq!(row.put.delta, old.put.delta);
                }
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        feed.close().await;
        drop(feed);
        let seen = mock.join().unwrap()?;
        results?;
        assert_eq!(seen.calendars, count + 1);
        assert_eq!(seen.modes, vec![1, 2, 1]);
        assert_eq!((seen.oi, seen.quotes), (2 * n, 2 * n));
        println!("{count} Aktien · lokale Testdaten · {seen:?}");
    }
    Ok(())
}

#[tokio::test]
async fn wire_delayed_cannot_complete_a_live_leg() -> Result<()> {
    let snap = fixture();
    let pair = &snap.pairs[0];
    let (feed, mock) = start(std::slice::from_ref(pair), true).await?;
    let result = feed.live_leg(pair, OptionRight::Call, &pair.call).await;
    feed.close().await;
    drop(feed);
    mock.join().unwrap()?;
    assert!(format!("{:#}", result.unwrap_err()).contains("Kein Echtzeitfeed"));
    Ok(())
}

#[tokio::test]
async fn wire_repricing_attributes_the_interaction_and_reduces_the_projected_factor() -> Result<()>
{
    use crate::shock::{Response, Shock};
    let snap = fixture();
    let plan = Settings::default();
    let start_book = analyze(&snap, &plan, None, None)?.book;
    let holdings = start_book.holdings();
    let (feed, mock) = start(&snap.pairs, false).await?;
    let shock = Shock {
        spot: 0.1,
        vol: 1.,
        stress: false,
    };
    let result = Response::calculate(&feed, &start_book, snap.expiry, shock, &plan).await;
    feed.close().await;
    drop(feed);
    let seen = mock.join().unwrap()?;
    let response = result?;
    assert_eq!(seen.calculations, 4 * 22);
    assert_eq!(start_book.holdings(), holdings);
    assert!(response.after_pct.unwrap().abs() > plan.tolerance);
    assert!((response.iv_only - start_book.residual).abs() < 0.0001);
    assert!((response.spot_only + response.delta_hedge).abs() < 0.0001);
    assert!(response.interaction.abs() > 0.01);
    assert!((response.interaction - response.nonlinear).abs() < 0.0001);
    let options = response.corrections.unwrap();
    let cost = options.cost.unwrap();
    let reserve = options.buffer.unwrap();
    assert!(cost.available() && reserve.available());
    assert_eq!(holdings[0], cost.holdings[0]);
    assert!(cost.pct.abs() <= plan.tolerance);
    assert!(reserve.pct.abs() <= plan.tolerance * 0.5);
    assert!(cost.crossing <= reserve.crossing);
    Ok(())
}
