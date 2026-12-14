//! Deterministic models for contract, selection, sizing and failure invariants.
mod common;
use chrono::Days;
use common::fixture;
use dispersion::{
    market::{Pair, Snapshot},
    report::analyze,
    selection::{Settings, select},
    shock::Shock,
};
#[test]
fn happy_path_units_rounding_and_reversed_signs() {
    let snap = fixture();
    for count in [10, 15] {
        let mut s = Settings {
            count,
            ..Default::default()
        };
        let r = analyze(&snap, &s, None, None).unwrap();
        assert_eq!(r.book.rows.len(), count + 1);
        assert_eq!(r.book.index, -3000.);
        assert!(
            r.book
                .rows
                .iter()
                .skip(1)
                .all(|x| x.qty > 0 && x.qty <= x.cap)
        );
        assert!(r.book.pct.abs() < s.tolerance);
        assert!((r.book.raw - r.book.residual).abs() < 1e-7);
        assert!((r.book.rows.iter().map(|x| x.weight).sum::<f64>() - 1.).abs() < 1e-10);
        assert_eq!(r.risk.grid[4][4], 0.);
        for (i, row) in r.risk.grid.iter().enumerate() {
            for (j, value) in row.iter().enumerate() {
                let expected = value - r.book.delta1 * r.risk.spots[j];
                assert!((r.risk.hedged[i][j] - expected).abs() < 1e-8);
            }
        }
        for case in &r.risk.scenarios {
            if case.name.starts_with("SPX +10 %") {
                assert_eq!(case.basket_hedge, 0.);
                assert!((case.index_hedge + 10. * r.book.rows[0].delta1).abs() < 1e-8);
            }
            if case.name.starts_with("Alle IV") {
                assert_eq!(case.index_hedge + case.basket_hedge, 0.);
            }
        }
        assert!(r.diag.tracking > 0.95);
        assert!(r.checks.is_empty(), "{:?}", r.checks);
        assert!(
            r.risk
                .scenarios
                .iter()
                .all(|z| (z.index + z.basket - z.pnl).abs() < 1e-8)
        );
        s.reverse = true;
        let inv = analyze(&snap, &s, None, None).unwrap();
        assert_eq!(r.book.theta, -inv.book.theta);
        assert_eq!(r.book.crossing, inv.book.crossing);
        for (u, v) in r.risk.scenarios.iter().zip(&inv.risk.scenarios) {
            assert!((u.pnl + v.pnl).abs() < 1e-7);
            assert!((u.pnl - u.after_cost - 2. * r.book.crossing).abs() < 1e-7);
        }
    }
}
#[test]
fn corrupt_or_mixed_inputs_are_not_aggregated() {
    let mut x = fixture();
    let good = x.pairs[1].clone();
    let invalid: [fn(&mut Pair); 11] = [
        |p| p.call.vega = f64::MAX,
        |p| p.put.ask = p.put.bid,
        |p| p.call.theta = f64::NAN,
        |p| p.frozen = false,
        |p| p.put.oi = 0,
        |p| p.call.spot = 0.,
        |p| p.put.delta = 0.5,
        |p| p.expiry = p.expiry + Days::new(1),
        |p| p.call.id = p.put.id,
        |p| p.class += "1",
        |p| p.call.iv = -1.,
    ];
    for change in invalid {
        x.pairs[1] = good.clone();
        change(&mut x.pairs[1]);
        assert!(analyze(&x, &Settings::default(), None, None).is_err());
    }
    x.pairs[1] = good;
    x.pairs[0].class = "SPX".into();
    assert!(x.validate().is_err());
}
#[test]
fn missing_dates_and_illiquid_options_do_not_enter_a_basket() {
    let mut x = fixture();
    x.pairs[1].history.remove(110);
    x.pairs[2].put.oi = 20;
    x.pairs[3].call.ask = 20.;
    let s = Settings {
        excluded: vec![x.pairs[4].symbol.clone()],
        ..Default::default()
    };
    let model = select(&x, &s).unwrap();
    assert!(model.candidates[..4].iter().all(|c| c.reason.is_some()));
    assert!(
        model
            .basket
            .iter()
            .all(|m| !x.pairs[1..=4].iter().any(|e| m.pair.symbol == e.symbol))
    );
    x.pairs.truncate(12);
    assert!(select(&x, &s).is_err());
}
#[test]
fn no_capacity_means_no_neutrality() {
    let mut x = fixture();
    for p in &mut x.pairs[1..] {
        p.put.oi = 500;
    }
    let s = Settings {
        lots: 50,
        ..Default::default()
    };
    let r = analyze(&x, &s, None, None).unwrap();
    assert!(r.book.pct.abs() > s.tolerance);
    assert!(r.book.rows.iter().all(|p| p.qty.abs() <= p.cap));
    assert!(r.checks.iter().any(|e| e.contains("Kapazität")));
}
#[test]
fn drift_keeps_original_lots_even_in_a_large_move() {
    let x = fixture();
    let s = Settings::default();
    let r = analyze(&x, &s, None, None).unwrap();
    let mut live: Vec<_> = select(&x, &s)
        .unwrap()
        .basket
        .iter()
        .map(|m| m.pair.clone())
        .collect();
    for p in &mut live {
        p.frozen = false;
    }
    live[0].call.vega *= 1.25;
    live[0].put.vega *= 1.25;
    live[1].call.spot *= 0.91;
    live[1].put.spot *= 0.91;
    let u = analyze(&x, &s, Some(&live), Some(&r.book.holdings())).unwrap();
    assert!((u.book.pct + 20.).abs() < 0.001);
    for old in &r.book.rows {
        assert_eq!(
            old.qty,
            u.book
                .rows
                .iter()
                .find(|p| p.symbol == old.symbol)
                .unwrap()
                .qty
        );
    }
    assert!(u.checks.iter().any(|s| s.contains("Strike")));
    let full = u.rebalance.target.as_ref().unwrap();
    assert!(!full.changes.is_empty());
    assert!(full.pct.abs() < u.book.pct.abs());
    assert!(full.blocked.is_some() && u.rebalance.cost.is_none());
    for z in &full.changes {
        // Two legs, 10 cents spread each, 100 shares, one-way from mid.
        assert!((z.crossing - 10. * f64::from(z.qty.abs())).abs() < 1e-8);
    }
    live[0].call.id += 1000;
    assert!(analyze(&x, &s, Some(&live), Some(&r.book.holdings())).is_err());
    live.pop();
    assert!(analyze(&x, &s, Some(&live), Some(&r.book.holdings())).is_err());
}
#[test]
fn bad_settings_and_shocks_are_rejected() {
    for s in [
        Settings {
            count: 12,
            ..Default::default()
        },
        Settings {
            tolerance: f64::NAN,
            ..Default::default()
        },
        Settings {
            lots: -1,
            ..Default::default()
        },
        Settings {
            excluded: vec!["SPX".into()],
            ..Default::default()
        },
    ] {
        assert!(s.validate().is_err());
    }
    assert!(
        Shock {
            spot: -120.,
            vol: 1.,
            stress: false
        }
        .validate()
        .is_err()
    );
}

