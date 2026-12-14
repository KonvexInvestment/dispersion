mod common;
use dispersion::{
    liquidity::compare, rebalance::quote_blocker, report::analyze, selection::Settings,
};

#[test]
fn legacy_oi_limit_applies_to_both_until_the_user_separates_them() {
    let old: Settings = serde_json::from_str(r#"{"min_oi":1750}"#).unwrap();
    assert_eq!(old.required_oi("SPX"), 1750);
    assert_eq!(old.required_oi("NVDA"), 1750);
    assert!(
        Settings {
            index_oi: Some(0),
            ..old.clone()
        }
        .validate()
        .is_err()
    );
    let mut snap = common::fixture();
    snap.pairs[0].call.oi = 780;
    let report = analyze(&snap, &old, None, None).unwrap();
    assert!(quote_blocker(&report.book, &old).unwrap().contains("SPXW"));
    let split = Settings {
        index_oi: Some(700),
        ..old
    };
    let allowed = analyze(&snap, &split, None, None).unwrap();
    assert!(quote_blocker(&allowed.book, &split).is_none());
    assert!(
        allowed
            .checks
            .iter()
            .all(|v| !v.contains("unter dem Minimum"))
    );
    assert_eq!(
        split,
        serde_json::from_slice::<Settings>(&serde_json::to_vec(&split).unwrap()).unwrap()
    );
}

#[test]
fn tightening_filters_preserves_expiry_exclusions_index_lots_and_direction() {
    let mut snap = common::fixture();
    snap.pairs[0].call.oi = 900;
    for (i, p) in snap.pairs.iter_mut().enumerate().skip(1) {
        p.call.oi = 500 + 300 * i as u32;
        p.put.ask += 0.1 * (i % 3) as f64;
    }
    for count in [10, 15] {
        let plan = Settings {
            count,
            reverse: true,
            lots: 3,
            excluded: vec!["TG".into()],
            ..Default::default()
        };
        let base = analyze(&snap, &plan, None, None).unwrap();
        let data = compare(&snap, &plan).unwrap();
        assert_eq!(
            data.tried,
            data.duplicates + data.rejected + data.variants.len()
        );
        assert_eq!(data.variants[0].plan, plan);
        assert!(data.variants.len() > 1 && data.rejected > 0 && data.duplicates > 0);
        assert!(
            data.variants[1..]
                .windows(2)
                .all(|s| s[0].round_trip <= s[1].round_trip)
        );
        for v in data.variants {
            assert!(v.plan.min_oi >= plan.min_oi);
            assert!(v.plan.max_spread <= plan.max_spread);
            assert_eq!(v.plan.required_oi("SPX"), 500);
            assert_eq!(v.plan.count, count);
            assert_eq!(v.plan.excluded, plan.excluded);
            assert_eq!(v.plan.reverse, plan.reverse);
            assert!(!v.names.contains(&"TG".to_string()));
            let check = analyze(&snap, &v.plan, None, None).unwrap();
            assert!(v.min_oi >= v.plan.min_oi);
            assert!(v.residual.abs() <= plan.tolerance);
            assert_eq!(check.book.holdings()[0], base.book.holdings()[0]);
            assert_eq!(v.round_trip, check.book.crossing * 2.);
        }
    }
}

#[test]
fn tws_stock_records_parse_identically_to_plain_symbols_and_reject_other_contracts() {
    use dispersion::market::parse_universe;
    let base = "KO\nAAPL\nAMZN\nNVDA\nMS\nCSCO\nLRCX\nMETA\nUNH\nSBUX\nBRK.B";
    let tws = base
        .lines()
        .enumerate()
        .map(|(i, name)| {
            if i % 2 == 0 {
                format!("DES, {name}, STK, SMART,,,,")
            } else {
                format!(r#""SYM","{name}","NASDAQ""#)
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n");
    assert_eq!(parse_universe(&tws).unwrap(), parse_universe(base).unwrap());
    for bad in [
        "CON,1234,SMART",
        "DES,ABCD,OPT,SMART,20270115,15,CALL,100",
        "SYM,KO,SMART",
        "DES,X,STK,SMART,EUR",
        "SYM,AA,IBIS",
        "DES,MSFT,STK,SMART,ABC",
        "SYM,=SUM(),SMART",
        "SYM,SPX,SMART",
    ] {
        assert!(parse_universe(&format!("{tws}\n{bad}")).is_err());
    }
}
