//! IBKR boundary. This module has no account, order or execution endpoints.
use crate::{market::*, selection::Settings};
use anyhow::{Context, Result, bail, ensure};
use chrono::{Datelike, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::America::New_York;
use futures::stream;
use futures::{StreamExt, TryStreamExt};
use ibapi::{
    Client,
    contracts::{
        Contract, ContractDetails, ExpirationDate, OptionChain, OptionComputation, OptionRight,
        SecurityType, TradingSession, tick_types::TickType,
    },
    market_data::{
        MarketDataType, TradingHours,
        historical::{BarSize, ToDuration, WhatToShow},
        realtime::{GenericTick, TickTypes},
    },
    notices::{ConnectivityStatus, TwsLink},
    subscriptions::SubscriptionItem,
};
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::Mutex,
    time::{Instant, sleep_until, timeout},
};

pub type Progress<'a> = &'a (dyn Fn(&str, usize, usize) + Sync);

#[cfg(test)]
#[path = "../tests/common/tws.rs"]
mod tws_test;
#[cfg(test)]
#[path = "../tests/common/loopback.rs"]
mod wire_test;

pub fn in_window() -> bool {
    let now = Utc::now().with_timezone(&New_York);
    now.weekday().number_from_monday() <= 5
        && (570..960).contains(&(now.hour() * 60 + now.minute()))
}
fn regular_hours(details: &ContractDetails) -> Result<Vec<Session>> {
    // IB uses wall-clock times in the contract's own zone. SPX commonly
    // reports US/Central, whereas US stocks report US/Eastern.
    let zone = details
        .time_zone_id
        .parse::<chrono_tz::Tz>()
        .map_err(|_| anyhow::anyhow!("Unbekannte IB-Zeitzone {}", details.time_zone_id))?;
    let mut out = vec![];
    for session in details.liquid_sessions()? {
        if let TradingSession::Open { start, end } = session {
            let mut times = [0; 2];
            for (i, t) in [start, end].into_iter().enumerate() {
                let dt = zone
                    .with_ymd_and_hms(
                        t.year(),
                        t.month() as u32,
                        t.day() as u32,
                        t.hour() as u32,
                        t.minute() as u32,
                        t.second() as u32,
                    )
                    .single()
                    .context("IB-Sitzung zeitlich nicht eindeutig")?;
                times[i] = dt.timestamp();
            }
            ensure!(times[0] < times[1], "IB-Sitzung ohne positive Dauer");
            out.push(Session {
                open: times[0],
                close: times[1],
            });
        }
    }
    out.sort_by_key(|s| s.open);
    ensure!(!out.is_empty(), "Kein IB-Handelskalender");
    Ok(out)
}
fn intersect(left: &[Session], right: &[Session]) -> Vec<Session> {
    let mut both = vec![];
    for a in left {
        for b in right {
            let open = a.open.max(b.open);
            let close = a.close.min(b.close);
            if open < close {
                both.push(Session { open, close });
            }
        }
    }
    both
}
pub fn check_port(port: u16) -> Result<()> {
    ensure!(
        [7496, 7497, 4001, 4002].contains(&port),
        "Unbekannter TWS-/Gateway-Port"
    );
    Ok(())
}
pub struct Feed {
    client: Client,
    port: u16,
    epoch: u64,
    session: u64,
}
struct Search {
    symbol: String,
    sector: String,
    spot: f64,
    history: Vec<Day>,
    contracts: Vec<(Contract, Contract)>,
    sessions: Vec<Session>,
}
struct Interest {
    call: Contract,
    put: Contract,
    call_oi: u32,
    put_oi: u32,
    received: i64,
}
struct Screen {
    search: Search,
    ranked: Vec<Interest>,
    checked: usize,
}

