//! Correlation, break-even and signal against hand-computed values.
use dispersion::correlation::{
    Correlation, Member, Position, State, break_even, implied_correlation, signal,
};

/// 50 equal weights, every stock at 40 % IV, implied correlation 30 %,
/// realized correlation 22 % in both windows (example checked in review).
fn equal(realized: f64) -> Correlation {
    let (w, s): (f64, f64) = (0.02, 0.4);
    let a = 50. * (w * s) * (w * s);
    let b = (50. * w * s) * (50. * w * s) - a;
    let index_sigma = (a + 0.3 * b).sqrt();
    let real_index = (a + realized * b).sqrt();
    Correlation {
        members: (0..50)
            .map(|i| Member {
                symbol: format!("S{i}"),
                raw_weight: 1.,
                weight: w,
                sigma: s,
                forward: 100.,
                realized: vec![s, s],
            })
            .collect(),
        missing: vec![],
        coverage: 1.,
        index_sigma,
        index_forward: 7000.,
        index_realized: vec![real_index, real_index],
        implied: Some(0.3),
        realized: vec![Some(realized), Some(realized)],
        pairwise: vec![None, None],
        lower: -1. / 49.,
        last_close: None,
        oldest: 1,
        newest: 1,
        years: 0.08,
        conflict: None,
    }
}

fn basket() -> Vec<Position> {
    vec![Position {
        symbol: "S0".into(),
        vega: 3000.,
        sigma: 0.4,
    }]
}

#[test]
fn equal_correlation_is_recovered_exactly() {
    let c = equal(0.22);
    let m: Vec<(f64, f64)> = c.members.iter().map(|m| (m.weight, m.sigma)).collect();
    assert!((implied_correlation(c.index_sigma, &m).unwrap() - 0.3).abs() < 1e-12);
}

#[test]
fn review_example_break_even_and_pnl() {
    let c = equal(0.22);
    let be = break_even(&c, -3000., &basket(), 3000., 1.);
    assert!((be.rho.unwrap() - 0.271_41).abs() < 5e-5, "{:?}", be.rho);
    assert!((be.pnl_at_forecast.unwrap() - 5394.65).abs() < 0.5);
    let low = break_even(&c, -3000., &basket(), 3000., 0.9);
    assert!((low.pnl_at_forecast.unwrap() + 1212.27).abs() < 0.5);
    // The P&L is zero at the break-even and changes sign around it.
    let at = |rho: f64| be.l + be.alpha * (be.a + rho * be.b - c.index_sigma.powi(2)) - 3000.;
    let r = be.rho.unwrap();
    assert!(at(r).abs() < 1e-6);
    assert!(at(r - 0.01) > 0. && at(r + 0.01) < 0.);
    let s = signal(&c, -3000., &basket(), 3000., vec![]);
    assert_eq!(s.state, State::Borderline, "{:?}", s.reasons);
}

#[test]
fn all_four_states_and_data_precedence() {
    // Without costs the break-even is the implied 30 %; ρ_f 22 % → gap 8 Pkt.
    let c = equal(0.22);
    assert_eq!(signal(&c, -3000., &basket(), 0., vec![]).state, State::Entry);
    // Realized 26 %: gap 4 Pkt. → borderline.
    assert_eq!(signal(&equal(0.26), -3000., &basket(), 0., vec![]).state, State::Borderline);
    // Realized above implied → no entry.
    assert_eq!(signal(&equal(0.35), -3000., &basket(), 0., vec![]).state, State::NoEntry);
    // A data blocker wins over everything.
    let s = signal(&c, -3000., &basket(), 0., vec!["Quartalsdatei fehlt".into()]);
    assert_eq!(s.state, State::NoSignal);
    // The stricter window binds: 21 days at 22 %, 63 days at 28 %.
    let mut mixed = equal(0.22);
    mixed.realized[1] = Some(0.28);
    assert_eq!(mixed.forecast(), Some(0.28));
    assert_eq!(signal(&mixed, -3000., &basket(), 0., vec![]).state, State::Borderline);
    // Coverage below 95 % and a basket name outside the set block the signal.
    let mut thin = equal(0.22);
    thin.coverage = 0.94;
    assert_eq!(signal(&thin, -3000., &basket(), 0., vec![]).state, State::NoSignal);
    let mut other = basket();
    other[0].symbol = "XYZ".into();
    assert_eq!(signal(&c, -3000., &other, 0., vec![]).state, State::NoSignal);
}

#[test]
fn exactly_five_points_counts_as_entry() {
    // ρ_BE 30 %, ρ_f exactly 25 %. With a vega-neutral basket the stress
    // case (0,9·σ) loses 762 $, so the same gap is only borderline.
    let c = equal(0.25);
    let s = signal(&c, -3000., &basket(), 0., vec![]);
    assert_eq!(s.state, State::Borderline, "{:?}", s.reasons);
    assert!((s.low.pnl_at_forecast.unwrap() + 762.).abs() < 1.);
    // A smaller long leg passes the stress case; exactly 5 Pkt. then counts.
    let mut small = basket();
    small[0].vega = 2000.;
    let s = signal(&c, -3000., &small, 0., vec![]);
    assert_eq!(s.state, State::Entry, "{:?}", s.reasons);
}

#[test]
fn index_weights_differ_from_basket_vega_weights() {
    // The old formula used the basket's own vega shares as weights. With a
    // two-name basket of very different index weights the results differ.
    let members = [(0.7, 0.25), (0.3, 0.45)];
    let index_sigma = 0.25;
    let with_index = implied_correlation(index_sigma, &members).unwrap();
    let with_vega = implied_correlation(index_sigma, &[(0.5, 0.25), (0.5, 0.45)]).unwrap();
    assert!((with_index - with_vega).abs() > 0.05);
}
