use chrono::{Days, NaiveDate};
use dispersion::market::{Day, Leg, Pair, Snapshot, default_expiry};
pub fn fixture() -> Snapshot {
    let date = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let captured = date.and_hms_opt(21, 0, 0).unwrap().and_utc().timestamp();
    let expiry = default_expiry(date);
    let mut pairs = vec![];
    for i in 0..=20 {
        let index = i == 0;
        let symbol = if index {
            "SPX".to_owned()
        } else {
            format!("T{}", (b'A' + i) as char)
        };
        let spot = if index { 6000. } else { 120. + 8. * i as f64 };
        let vol = if index { 0.20 } else { 0.32 };
        let history = (0..200)
            .map(|j| {
                let x = j as f64;
                let shared = 0.01 * (x * 1.1).sin() + 0.02 * (x * 0.19).cos();
                let idio = if index {
                    0.
                } else {
                    0.004 * (x * (0.2 + i as f64 * 0.12)).cos()
                };
                Day {
                    date: date - Days::new(199 - j),
                    close: spot * (1. + shared + idio),
                    iv: vol + 0.02 * (x * 0.41).cos(),
                }
            })
            .collect();
        let leg = |call: bool| Leg {
            id: 1 + i as i32 * 2 + if call { 0 } else { 1 },
            local: format!("{} {}", symbol, if call { "C" } else { "P" }),
            oi: 10000,
            bid: 4.95,
            ask: 5.05,
            iv: vol,
            delta: if call { 0.51 } else { -0.49 },
            gamma: 0.01,
            theta: -0.1,
            vega: if index { 7.5 } else { 0.25 },
            spot,
            model: 5.,
            received: captured,
        };
        pairs.push(Pair {
            class: if index { "SPXW".into() } else { symbol.clone() },
            sector: format!("Sector{}", i % 5),
            expiry,
            strike: spot,
            call: leg(true),
            put: leg(false),
            symbol,
            frozen: true,
            history,
            oi_time: captured,
            strikes_checked: 4,
        });
    }
    Snapshot {
        version: 228,
        port: 7496,
        expiry,
        captured,
        total: pairs.len(),
        pairs,
        frozen: true,
        issues: vec![],
        sessions: vec![],
        schema: 2,
        capture: None,
        demo: false,
    }
}