fn underlying(sym: &str) -> Contract {
    if sym == "SPX" {
        Contract::index("SPX")
            .on_exchange("CBOE")
            .in_currency("USD")
            .build()
    } else {
        Contract::stock(sym).build()
    }
}
fn format_expiry(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}
fn expiry(d: NaiveDate) -> Result<ExpirationDate> {
    Ok(ExpirationDate::new(
        d.year() as u16,
        d.month() as u8,
        d.day() as u8,
    )?)
}
fn oi_matches(right: OptionRight, t: TickType) -> bool {
    matches!(
        (right, t),
        (OptionRight::Call, TickType::OptionCallOpenInterest)
            | (OptionRight::Put, TickType::OptionPutOpenInterest)
    )
}
fn oi_value(right: OptionRight, t: TickType, size: f64) -> Option<u32> {
    (oi_matches(right, t) && (0.0..1e9).contains(&size) && size.fract() == 0.)
        .then_some(size as u32)
}
#[derive(Default)]
struct Quote {
    mode: Option<MarketDataType>,
    bid: Option<f64>,
    ask: Option<f64>,
    model: Option<OptionComputation>,
    interest: Option<u32>,
}
impl Quote {
    fn live_tick(&mut self, c: &Contract, tick: TickTypes, start: i64) -> Result<Option<Leg>> {
        let right = c.right.context("Optionsrecht fehlt")?;
        match tick {
            TickTypes::MarketDataType(kind) if kind != MarketDataType::Realtime => {
                bail!("Kein Echtzeitfeed für {}", c.local_symbol)
            }
            TickTypes::Size(v) if oi_matches(right, v.tick_type) => {
                self.interest = oi_value(right, v.tick_type, v.size);
            }
            TickTypes::Price(ref p)
                if matches!(p.tick_type, TickType::Bid | TickType::Ask)
                    && (p.attributes.pre_open || p.attributes.past_limit) =>
            {
                bail!("Unausführbarer Kurs")
            }
            TickTypes::PriceSize(ref p)
                if matches!(p.price_tick_type, TickType::Bid | TickType::Ask)
                    && (p.attributes.pre_open || p.attributes.past_limit) =>
            {
                bail!("Unausführbarer Kurs")
            }
            other => self.update(other)?,
        }
        Ok(self
            .interest
            .and_then(|oi| self.leg(c, oi, false))
            .map(|mut l| {
                // Conservatively date all inputs to the start of this request.
                l.received = start;
                l
            }))
    }
    fn price(&mut self, kind: TickType, price: f64) {
        match kind {
            TickType::Bid => self.bid = Some(price),
            TickType::Ask => self.ask = Some(price),
            _ => {}
        }
    }
    fn update(&mut self, t: TickTypes) -> Result<()> {
        match t {
            TickTypes::MarketDataType(m) => {
                ensure!(
                    matches!(m, MarketDataType::Realtime | MarketDataType::Frozen),
                    "Kein Live-/Frozen-Abo"
                );
                if self.mode != Some(m) {
                    *self = Self {
                        mode: Some(m),
                        ..Self::default()
                    };
                }
            }
            TickTypes::OptionComputation(c) if c.tick_type == TickType::ModelOption => {
                self.model = Some(c)
            }
            TickTypes::Price(p) => self.price(p.tick_type, p.price),
            TickTypes::PriceSize(p) => self.price(p.price_tick_type, p.price),
            TickTypes::Generic(g) if g.tick_type == TickType::Halted && g.value > 0. => {
                bail!("Handel ausgesetzt")
            }
            _ => {}
        }
        Ok(())
    }
    fn leg(&self, c: &Contract, oi: u32, frozen: bool) -> Option<Leg> {
        if self.mode
            != Some(if frozen {
                MarketDataType::Frozen
            } else {
                MarketDataType::Realtime
            })
        {
            return None;
        }
        let m = self.model.as_ref()?;
        let l = Leg {
            id: c.contract_id,
            local: c.local_symbol.clone(),
            oi,
            bid: self.bid?,
            ask: self.ask?,
            iv: m.implied_volatility?,
            delta: m.delta?,
            gamma: m.gamma?,
            theta: m.theta?,
            vega: m.vega?,
            spot: m.underlying_price?,
            model: m.option_price?,
            received: Utc::now().timestamp(),
        };
        l.valid(c.right? == OptionRight::Call).then_some(l)
    }
}
impl Feed {
    pub async fn connect(port: u16, id: i32) -> Result<Self> {
        check_port(port)?;
        let client = timeout(
            Duration::from_secs(10),
            Client::connect(&format!("127.0.0.1:{port}"), id),
        )
        .await
        .context("TWS antwortet nicht. Anmeldung und API-Zugriff prüfen.")?
        .map_err(|e| match e {
            ibapi::Error::Io(ref io) if io.kind() == std::io::ErrorKind::ConnectionRefused => {
                anyhow::anyhow!(
                    "Port {port} geschlossen. Anmeldung in TWS oder Gateway und Socket-API prüfen."
                )
            }
            e => {
                anyhow::anyhow!(e).context(format!("TWS/Gateway auf Port {port} nicht erreichbar"))
            }
        })?;
        let link = client.link_state();
        Ok(Self {
            client,
            port,
            epoch: link.epoch,
            session: link.session,
        })
    }
    pub async fn close(&self) {
        self.client.disconnect().await;
    }
    fn healthy(&self) -> Result<()> {
        let l = self.client.link_state();
        ensure!(
            self.client.is_connected()
                && !matches!(l.tws, TwsLink::Lost { .. })
                && self.epoch == l.epoch
                && self.session == l.session,
            "IB-Verbindungswechsel während der Abfrage"
        );
        ensure!(
            !l.farms
                .iter()
                .any(|f| f.status == ConnectivityStatus::Broken),
            "IB-Datenfarm getrennt"
        );
        Ok(())
    }
    async fn pace(&self) {
        // The monitor, calendar and broker repricer may use separate client
        // IDs at the same time. Share a 16 requests/s allowance across them.
        static NEXT: Mutex<Option<Instant>> = Mutex::const_new(None);
        let mut next = NEXT.lock().await;
        if let Some(at) = *next {
            sleep_until(at).await;
        }
        *next = Some(Instant::now() + Duration::from_millis(63));
    }
    async fn history(&self, c: &Contract, kind: WhatToShow) -> Result<BTreeMap<NaiveDate, f64>> {
        self.pace().await;
        let h = timeout(
            Duration::from_secs(35),
            self.client
                .historical_data(c, BarSize::Day)
                .trading_hours(TradingHours::Regular)
                .duration(1.years())
                .what_to_show(kind)
                .fetch(),
        )
        .await??;
        let mut out = BTreeMap::new();
        for b in h.bars {
            let day = NaiveDate::parse_from_str(&b.date.to_string(), "%Y%m%d")?;
            if b.close > 0. && b.close < 1e6 {
                out.insert(day, b.close);
            }
        }
        Ok(out)
    }
    async fn underlying_details(&self, sym: &str) -> Result<ContractDetails> {
        let c = underlying(sym);
        self.pace().await;
        let details = timeout(
            Duration::from_secs(12),
            self.client.contract_details(&c).fetch(),
        )
        .await
        .context("Basiswert-Timeout")??;
        ensure!(details.len() == 1, "Basiswert mehrdeutig");
        Ok(details.into_iter().next().unwrap())
    }
    async fn chains(&self, sym: &str) -> Result<(Vec<OptionChain>, Vec<Session>, String)> {
        let c = underlying(sym);
        let detail = self.underlying_details(sym).await?;
        let uid = detail.contract.contract_id;
        let hours = regular_hours(&detail)?;
        self.pace().await;
        let chains = timeout(
            Duration::from_secs(15),
            self.client
                .option_chain(sym, c.security_type.clone().unwrap(), uid)
                .fetch(),
        )
        .await
        .context("Ketten-Timeout")??;
        Ok((
            chains
                .into_iter()
                .filter(|o| {
                    o.trading_class == option_class(sym)
                        && o.multiplier == "100"
                        && o.underlying_contract_id == uid
                })
                .collect(),
            hours,
            detail.industry.trim().to_owned(),
        ))
    }
    async fn bars(&self, sym: &str) -> Result<(f64, Vec<Day>)> {
        let c = underlying(sym);
        let prices = self
            .history(&c, WhatToShow::Trades)
            .await
            .context("Tageskurse")?;
        let spot = *prices.last_key_value().context("Kein Schlusskurs")?.1;
        let iv = match self.history(&c, WhatToShow::OptionImpliedVolatility).await {
            Err(e) if e.is::<tokio::time::error::Elapsed>() => self
                .history(&c, WhatToShow::OptionImpliedVolatility)
                .await
                .context("30T-IV, zweiter Versuch")?,
            result => result.context("30T-IV")?,
        };
        let now = Utc::now().with_timezone(&New_York);
        let history: Vec<_> = prices
            .into_iter()
            .filter_map(|(date, close)| {
                if date > now.date_naive() || (date == now.date_naive() && now.hour() < 17) {
                    return None;
                }
                let vol = *iv.get(&date)?;
                (vol < 5.).then_some(Day {
                    date,
                    close,
                    iv: vol,
                })
            })
            .collect();
        ensure!(
            history.len() >= 101,
            "Zu wenige gemeinsame Kurs- und IV-Tage"
        );
        Ok((spot, history))
    }
    async fn find(
        &self,
        sym: &str,
        sector: &str,
        d: NaiveDate,
        cached: Option<(f64, &[Day])>,
    ) -> Result<Search> {
        let (spot, history) = match cached {
            Some((spot, data)) => (spot, data.to_vec()),
            None => self.bars(sym).await?,
        };
        let class = option_class(sym);
        let (chains, sessions, industry) = self.chains(sym).await?;
        let sector = if sector.is_empty() {
            industry.as_str()
        } else {
            sector
        };
        ensure!(
            !sector.is_empty() || history.is_empty(),
            "IB liefert keine Sektorzuordnung"
        );
        let expiry_text = format_expiry(d);
        let mut strikes: Vec<_> = chains
            .into_iter()
            .filter(|o| o.expirations.iter().any(|e| e.to_string() == expiry_text))
            .flat_map(|o| o.strikes)
            .filter(|k| (k / spot - 1.).abs() <= 0.05)
            .collect();
        strikes.sort_by(|a, b| a.total_cmp(b));
        strikes.dedup();
        // secDefOptParams is a superset. Favor round price increments, then
        // require OI for each right and resolve exact conIds before pricing.
        let distance = |v: f64| {
            let inc = if sym == "SPX" {
                50.
            } else if spot > 50. {
                5.
            } else {
                1.
            };
            (v - spot).abs()
                + if (v % inc).abs() < 0.0001 {
                    0.
                } else {
                    inc * 0.7
                }
        };
        strikes.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        // A liquid PM strike can sit outside the central 3 % even on
        // a monthly expiry. Preserve the full allowed 5 % for the index.
        strikes.truncate(if sym == "SPX" { 200 } else { 7 });
        let mut contracts = vec![];
        for k in strikes {
            let call = Contract::call(sym)
                .trading_class(class)
                .strike(k)
                .expires(expiry(d)?)
                .build()?;
            let put = Contract::put(sym)
                .trading_class(class)
                .strike(k)
                .expires(expiry(d)?)
                .build()?;
            contracts.push((call, put));
        }
        ensure!(
            !contracts.is_empty(),
            "Kein gelistetes {class}-Paar bei ±5 % für {d}"
        );
        Ok(Search {
            symbol: sym.into(),
            sector: sector.into(),
            spot,
            history,
            contracts,
            sessions,
        })
    }
    async fn interest(&self, c: &Contract) -> Result<u32> {
        let right = c.right.context("Optionsrecht fehlt")?;
        self.pace().await;
        let mut s = self
            .client
            .market_data(c)
            .generic_ticks([GenericTick::OPTION_OPEN_INTEREST])
            .subscribe()
            .await?;
        timeout(Duration::from_secs(4), async {
            let mut realtime = false;
            while let Some(t) = s.next().await {
                match t? {
                    SubscriptionItem::Data(TickTypes::Size(v)) if realtime => {
                        if let Some(n) = oi_value(right, v.tick_type, v.size) {
                            return Ok(n);
                        }
                    }
                    SubscriptionItem::Data(TickTypes::MarketDataType(m)) => {
                        ensure!(
                            m == MarketDataType::Realtime,
                            "Kein regulärer Feed für das Open Interest"
                        );
                        realtime = true;
                    }
                    SubscriptionItem::Gap(_) => bail!("OI-Datenlücke"),
                    _ => {}
                }
            }
            bail!("OI-Stream beendet")
        })
        .await
        .context("Tick 101 fehlt")?
    }
    async fn screen(&self, mut search: Search, min_oi: u32) -> Result<Screen> {
        let checked = search.contracts.len();
        let mut ranked = Vec::new();
        let mut last = None;
        let spot = search.spot;
        let jobs = std::mem::take(&mut search.contracts);
        let mut jobs = stream::iter(jobs)
            .map(|(call, put)| async move {
                let received = Utc::now().timestamp();
                let (call_oi, put_oi) =
                    tokio::try_join!(self.interest(&call), self.interest(&put))?;
                Ok::<_, anyhow::Error>(Interest {
                    call,
                    put,
                    call_oi,
                    put_oi,
                    received,
                })
            })
            .buffered(if search.symbol == "SPX" && checked > 24 {
                6
            } else {
                1
            });
        while let Some(value) = jobs.next().await {
            match value {
                Ok(pair) if pair.call_oi.min(pair.put_oi) > 0 => ranked.push(pair),
                Err(e) => last = Some(e),
                _ => {}
            }
        }
        if ranked.is_empty() {
            return Err(last.unwrap_or_else(|| anyhow::anyhow!("Kein beidseitiges Open Interest")));
        }
        let score = |r: &Interest| {
            let oi = r.call_oi.min(r.put_oi);
            let proximity = (r.call.strike.unwrap() / spot - 1.).abs();
            (oi >= min_oi, (oi as f64).ln() - 36. * proximity)
        };
        ranked.sort_by(|a, b| {
            let (ok_a, score_a) = score(a);
            let (ok_b, score_b) = score(b);
            ok_b.cmp(&ok_a).then(score_b.total_cmp(&score_a))
        });
        Ok(Screen {
            search,
            ranked,
            checked,
        })
    }
    async fn quote(&self, c: &Contract, oi: u32, frozen: bool) -> Result<Leg> {
        self.pace().await;
        let mut s = self.client.market_data(c).subscribe().await?;
        let mut q = Quote::default();
        timeout(Duration::from_secs(6), async {
            while let Some(t) = s.next().await {
                match t? {
                    SubscriptionItem::Data(v) => q.update(v)?,
                    SubscriptionItem::Gap(_) => bail!("Kurslücke"),
                    _ => {}
                }
                if let Some(leg) = q.leg(c, oi, frozen) {
                    return Ok(leg);
                }
            }
            bail!("Kursstream beendet")
        })
        .await
        .with_context(|| format!("Bid/Ask oder Tick 13 fehlt ({:?})", q.mode))?
    }
    async fn qualify(&self, c: &Contract) -> Result<Contract> {
        self.pace().await;
        let mut details = timeout(
            Duration::from_secs(10),
            self.client.contract_details(c).fetch(),
        )
        .await
        .context("Kontrakt-Timeout")??;
        ensure!(details.len() == 1, "Optionskontrakt mehrdeutig");
        let o = details.remove(0).contract;
        ensure!(
            o.contract_id > 0
                && o.multiplier == Some(MULT)
                && o.trading_class == c.trading_class
                && o.symbol == c.symbol
                && o.currency == "USD"
                && o.security_type == Some(SecurityType::Option)
                && o.strike == c.strike
                && o.last_trade_date_or_contract_month == c.last_trade_date_or_contract_month
                && o.right == c.right,
            "IB-Kontrakt weicht ab"
        );
        Ok(o)
    }
    async fn price(
        &self,
        screen: Screen,
        d: NaiveDate,
        frozen: bool,
        limits: &Settings,
    ) -> Result<Pair> {
        let Search {
            symbol,
            sector,
            history,
            ..
        } = screen.search;
        let mut last = anyhow::anyhow!("Keine Quotes");
        let mut best: Option<Pair> = None;
        for r in screen.ranked.into_iter().take(7) {
            if best.is_some() && r.call_oi.min(r.put_oi) < limits.required_oi(&symbol) {
                break;
            }
            let (c, p) = match tokio::try_join!(self.qualify(&r.call), self.qualify(&r.put)) {
                Ok(pair) => pair,
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            match tokio::try_join!(
                self.quote(&c, r.call_oi, frozen),
                self.quote(&p, r.put_oi, frozen)
            ) {
                Ok((call, put)) => {
                    let pair = Pair {
                        symbol: symbol.clone(),
                        sector: sector.clone(),
                        class: r.call.trading_class,
                        strike: r.call.strike.unwrap(),
                        call,
                        put,
                        history: history.clone(),
                        expiry: d,
                        frozen,
                        oi_time: r.received,
                        strikes_checked: screen.checked,
                    };
                    if let Err(e) = pair.validate() {
                        last = e;
                        continue;
                    }
                    if (pair.strike / pair.spot() - 1.).abs() > 0.05 {
                        last = anyhow::anyhow!("Strike > 5 % vom Spot entfernt");
                        continue;
                    }
                    if pair.spread() * 100. <= limits.max_spread {
                        return Ok(pair);
                    }
                    if best.as_ref().is_none_or(|b| b.spread() > pair.spread()) {
                        best = Some(pair);
                    }
                }
                Err(e) => last = e,
            }
        }
        best.ok_or(last)
    }
    pub async fn scan(&self, d: NaiveDate, progress: Progress<'_>) -> Result<Snapshot> {
        self.scan_with(d, &Settings::default(), progress).await
    }
    pub async fn scan_with(
        &self,
        d: NaiveDate,
        limits: &Settings,
        progress: Progress<'_>,
    ) -> Result<Snapshot> {
        limits.validate()?;
        self.scan_names(d, crate::inputs::scan_names()?, limits, progress).await
    }
    pub async fn repair(&self, previous: &Snapshot, progress: Progress<'_>) -> Result<Snapshot> {
        // Only complete a frozen result within the same closed-market session.
        ensure!(
            previous.frozen
                && !in_window()
                && self.port == previous.port
                && (0..=3600).contains(&(Utc::now().timestamp() - previous.captured)),
            "Reparatur nur für aktuellen Frozen-Scan"
        );
        let all = crate::inputs::scan_names()?;
        let missing: Vec<_> = all
            .iter()
            .filter(|(s, _)| s == "SPX" || !previous.pairs.iter().any(|p| &p.symbol == s))
            .cloned()
            .collect();
        let mut next = self
            .scan_names(previous.expiry, missing, &Settings::default(), progress)
            .await?;
        ensure!(next.frozen, "Datenmodus gewechselt");
        next.total = all.len();
        if !previous.sessions.is_empty() {
            next.sessions = intersect(&next.sessions, &previous.sessions);
        }
        next.pairs.extend(
            previous
                .pairs
                .iter()
                .skip(1)
                .filter(|p| all.iter().any(|(s, _)| p.symbol == *s))
                .cloned(),
        );
        next.pairs
            .sort_by_key(|p| all.iter().position(|(s, _)| p.symbol == *s));
        next.validate()?;
        Ok(next)
    }
    async fn scan_names(
        &self,
        d: NaiveDate,
        names: Vec<(String, String)>,
        limits: &Settings,
        progress: Progress<'_>,
    ) -> Result<Snapshot> {
        let total = names.len();
        let mut issues = vec![];
        let mut searches = vec![];
        progress("Historie & Optionsketten", 0, total);
        // Historic daily bars cannot change during a closed weekend. Never
        // reuse option ticks, OI, or quotes when changing expiry.
        let prior = Snapshot::load().ok().filter(|s| {
            s.port == self.port
                && s.frozen
                && today().weekday().number_from_monday() >= 6
                && (0..=7200).contains(&(Utc::now().timestamp() - s.captured))
        });
        let mut jobs = stream::iter(names)
            .map(|(s, g)| {
                let cache = prior.as_ref().and_then(|v| {
                    v.pairs
                        .iter()
                        .find(|p| p.symbol == s)
                        .and_then(|p| p.history.last().map(|b| (b.close, p.history.as_slice())))
                });
                async move {
                    let result = self.find(&s, &g, d, cache).await;
                    (s, result)
                }
            })
            .buffered(6);
        while let Some((sym, v)) = jobs.next().await {
            match v {
                Ok(search) => searches.push(search),
                Err(e) if sym == "SPX" => return Err(e.context("SPXW")),
                Err(e) => {
                    eprintln!("{sym} {e:#}");
                    issues.push(Issue {
                        symbol: sym.clone(),
                        reason: format!("{e:#}"),
                    })
                }
            }
            progress(
                "Historie & Optionsketten",
                searches.len() + issues.len(),
                total,
            );
        }
        self.healthy()?;
        self.client
            .switch_market_data_type(MarketDataType::Realtime)
            .await?;
        let sessions = searches
            .iter()
            .skip(1)
            .fold(searches[0].sessions.clone(), |acc, s| {
                intersect(&acc, &s.sessions)
            });
        ensure!(!sessions.is_empty(), "Kein gemeinsames IB-Handelsfenster");
        let n = searches.len();
        let mut screens = vec![];
        progress("Open Interest", 0, n);
        let mut jobs = stream::iter(searches)
            .map(|s| async move {
                let min = limits.required_oi(&s.symbol);
                (s.symbol.clone(), self.screen(s, min).await)
            })
            .buffered(12);
        let mut done = 0;
        while let Some((sym, v)) = jobs.next().await {
            match v {
                Ok(screen) => screens.push(screen),
                Err(e) if sym == "SPX" => return Err(e.context("SPXW")),
                Err(e) => issues.push(Issue {
                    symbol: sym,
                    reason: format!("{e:#}"),
                }),
            }
            done += 1;
            progress("Open Interest", done, n);
        }
        self.healthy()?;
        let now = Utc::now().timestamp();
        let frozen = !in_window() || !sessions.iter().any(|s| s.contains(now));
        self.client
            .switch_market_data_type(if frozen {
                MarketDataType::Frozen
            } else {
                MarketDataType::Realtime
            })
            .await?;
        let n = screens.len();
        let mut pairs = vec![];
        progress("IB-Modell & Spreads", 0, n);
        let mut jobs = stream::iter(screens)
            .map(|s| async move {
                (
                    s.search.symbol.clone(),
                    self.price(s, d, frozen, limits).await,
                )
            })
            .buffered(12);
        let mut done = 0;
        while let Some((sym, v)) = jobs.next().await {
            match v {
                Ok(pair) => pairs.push(pair),
                Err(e) if sym == "SPX" => return Err(e.context("SPXW")),
                Err(e) => issues.push(Issue {
                    symbol: sym,
                    reason: format!("{e:#}"),
                }),
            }
            done += 1;
            progress("IB-Modell & Spreads", done, n);
        }
        self.healthy()?;
        let snap = Snapshot {
            version: self.client.server_version(),
            port: self.port,
            expiry: d,
            captured: Utc::now().timestamp(),
            total,
            frozen,
            pairs,
            issues,
            sessions,
        };
        snap.validate()?;
        Ok(snap)
    }
}

impl Feed {
    async fn live_leg(&self, p: &Pair, right: OptionRight, existing: &Leg) -> Result<Leg> {
        let c = exact_option(&p.symbol, &p.class, p.expiry, p.strike, right, existing)?;
        self.pace().await;
        let mut s = self
            .client
            .market_data(&c)
            .generic_ticks([GenericTick::OPTION_OPEN_INTEREST])
            .subscribe()
            .await?;
        let mut q = Quote::default();
        let started = Utc::now().timestamp();
        timeout(Duration::from_secs(8), async {
            while let Some(t) = s.next().await {
                match t? {
                    SubscriptionItem::Data(v) => {
                        if let Some(leg) = q.live_tick(&c, v, started)? {
                            return Ok(leg);
                        }
                    }
                    SubscriptionItem::Gap(_) => bail!("Kurslücke"),
                    _ => {}
                }
            }
            bail!("Stream beendet")
        })
        .await
        .context("Live-Daten unvollständig")?
    }
    pub async fn monitor(&self, pairs: Vec<Pair>) -> Result<Vec<Pair>> {
        ensure!(in_window(), "Außerhalb der gemeinsamen Börsenzeit");
        let out = self.live_batch(pairs).await?;
        ensure!(in_window(), "Sitzung beendet");
        Ok(out)
    }