#[test]
fn positions_are_linked_to_exact_contracts_and_signs() {
    let x = fixture();
    let plan = Settings::default();
    let r = analyze(&x, &plan, None, None).unwrap();
    let mut held = r.book.holdings();
    held.reverse();
    let again = analyze(&x, &plan, None, Some(&held)).unwrap();
    assert_eq!(r.book.raw, again.book.raw);
    held[1].qty *= -1;
    assert!(analyze(&x, &plan, None, Some(&held)).is_err());
    held[1].qty *= -1;
    held[2].put = 9999;
    assert!(analyze(&x, &plan, None, Some(&held)).is_err());
}
#[test]
fn coherent_latest_quotes_or_no_refresh() {
    let x = fixture();
    let s = Settings::default();
    let mut live: Vec<_> = select(&x, &s)
        .unwrap()
        .basket
        .iter()
        .map(|m| m.pair.clone())
        .collect();
    for p in &mut live {
        p.frozen = false;
    }
    live[2].frozen = true;
    assert!(analyze(&x, &s, Some(&live), None).is_err());
    live[2].frozen = false;
    live[3].put.received -= 13;
    assert!(analyze(&x, &s, Some(&live), None).is_err());
}
#[test]
fn selection_weights_ignore_last_twenty_returns() {
    let mut x = fixture();
    let s = Settings::default();
    let trained = |x: &Snapshot| {
        let fit = select(x, &s).unwrap();
        (
            fit.basket
                .iter()
                .map(|m| m.pair.symbol.clone())
                .collect::<Vec<_>>(),
            fit.weights,
        )
    };
    let original = trained(&x);
    for p in &mut x.pairs[1..] {
        for (i, d) in p.history.iter_mut().rev().take(20).enumerate() {
            d.close *= 1. + (i as f64).sin() * 0.03;
        }
    }
    assert_eq!(trained(&x), original);
}

