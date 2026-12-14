use super::*;
#[test]
fn new_models_must_pass_index_and_stock_limits() {
    let snap = crate::common::fixture();
    let p = Settings::default();
    let ok = analyze(&snap, &p, None, None).unwrap();
    assert!(admit(&ok, &p).is_ok());
    let faults: [fn(&mut Report); 6] = [
        |v| v.book.pct = 1.01,
        |v| v.book.pct = f64::NAN,
        |v| v.book.rows[0].oi = 400,
        |v| v.book.rows[0].cap = 1,
        |v| v.book.rows[1].spread = 0.25,
        |v| v.book.rows[4].spot *= 0.80,
    ];
    for update in faults {
        let mut r = ok.clone();
        update(&mut r);
        assert!(admit(&r, &p).is_err());
    }
}

#[test]
fn filter_change_requires_a_clean_report_after_market_data_refresh() {
    let snap = crate::common::fixture();
    let plan = Settings::default();
    let mut report = analyze(&snap, &plan, None, None).unwrap();
    report.checks.clear();
    assert!(admit_plan(&report, &plan, true).is_ok());
    report
        .checks
        .push("Stress-Vega über 5 % des Index-Vegas".into());
    let reason = admit_plan(&report, &plan, true).unwrap_err().to_string();
    assert!(reason.contains("Stress-Vega"));
    assert!(admit_plan(&report, &plan, false).is_ok());
    report.book.rows[1].cap = 0;
    for strict in [false, true] {
        assert!(admit_plan(&report, &plan, strict).is_err());
    }
}
