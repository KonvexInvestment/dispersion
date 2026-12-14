mod common;
use dispersion::{hedge::Book, pnl::attribute, report::analyze, selection::Settings};

fn book(reverse: bool) -> Book {
    analyze(
        &common::fixture(),
        &Settings {
            reverse,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap()
    .book
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7, "{a} differs from {b}");
}
#[test]
fn unchanged_frozen_quotes_only_cost_the_round_trip() {
    let a = book(false);
    let mut b = a.clone();
    b.rows.reverse();
    for row in &mut b.rows {
        row.call.received += 172800;
        row.put.received += 172800;
    }
    let ch = attribute(&a, &b, false).unwrap();
    let t = ch.total;
    assert!(t.theta.is_none());
    near(t.entry, a.crossing);
    near(t.exit, b.crossing);
    near(t.mid, 0.);
    near(t.model, 0.);
    near(t.vega, 0.);
    near(t.unexplained(), 0.);
    near(t.bid_ask(), -2. * a.crossing);
    assert_eq!(ch.lines[0].symbol, "SPXW");
}

#[test]
fn direct_buy_sell_prices_tie_out_and_vega_is_per_point_not_per_unit() {
    for rev in [false, true] {
        let a = book(rev);
        let mut b = a.clone();
        let mut direct = 0.;
        let mut theta = 0.;
        for (i, (x, y)) in a.rows.iter().zip(&mut b.rows).enumerate() {
            let n = f64::from(x.qty) * 100.;
            for (j, (old, new)) in [(&x.call, &mut y.call), (&x.put, &mut y.put)]
                .into_iter()
                .enumerate()
            {
                new.spot += i as f64 + 0.1 * j as f64;
                new.model += if j == 0 { 0.11 } else { -0.03 };
                new.bid += 0.05 + 0.05 * (i % 3) as f64;
                new.ask += 0.15 + 0.05 * (i % 3) as f64;
                new.iv += if i == 0 {
                    0.01 + 0.02 * j as f64
                } else {
                    -0.01
                };
                new.received += 3600 + i as i64;
                theta += n * old.theta * (3600. + i as f64) / 86400.;
                direct += if n > 0. {
                    n * (new.bid - old.ask)
                } else {
                    n * (new.ask - old.bid)
                };
            }
        }
        let ch = attribute(&a, &b, true).unwrap();
        let t = ch.total;
        near(ch.index_iv_points, 2.);
        near(ch.lines[0].values.relative(), 0.);
        near(ch.lines[0].values.vega, 2. * a.rows[0].raw);
        near(
            ch.stocks.vega,
            -a.rows[1..].iter().map(|r| r.raw).sum::<f64>(),
        );
        near(t.bid_ask(), direct);
        near(t.theta.unwrap(), theta);
        near(t.common, 2. * a.residual);
        near(t.mid, ch.stocks.mid + ch.lines[0].values.mid);
        near(
            t.static_delta(),
            t.gamma + t.common + t.relative() + theta + t.unexplained() + t.difference(),
        );
        near(
            t.model,
            t.gamma + t.delta + t.vega + theta + t.unexplained(),
        );
        near(
            ch.lines[0].values.delta,
            100. * a.rows[0].qty as f64 * -0.49 * 0.1,
        );
        near(
            ch.lines[0].values.gamma,
            100. * a.rows[0].qty as f64 * 0.5 * 0.01 * 0.1 * 0.1,
        );
    }
}
#[test]
fn common_shock_is_separated_from_relative_iv_and_handles_skew() {
    let mut a = book(false);
    a.rows[0].call.vega *= 1.5;
    a.rows[0].raw = 100. * a.rows[0].qty as f64 * (a.rows[0].call.vega + a.rows[0].put.vega);
    a.rows[0].factor = a.rows[0].raw;
    let mut b = a.clone();
    b.rows[0].call.iv += 0.03;
    b.rows[0].put.iv += 0.01;
    for r in &mut b.rows[1..] {
        r.call.iv += 0.022 * r.beta.level;
        r.put.iv += 0.022 * r.beta.level;
    }
    let change = attribute(&a, &b, true).unwrap();
    near(change.index_iv_points, 2.2);
    for line in change.lines {
        near(line.values.relative(), 0.);
    }
}
#[test]
fn no_attribution_across_a_position_change_or_a_stale_quote() {
    let a = book(false);
    let mutations: [fn(&mut Book); 8] = [
        |b| b.rows[0].qty += 1,
        |b| b.rows[1].call.id += 1,
        |b| b.rows[2].symbol = "BAD".into(),
        |b| b.rows[1].call.received -= 1,
        |b| b.rows[1].put.model = f64::NAN,
        |b| b.rows[1].put.local.clear(),
        |b| b.rows[2].strike += 0.5,
        |b| {
            b.rows.remove(1);
        },
    ];
    for change in mutations {
        let mut b = a.clone();
        change(&mut b);
        assert!(attribute(&a, &b, true).is_err());
    }
}