#[test]
fn iv_comparison_calibrates_before_the_twenty_day_window() {
    let mut snap = fixture();
    let settings = Settings::default();
    let prices = |s: &Snapshot| {
        analyze(s, &settings, None, None)
            .unwrap()
            .diag
            .comparison
            .unwrap()
    };
    let a = prices(&snap);
    assert!((a.trained_beta - 1.).abs() < 1e-10);
    assert!(a.raw.rms < 1e-8 && a.factor.rms < 1e-8);
    let dates = &snap.pairs[0].history;
    let expected_relative = snap.pairs[1].history[179].iv / dates[179].iv;
    assert!((a.relative_beta - expected_relative).abs() < 1e-10);
    assert!((a.relative.loading + 3000. * (1. - 1. / expected_relative)).abs() < 1e-7);
    assert_eq!(a.from, dates[180].date);
    assert_eq!(a.to, dates[199].date);
    // Double the stocks' IV sensitivity only during the test interval.
    for p in &mut snap.pairs[1..] {
        let start = p.history[179].iv;
        for bar in &mut p.history[180..] {
            bar.iv = start + 2. * (bar.iv - start);
        }
    }
    let b = prices(&snap);
    assert!((a.trained_beta - b.trained_beta).abs() < 1e-10);
    assert!((a.relative_beta - b.relative_beta).abs() < 1e-10);
    assert!((b.raw.loading - 3000.).abs() < 1e-7);
    assert!((b.factor.loading - 3000.).abs() < 1e-7);
    assert!(b.raw.worst < 0. && b.raw.rms > 0.);
    let reverse = Settings {
        reverse: true,
        ..settings
    };
    let other = analyze(&snap, &reverse, None, None)
        .unwrap()
        .diag
        .comparison
        .unwrap();
    assert!((other.raw.loading + b.raw.loading).abs() < 1e-7);
    assert!((other.factor.rms - b.factor.rms).abs() < 1e-7);
}

#[test]
fn illiquid_index_is_never_reported_as_clear_even_when_vega_is_flat() {
    let mut x = fixture();
    x.pairs[0].call.oi = 356;
    let r = analyze(&x, &Settings::default(), None, None).unwrap();
    assert!(r.book.pct.abs() < 1.0);
    assert!(
        r.checks
            .iter()
            .any(|e| e.contains("SPXW") && e.contains("356") && e.contains("500"))
    );
}

#[test]
fn shock_turnover_is_hypothetical_and_checks_strike_distance() {
    let snap = fixture();
    for reverse in [false, true] {
        let cfg = Settings {
            reverse,
            ..Settings::default()
        };
        let r = analyze(&snap, &cfg, None, None).unwrap();
        let held = r.book.holdings();
        let mut risk: Vec<_> = r
            .book
            .rows
            .iter()
            .map(|x| (x.symbol.clone(), x.factor))
            .collect();
        let unchanged = r.book.resize(&risk, 0., cfg.tolerance).unwrap();
        assert_eq!(unchanged.contracts, 0);
        assert!(unchanged.spread.abs() < 1e-8);
        assert!((unchanged.pct - r.book.pct).abs() < 1e-7);
        risk[0].1 *= 0.5;
        let resize = r.book.resize(&risk, -10., cfg.tolerance).unwrap();
        assert!(resize.pct.abs() <= cfg.tolerance);
        assert_eq!(resize.outside.len(), 11);
        assert_eq!(resize.contracts, 60);
        assert!((resize.spread - 300.).abs() < 1e-6);
        for (old, new) in held.iter().zip(r.book.holdings()) {
            assert_eq!(old.qty, new.qty);
        }
        risk[0].1 = 0.;
        assert!(r.book.resize(&risk, 0., cfg.tolerance).is_none());
        risk[0].1 = 1500.;
        risk.swap(1, 2);
        assert!(r.book.resize(&risk, 0., cfg.tolerance).is_none());
    }
}

