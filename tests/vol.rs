//! src/vol.rs against independent references: scipy closed form and payoff
//! integration (scripts/reference_vol.py), and textbook values.

use dispersion::vol::{self, Curve, MIN_VEGA};
use serde::Deserialize;

#[derive(Deserialize)]
struct Point {
    spot: f64,
    strike: f64,
    sigma: f64,
    years: f64,
    rate: f64,
    carry: f64,
    call: bool,
    price: f64,
    delta: f64,
    gamma: f64,
    vega: f64,
    theta: f64,
    vanna: f64,
    volga: f64,
    integrated: f64,
}

#[derive(Deserialize)]
struct Reference {
    points: Vec<Point>,
}

fn reference() -> Vec<Point> {
    let text = include_str!("data/vol_reference.json");
    serde_json::from_str::<Reference>(text).unwrap().points
}

fn close(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= abs + rel * b.abs()
}

fn curve(p: &Point) -> Curve {
    Curve {
        spot: p.spot,
        forward: p.spot * (p.carry * p.years).exp(),
        rate: p.rate,
        years: p.years,
    }
}

#[test]
fn closed_form_matches_scipy_on_200_points() {
    let points = reference();
    assert_eq!(points.len(), 200);
    for (i, p) in points.iter().enumerate() {
        let g = vol::greeks(&curve(p), p.strike, p.sigma, p.call);
        for (name, ours, theirs) in [
            ("price", g.price, p.price),
            ("delta", g.delta, p.delta),
            ("gamma", g.gamma, p.gamma),
            ("vega", g.vega, p.vega),
            ("theta", g.theta, p.theta),
            ("vanna", g.vanna, p.vanna),
            ("volga", g.volga, p.volga),
        ] {
            assert!(
                close(ours, theirs, 1e-7, 1e-9),
                "point {i} {name}: {ours} vs {theirs}"
            );
        }
    }
}

#[test]
fn price_matches_payoff_integration() {
    for (i, p) in reference().iter().enumerate() {
        let ours = vol::price(&curve(p), p.strike, p.sigma, p.call);
        assert!(close(ours, p.integrated, 1e-9, 1e-9), "point {i}: {ours} vs {}", p.integrated);
    }
}

#[test]
fn implied_vol_recovers_reference_sigma() {
    let mut checked = 0;
    for (i, p) in reference().iter().enumerate() {
        if p.vega < MIN_VEGA {
            continue;
        }
        let iv = vol::implied(&curve(p), p.strike, p.price, p.call).unwrap();
        assert!((iv - p.sigma).abs() < 1e-7, "point {i}: {iv} vs {}", p.sigma);
        checked += 1;
    }
    assert!(checked > 150, "only {checked} points checked");
}

#[test]
fn hull_textbook_values() {
    // Hull: S 42, K 40, r 10 %, σ 20 %, T 0.5, no dividends: call 4.76, put 0.81.
    let c = Curve {
        spot: 42.,
        forward: 42. * (0.1_f64 * 0.5).exp(),
        rate: 0.1,
        years: 0.5,
    };
    assert_eq!((vol::price(&c, 40., 0.2, true) * 100.).round() / 100., 4.76);
    assert_eq!((vol::price(&c, 40., 0.2, false) * 100.).round() / 100., 0.81);
}

#[test]
fn parity_forward_with_nonzero_carry() {
    // Quotes built from a known forward; spreads of 0.05 around fair value.
    let c = Curve {
        spot: 330.,
        forward: 331.4,
        rate: 0.04,
        years: 32. / 365.,
    };
    let quotes: Vec<vol::StrikeQuote> = [320., 325., 330., 335., 340.]
        .iter()
        .map(|&k| {
            let (cp, pp) = (vol::price(&c, k, 0.27, true), vol::price(&c, k, 0.27, false));
            vol::StrikeQuote {
                strike: k,
                call_bid: cp - 0.05,
                call_ask: cp + 0.05,
                put_bid: pp - 0.05,
                put_ask: pp + 0.05,
            }
        })
        .collect();
    let f = vol::parity_forward(&quotes, c.discount()).unwrap();
    assert!(f.consistent);
    assert!((f.value - 331.4).abs() < 1e-9, "{}", f.value);
    let smile = vol::Smile::from_quotes(c, &quotes);
    let half = smile.at_half_delta().unwrap();
    assert!((half.sigma - 0.27).abs() < 1e-6);
    assert!(!half.extrapolated);
}

#[test]
fn years_to_expiry_ends_at_new_york_close() {
    use chrono::{NaiveDate, TimeZone, Utc};
    // 15 Jan 2027 16:00 New York = 21:00 UTC; one day before that instant is exactly 1/365.
    let expiry = NaiveDate::from_ymd_opt(2027, 1, 15).unwrap();
    let now = Utc.with_ymd_and_hms(2027, 1, 14, 21, 0, 0).unwrap();
    assert!((vol::years_to_expiry(now, expiry) - 1. / 365.).abs() < 1e-12);
}