    async fn live_batch(&self, pairs: Vec<Pair>) -> Result<Vec<Pair>> {
        self.healthy()?;
        self.client
            .switch_market_data_type(MarketDataType::Realtime)
            .await?;
        let mut jobs = stream::iter(pairs)
            .map(|p| async move {
                let (call, put) = tokio::try_join!(
                    self.live_leg(&p, OptionRight::Call, &p.call),
                    self.live_leg(&p, OptionRight::Put, &p.put)
                )
                .with_context(|| p.symbol.clone())?;
                let pair = Pair {
                    oi_time: call.received.min(put.received),
                    call,
                    put,
                    frozen: false,
                    ..p.clone()
                };
                pair.validate_mark()?;
                Ok::<_, anyhow::Error>(pair)
            })
            .buffered(12);
        let mut out = vec![];
        while let Some(job) = jobs.next().await {
            out.push(job?);
        }
        self.healthy()?;
        Ok(out)
    }
}

impl Feed {
    pub(crate) async fn calculate(
        &self,
        contract: &Contract,
        iv: f64,
        spot: f64,
    ) -> Result<OptionComputation> {
        self.healthy()?;
        self.pace().await;
        let result = timeout(
            Duration::from_secs(8),
            self.client.calculate_option_price(contract, iv, spot),
        )
        .await
        .context("Timeout bei IB-Neubewertung")??;
        self.healthy()?;
        Ok(result)
    }
}
pub(crate) fn exact_option(
    sym: &str,
    class: &str,
    d: NaiveDate,
    k: f64,
    right: OptionRight,
    leg: &Leg,
) -> Result<Contract> {
    let mut c = Contract::call(sym)
        .trading_class(class)
        .expires(expiry(d)?)
        .strike(k)
        .build()?;
    c.right = Some(right);
    c.contract_id = leg.id;
    c.local_symbol = leg.local.clone();
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ib_liquid_hours_cover_timezones_holidays_and_early_closes() {
        let hours = |zone: &str, text: &str| {
            regular_hours(&ContractDetails {
                time_zone_id: zone.to_string(),
                liquid_hours: text.split(';').map(str::to_string).collect(),
                ..Default::default()
            })
        };
        let spx = hours(
            "US/Central",
            "20261213:CLOSED;20261214:0830-20261214:1515;20261224:0830-20261224:1215",
        )
        .unwrap();
        let stock = hours(
            "US/Eastern",
            "20261213:CLOSED;20261214:0930-20261214:1600;20261224:0930-20261224:1300",
        )
        .unwrap();
        let common = intersect(&spx, &stock);
        assert_eq!(common, stock);
        assert_eq!(common.len(), 2);
        assert_eq!(
            common[0].open,
            Utc.with_ymd_and_hms(2026, 12, 14, 14, 30, 0)
                .unwrap()
                .timestamp()
        );
        assert!(common[0].contains(common[0].open));
        assert!(!common[0].contains(common[0].close));
        assert_eq!(common[1].close - common[1].open, 3 * 3600 + 1800);
        assert!(hours("Unknown/Zone", "20261214:0930-20261214:1600").is_err());
        assert!(hours("US/Eastern", "20261213:CLOSED").is_err());
    }
    #[test]
    fn other_rights_zero_never_overwrites_own_interest() {
        assert_eq!(
            oi_value(OptionRight::Call, TickType::OptionCallOpenInterest, 1324.),
            Some(1324)
        );
        assert_eq!(
            oi_value(OptionRight::Call, TickType::OptionPutOpenInterest, 0.),
            None
        );
        assert_eq!(
            oi_value(OptionRight::Put, TickType::OptionPutOpenInterest, 0.),
            Some(0)
        );
        assert_eq!(
            oi_value(OptionRight::Put, TickType::OptionCallOpenInterest, 100.),
            None
        );
        for size in [-1., 1.5, f64::MAX, f64::NAN] {
            assert!(oi_value(OptionRight::Put, TickType::OptionPutOpenInterest, size).is_none());
        }
    }
    #[test]
    fn mode_switch_discards_partial_data_and_delayed_feed_is_rejected() {
        let mut q = Quote::default();
        q.update(TickTypes::MarketDataType(MarketDataType::Realtime))
            .unwrap();
        q.price(TickType::Ask, 1.3);
        q.price(TickType::Bid, 1.2);
        q.update(TickTypes::MarketDataType(MarketDataType::Frozen))
            .unwrap();
        assert!(q.ask.is_none() && q.bid.is_none());
        for v in [
            MarketDataType::Delayed,
            MarketDataType::DelayedFrozen,
            MarketDataType::Unknown(6),
        ] {
            assert!(q.update(TickTypes::MarketDataType(v)).is_err());
        }
    }
    #[test]
    fn non_model_computation_is_ignored() {
        let mut q = Quote::default();
        for kind in [
            TickType::BidOption,
            TickType::AskOption,
            TickType::LastOption,
            TickType::DelayedModelOption,
        ] {
            let v = OptionComputation {
                tick_type: kind,
                ..Default::default()
            };
            q.update(TickTypes::OptionComputation(v)).unwrap();
            assert!(q.model.is_none());
        }
    }
    #[test]
    fn connection_is_loopback_on_broker_ports() {
        assert!(check_port(7496).is_ok());
        assert!(check_port(4002).is_ok());
        assert!(check_port(18787).is_err());
    }

    #[test]
    fn a_live_leg_needs_the_right_oi_price_pair_and_complete_tick_13() {
        use ibapi::market_data::realtime::{TickPrice, TickPriceSize, TickSize};
        for right in [OptionRight::Call, OptionRight::Put] {
            let call = right == OptionRight::Call;
            let mut q = Quote::default();
            let c = Contract {
                contract_id: 907,
                right: Some(right),
                ..Default::default()
            };
            let size = |call: bool, n: f64| {
                TickTypes::Size(TickSize {
                    tick_type: if call {
                        TickType::OptionCallOpenInterest
                    } else {
                        TickType::OptionPutOpenInterest
                    },
                    size: n,
                })
            };
            let model = |vega| {
                TickTypes::OptionComputation(OptionComputation {
                    tick_type: TickType::ModelOption,
                    implied_volatility: Some(0.25),
                    delta: Some(if call { 0.51 } else { -0.49 }),
                    gamma: Some(0.032),
                    vega,
                    theta: Some(-0.02),
                    option_price: Some(2.15),
                    underlying_price: Some(100.),
                    ..Default::default()
                })
            };
            let inputs = [
                TickTypes::MarketDataType(MarketDataType::Realtime),
                size(call, 502.),
                size(!call, 0.),
                TickTypes::Price(TickPrice {
                    tick_type: TickType::Bid,
                    price: 2.1,
                    ..Default::default()
                }),
                model(None),
                TickTypes::PriceSize(TickPriceSize {
                    price_tick_type: TickType::Ask,
                    price: 2.2,
                    ..Default::default()
                }),
                size(call, -1.),
                model(Some(0.15)),
                size(!call, 999.),
            ];
            for input in inputs {
                assert!(q.live_tick(&c, input, 123).unwrap().is_none());
            }
            let complete = q.live_tick(&c, size(call, 567.), 123).unwrap().unwrap();
            assert_eq!(
                (complete.id, complete.oi, complete.received),
                (907, 567, 123)
            );
            let zero = q.live_tick(&c, size(call, 0.), 123).unwrap().unwrap();
            assert_eq!(zero.oi, 0);
        }
    }

    #[test]
    fn frozen_delayed_halted_and_preopen_quotes_cannot_be_live() {
        use ibapi::market_data::realtime::{TickAttribute, TickGeneric, TickPrice};
        let c = Contract {
            contract_id: 907,
            right: Some(OptionRight::Call),
            ..Default::default()
        };
        for v in [
            MarketDataType::Frozen,
            MarketDataType::Delayed,
            MarketDataType::DelayedFrozen,
        ] {
            assert!(
                Quote::default()
                    .live_tick(&c, TickTypes::MarketDataType(v), 123)
                    .is_err()
            );
        }
        for attr in [
            TickAttribute {
                past_limit: true,
                ..Default::default()
            },
            TickAttribute {
                pre_open: true,
                ..Default::default()
            },
        ] {
            let tick = TickTypes::Price(TickPrice {
                tick_type: TickType::Ask,
                price: 3.,
                attributes: attr,
            });
            assert!(Quote::default().live_tick(&c, tick, 123).is_err());
        }
        let halt = TickTypes::Generic(TickGeneric {
            tick_type: TickType::Halted,
            value: 1.,
        });
        assert!(Quote::default().live_tick(&c, halt, 123).is_err());
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Term {
    pub date: NaiveDate,
    pub strike: Option<f64>,
    pub call: Option<u32>,
    pub put: Option<u32>,
    pub tested: usize,
}
#[derive(Debug, serde::Serialize)]
pub struct InterestCheck {
    pub symbol: String,
    pub strike: Option<f64>,
    pub oi: Option<u32>,
    pub error: Option<String>,
}
impl Feed {
    pub async fn check_stocks(
        &self,
        stocks: Vec<(String, f64)>,
        d: NaiveDate,
        min_oi: u32,
    ) -> Result<Vec<InterestCheck>> {
        ensure!(matches!(stocks.len(), 10 | 15), "Kein aktueller Korb");
        self.client
            .switch_market_data_type(MarketDataType::Realtime)
            .await?;
        let mut jobs = stream::iter(stocks)
            .map(|(symbol, spot)| async move {
                let check = async {
                    let search = self.find(&symbol, "", d, Some((spot, &[]))).await?;
                    let screen = self.screen(search, min_oi).await?;
                    screen.ranked.into_iter().next().context("Keine OI-Daten")
                }
                .await;
                match check {
                    Ok(pair) => InterestCheck {
                        symbol,
                        strike: pair.call.strike,
                        oi: Some(pair.call_oi.min(pair.put_oi)),
                        error: None,
                    },
                    Err(e) => InterestCheck {
                        symbol,
                        strike: None,
                        oi: None,
                        error: Some(format!("{e:#}")),
                    },
                }
            })
            .buffered(8);
        let mut out = vec![];
        while let Some(row) = jobs.next().await {
            out.push(row);
        }
        self.healthy()?;
        Ok(out)
    }
    // Pre-flight only. Stock chains can list an expiry even without a liquid
    // strike at that date. Full scans still qualify and quote both legs.
    pub async fn terms(&self, stocks: Vec<String>, min_oi: u32) -> Result<Vec<Term>> {
        ensure!(
            !stocks.is_empty() && stocks.len() <= 15,
            "1–15 Titel erforderlich"
        );
        let (index, _, _) = self.chains("SPX").await?;
        let now = today();
        let dates = |v: &[OptionChain]| -> std::collections::BTreeSet<NaiveDate> {
            v.iter()
                .flat_map(|x| &x.expirations)
                .filter_map(|e| NaiveDate::parse_from_str(&e.to_string(), "%Y%m%d").ok())
                .filter(|t| (14..=50).contains(&(*t - now).num_days()))
                .collect()
        };
        let mut common = dates(&index);
        let mut jobs = stream::iter(stocks)
            .map(|name| async move { self.chains(&name).await.with_context(|| name) })
            .buffered(4);
        while let Some(c) = jobs.next().await {
            let listed = dates(&c?.0);
            common.retain(|d| listed.contains(d));
        }
        ensure!(
            !common.is_empty(),
            "Kein gemeinsamer Verfall mit 14–50 Tagen Restlaufzeit"
        );
        let spot = *self
            .history(&underlying("SPX"), WhatToShow::Trades)
            .await?
            .last_key_value()
            .context("SPX-Kurs fehlt")?
            .1;
        self.client
            .switch_market_data_type(MarketDataType::Realtime)
            .await?;
        let mut candidates = vec![];
        for d in common.into_iter().take(8) {
            let mut k: Vec<_> = index
                .iter()
                .filter(|x| {
                    x.expirations
                        .iter()
                        .any(|e| e.to_string() == format_expiry(d))
                })
                .flat_map(|x| &x.strikes)
                .copied()
                .filter(|k| {
                    (k / spot - 1.).abs() <= 0.05
                        && ((k % 50.).abs() < 1e-5 || (k - spot).abs() < 25.)
                })
                .collect();
            k.sort_by(|a, b| a.total_cmp(b));
            k.dedup();
            let dist = |k: f64| (k - spot).abs() + if k % 50. == 0. { 0. } else { 38. };
            k.sort_by(|a, b| dist(*a).total_cmp(&dist(*b)));
            let mut contracts = vec![];
            for v in k.into_iter().take(24) {
                let call = Contract::call("SPX")
                    .trading_class("SPXW")
                    .strike(v)
                    .expires(expiry(d)?)
                    .build()?;
                let put = Contract::put("SPX")
                    .trading_class("SPXW")
                    .strike(v)
                    .expires(expiry(d)?)
                    .build()?;
                contracts.push((call, put));
            }
            candidates.push((
                d,
                Search {
                    symbol: "SPX".into(),
                    sector: "Index".into(),
                    spot,
                    history: vec![],
                    contracts,
                    sessions: vec![],
                },
            ));
        }
        let mut jobs = stream::iter(candidates)
            .map(|(date, q)| async move {
                let tested = q.contracts.len();
                let best = self
                    .screen(q, min_oi)
                    .await
                    .ok()
                    .and_then(|v| v.ranked.into_iter().next());
                Term {
                    date,
                    strike: best.as_ref().and_then(|t| t.call.strike),
                    call: best.as_ref().map(|t| t.call_oi),
                    put: best.map(|t| t.put_oi),
                    tested,
                }
            })
            .buffered(7);
        let mut result = vec![];
        while let Some(t) = jobs.next().await {
            result.push(t);
        }
        self.healthy()?;
        Ok(result)
    }
}

/// A complete check of the fixed instruments. The capture used to choose the
/// basket stays immutable. No fresh single-name tick can replace it on disk.
pub struct FixedQuotes {
    pub pairs: Vec<Pair>,
    pub sessions: Vec<Session>,
    pub captured: i64,
    pub frozen: bool,
}

impl Feed {
    pub async fn check_fixed(&self, pairs: Vec<Pair>) -> Result<FixedQuotes> {
        ensure!(
            matches!(pairs.len(), 11 | 16) && pairs[0].symbol == "SPX",
            "Unvollständiger Korb"
        );
        self.healthy()?;
        let symbols: Vec<_> = pairs.iter().map(|p| p.symbol.clone()).collect();
        let calendars: Vec<Vec<Session>> = stream::iter(symbols)
            .map(|name| async move {
                let info = self
                    .underlying_details(&name)
                    .await
                    .with_context(|| name.clone())?;
                regular_hours(&info)
            })
            .buffered(6)
            .try_collect()
            .await?;
        let sessions = calendars
            .into_iter()
            .reduce(|left, right| intersect(&left, &right))
            .context("IB-Kalender fehlen")?;
        let start = Utc::now().timestamp();
        ensure!(
            sessions.iter().any(|s| s.close > start),
            "Kein aktueller gemeinsamer IB-Kalender"
        );
        let open = |t: i64| sessions.iter().any(|s| s.contains(t));
        let frozen = !open(start);
        let fresh = if frozen {
            self.frozen_batch(pairs).await?
        } else {
            self.monitor(pairs).await?
        };
        self.healthy()?;
        let captured = Utc::now().timestamp();
        ensure!(
            captured >= start && open(captured) != frozen,
            "Sitzung hat sich geändert. Bitte nochmals aktualisieren."
        );
        Ok(FixedQuotes {
            pairs: fresh,
            sessions,
            captured,
            frozen,
        })
    }

    async fn frozen_batch(&self, pairs: Vec<Pair>) -> Result<Vec<Pair>> {
        // OI arrives via regular market data. The prices and model fields
        // come from the separate type 2 subscriptions for those exact conIds.
        self.client
            .switch_market_data_type(MarketDataType::Realtime)
            .await?;
        let contracts: Vec<_> = stream::iter(pairs)
            .map(|p| async move {
                let c = exact_option(
                    &p.symbol,
                    &p.class,
                    p.expiry,
                    p.strike,
                    OptionRight::Call,
                    &p.call,
                )?;
                let u = exact_option(
                    &p.symbol,
                    &p.class,
                    p.expiry,
                    p.strike,
                    OptionRight::Put,
                    &p.put,
                )?;
                let oi_time = Utc::now().timestamp();
                let (call_oi, put_oi) = tokio::try_join!(self.interest(&c), self.interest(&u))
                    .with_context(|| format!("{} · Open Interest", p.symbol))?;
                Ok::<_, anyhow::Error>((p, c, u, call_oi, put_oi, oi_time))
            })
            .buffered(12)
            .try_collect()
            .await?;
        self.healthy()?;
        self.client
            .switch_market_data_type(MarketDataType::Frozen)
            .await?;
        stream::iter(contracts)
            .map(|(p, c, u, call_oi, put_oi, oi_time)| async move {
                let (call, put) =
                    tokio::try_join!(self.quote(&c, call_oi, true), self.quote(&u, put_oi, true))
                        .with_context(|| format!("{} · Frozen", p.symbol))?;
                let next = Pair {
                    call,
                    put,
                    oi_time,
                    frozen: true,
                    ..p
                };
                next.validate_mark()?;
                Ok(next)
            })
            .buffered(12)
            .try_collect()
            .await
    }
}