#[test]
fn portfolio_marks_even_when_a_new_lot_is_no_longer_feasible() {
    let s = fixture();
    let plan = Settings::default();
    let r = analyze(&s, &plan, None, None).unwrap();
    let mut batch = select(&s, &plan)
        .unwrap()
        .basket
        .iter()
        .map(|x| x.pair.clone())
        .collect::<Vec<_>>();
    for p in &mut batch {
        p.frozen = false;
    }
    batch[1].call.oi = 30;
    batch[1].call.vega *= 1.14;
    assert!(analyze(&s, &plan, Some(&batch), None).is_err());
    let marked = analyze(&s, &plan, Some(&batch), Some(&r.book.holdings())).unwrap();
    assert!(marked.rebalance.target.is_none() && marked.rebalance.cost.is_none());
    assert!(marked.checks.iter().any(|e| e.contains("Stückelung")));
    assert!(marked.checks.iter().any(|e| e.contains("OI-Limit")));
    assert_ne!(r.book.residual, marked.book.residual);
    batch[1].call.oi = 0;
    assert!(analyze(&s, &plan, Some(&batch), None).is_err());
    let zero = analyze(&s, &plan, Some(&batch), Some(&r.book.holdings())).unwrap();
    assert!(zero.checks.iter().any(|e| e.contains("OI 0 unter")));
    assert!(zero.rebalance.target.is_none() && zero.rebalance.cost.is_none());
    batch[1].oi_time = 0;
    assert!(analyze(&s, &plan, Some(&batch), Some(&r.book.holdings())).is_err());
}
#[test]
fn universe_input_accepts_ib_share_classes_and_industry_lookup() {
    use dispersion::market::{DEFAULT_UNIVERSE, option_class, parse_universe};
    assert_eq!(parse_universe(DEFAULT_UNIVERSE).unwrap().len(), 81);
    let list = "\u{FEFF}Symbol\nAAPL\nMSFT\nNVDA\nBRK.B\nKO\nMS\nUNH\nAMZN\nBF-B\ncsco\n";
    let names = parse_universe(list).unwrap();
    assert_eq!(names.len(), 11);
    assert_eq!(names[4], ("BRK B".into(), "".into()));
    assert_eq!(option_class(&names[4].0), "BRKB");
    assert_eq!(option_class(&names[9].0), "BFB");
    assert_eq!(names[10].0, "CSCO");
    for extra in ["SPX", "aapl", "brkb", "KO?", "IT NVDA", "TOOLONGNAME", "=X"] {
        assert!(parse_universe(&format!("{list}\n{extra}")).is_err());
    }
    assert!(parse_universe("IT AAPL").is_err());
}
#[test]
fn ticks_and_history_survive_the_exact_float_roundtrip() {
    let mut x = fixture();
    x.pairs[1].history[131].iv = 0.9591060162714027;
    let bytes = serde_json::to_vec(&x).unwrap();
    let restored: Snapshot = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
}

#[test]
fn identical_tracking_prefers_the_more_liquid_straddles_on_both_sides() {
    let mut snap = fixture();
    let series = snap.pairs[1].history.clone();
    for (i, p) in snap.pairs.iter_mut().skip(1).enumerate() {
        p.history = series.clone();
        p.call.oi = 80_000;
        p.put.oi = if i < 10 { 500 } else { 20_000 };
    }
    let fit = select(&snap, &Settings::default()).unwrap();
    // Even the weak series pass the hard minimum. With the same risk series,
    // a large call leg alone must not outrank a balanced liquid pair.
    assert!(fit.candidates.iter().all(|c| c.reason.is_none()));
    assert!(fit.basket[1..].iter().all(|x| x.pair.put.oi == 20_000));
    for p in &mut snap.pairs[1..] {
        p.sector = "one".into();
    }
    assert!(select(&snap, &Settings::default()).is_err());
}

#[test]
fn full_size_candidate_list_preserves_sector_constraints_and_holdings() {
    let mut snap = fixture();
    let original = snap.pairs.split_off(1);
    for k in 0..505 {
        let mut p = original[k % original.len()].clone();
        p.symbol = format!(
            "X{}{}",
            (b'A' + (k / 26) as u8) as char,
            (b'A' + (k % 26) as u8) as char
        );
        p.class = p.symbol.clone();
        p.call.id = (2 * k + 3) as i32;
        p.put.id = p.call.id + 1;
        p.sector = format!("Industry{}", k % 11);
        p.put.oi = 1000 + (k * 73 % 5000) as u32;
        snap.pairs.push(p);
    }
    snap.total = snap.pairs.len();
    let plan = Settings {
        count: 15,
        ..Settings::default()
    };
    let r = analyze(&snap, &plan, None, None).unwrap();
    assert_eq!(r.candidates.len(), 505);
    assert!(r.candidates.iter().all(|c| c.reason.is_none()));
    assert_eq!(r.book.rows.len(), 16);
    let mut sectors = std::collections::BTreeMap::new();
    for p in &r.book.rows[1..] {
        *sectors.entry(&p.sector).or_insert(0) += 1;
        assert!(p.qty > 0 && p.qty <= p.cap);
        assert!(p.target + 1e-10 >= 0.4 / 15. && p.target <= 0.22 + 1e-10);
    }
    assert!(sectors.values().all(|n| *n <= 6));
    assert!(r.book.pct.abs() <= plan.tolerance);
}
