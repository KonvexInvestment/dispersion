//! Scenario revaluation per leg: zero shock, smile modes, buckets,
//! correlation shock and expiry.
use dispersion::correlation::{Correlation, Member};
use dispersion::scenario::{self, HedgeLeg, Leg, Mode, Model, Move};
use dispersion::vol::{self, Curve, Smile};

fn curve(spot: f64) -> Curve {
    Curve {
        spot,
        forward: spot * 1.002,
        rate: 0.04,
        years: 32. / 365.,
    }
}

/// Downward-sloping smile: IV = base − 0.3·ln(K/F), on strikes ±30 %.
fn skew(c: Curve, base: f64) -> Smile {
    let points = (0..=12)
        .map(|i| {
            let k = c.forward * (0.7 + 0.05 * i as f64);
            (k, base - 0.3 * (k / c.forward).ln())
        })
        .collect();
    Smile { curve: c, points }
}

fn straddle(symbol: &str, index: bool, qty: f64, c: Curve, sigma: f64, smile: Option<Smile>) -> Vec<Leg> {
    [true, false]
        .into_iter()
        .map(|call| Leg {
            symbol: symbol.into(),
            index,
            strike: c.forward,
            call,
            units: qty * 100.,
            curve: c,
            sigma,
            smile: smile.clone(),
        })
        .collect()
}

fn book(smile: bool) -> Model {
    let (ci, cs) = (curve(7000.), curve(300.));
    let mut legs = straddle("SPX", true, -2., ci, 0.20, smile.then(|| skew(ci, 0.20)));
    legs.extend(straddle("AAA", false, 40., cs, 0.35, smile.then(|| skew(cs, 0.35))));
    Model {
        legs,
        hedges: vec![HedgeLeg {
            symbol: "AAA".into(),
            index: false,
            units: -120.,
            spot: 300.,
        }],
        flat: vec![],
    }
}

#[test]
fn a_zero_shock_is_worth_zero_in_every_mode() {
    for smile in [false, true] {
        let m = book(smile);
        for mode in Mode::ALL {
            let p = m.value(mode, |_, _| Move::default());
            assert!(p.hedged().abs() < 1e-9, "{mode:?}: {}", p.hedged());
        }
    }
}

#[test]
fn a_flat_smile_makes_moneyness_equal_to_strike() {
    let m = book(false);
    let mv = |_: &str, _: bool| Move {
        spot: -0.05,
        vol: 1.,
        ..Move::default()
    };
    let a = m.value(Mode::Strike, mv);
    let b = m.value(Mode::Moneyness, mv);
    assert!((a.options() - b.options()).abs() < 1e-9);
}

#[test]
fn modes_move_in_the_expected_direction_after_a_selloff() {
    let m = book(true);
    let mv = |_: &str, _: bool| Move {
        spot: -0.05,
        ..Move::default()
    };
    let strike = m.value(Mode::Strike, mv);
    let money = m.value(Mode::Moneyness, mv);
    let skew = m.value(Mode::Skew, mv);
    // The fixed strike now sits above the forward, where a falling smile
    // is lower: the long stock straddle is worth less, the short index
    // straddle costs less.
    assert!(money.stocks < strike.stocks);
    assert!(money.index > strike.index);
    // Steepening raises index IV in a selloff: the short index loses more.
    assert!(skew.index < money.index);
    assert_eq!(skew.stocks, money.stocks);
    // Index IV in the skew mode: +2 points per −10 % log move.
    let leg = &m.legs[0];
    let c = leg.curve.shifted(leg.curve.spot * 0.95, 0.);
    let d = m.sigma(leg, &c, Mode::Skew, Move::default()) - m.sigma(leg, &c, Mode::Moneyness, Move::default());
    assert!((d - 0.2 * (1. / 0.95f64).ln()).abs() < 1e-12);
}

#[test]
fn the_hedge_offsets_its_own_spot_move() {
    let m = book(false);
    let mv = |s: &str, _: bool| Move {
        spot: if s == "AAA" { 0.01 } else { 0. },
        ..Move::default()
    };
    let p = m.value(Mode::Strike, mv);
    assert!((p.stocks_hedge - (-120. * 300. * 0.01)).abs() < 1e-9);
    assert_eq!(p.index_hedge, 0.);
}

#[test]
fn buckets_have_inclusive_lower_bounds_and_sum_to_the_vega() {
    let m = book(false);
    let b = m.buckets(0.);
    let total: f64 = b.iter().map(|(x, y)| x + y).sum();
    let vega: f64 = m.second_order().iter().map(|s| s.vega).sum();
    assert!((total - vega).abs() < 1e-9);
    // K/S = 100.2 % → bucket 97.5–102.5.
    assert!(b[2].0 < 0. && b[2].1 > 0.);
    // A strike at exactly 97.5 % of spot belongs to 97.5–102.5.
    let c = curve(100.);
    let mut legs = straddle("X", false, 1., c, 0.3, None);
    for l in &mut legs {
        l.strike = 97.5;
    }
    let edge = Model { legs, hedges: vec![], flat: vec![] }.buckets(0.);
    assert!(edge[1].1 == 0. && edge[2].1 > 0.);
}

#[test]
fn correlation_shock_matches_the_formula() {
    let members: Vec<Member> = (0..4)
        .map(|i| Member {
            symbol: format!("S{i}"),
            raw_weight: 1.,
            weight: 0.25,
            sigma: 0.30,
            forward: 100.,
            realized: vec![],
        })
        .collect();
    // Equal weights and vols: σ_I² = σ²(A' + ρ B') with A' = Σw² = 0.25,
    // B' = 1 − 0.25.
    let rho = 0.4;
    let c = Correlation {
        members,
        missing: vec![],
        coverage: 1.,
        index_sigma: 0.3 * (0.25 + rho * 0.75f64).sqrt(),
        index_forward: 100.,
        index_realized: vec![],
        implied: Some(rho),
        realized: vec![],
        pairwise: vec![],
        lower: -1. / 3.,
        last_close: None,
        oldest: 0,
        newest: 0,
        years: 0.1,
        conflict: None,
    };
    let d = scenario::correlation_shift(&c, 0.10).unwrap();
    let want = 0.3 * (0.25 + 0.5 * 0.75f64).sqrt() - 0.3 * (0.25 + 0.4 * 0.75f64).sqrt();
    assert!((d - want).abs() < 1e-14);
    // Capped at ρ = 1.
    let cap = scenario::correlation_shift(&c, 0.90).unwrap();
    assert!((cap - (0.3 - 0.3 * (0.25 + 0.4 * 0.75f64).sqrt())).abs() < 1e-14);
}

#[test]
fn past_expiry_a_leg_is_worth_its_intrinsic_value() {
    let m = book(false);
    let leg = &m.legs[0];
    let p = m.value(Mode::Strike, |_, _| Move {
        spot: 0.05,
        days: 40.,
        ..Move::default()
    });
    let f = leg.curve.spot * 1.05;
    let intrinsic = |strike: f64| (f - strike).abs();
    let base: f64 = m.legs[..2]
        .iter()
        .map(|l| vol::price(&l.curve, l.strike, l.sigma, l.call))
        .sum();
    let want = -200. * (intrinsic(leg.strike) - base);
    assert!((p.index - want).abs() < 1e-6, "{} gegen {want}", p.index);
}
