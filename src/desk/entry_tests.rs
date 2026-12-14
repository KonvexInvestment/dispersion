use super::*;
#[test]
fn new_models_must_pass_index_and_stock_limits() {
    let snap = crate::common::fixture();
    let p = Settings::default();
    let ok = analyze(&snap, &p, None, None).unwrap();
    assert!(admit(&ok, &p).is_ok());
    let faults: [fn(&mut Report); 8] = [
        |v| v.book.pct = 2.01,
        |v| v.book.pct = f64::NAN,
        |v| v.book.rows[0].oi = 99,
        |v| v.book.rows[1].oi = 499,
        |v| v.book.rows[0].cap = 1,
        |v| v.book.rows[1].spread = 0.25,
        |v| v.book.rows[0].call.delta = v.book.rows[0].put.delta.abs() + 0.11,
        |v| v.book.rows[4].put.delta = -(v.book.rows[4].call.delta + 0.11),
    ];
    for update in faults {
        let mut r = ok.clone();
        update(&mut r);
        assert!(admit(&r, &p).is_err());
    }
}

#[test]
fn delta_that_drifts_between_preview_and_acceptance_blocks_the_entry() {
    let snap = crate::common::fixture();
    let p = Settings::default();
    let mut r = analyze(&snap, &p, None, None).unwrap();
    for row in &mut r.book.rows {
        row.put.delta = -0.45;
        row.call.delta = 0.54;
    }
    assert!(admit(&r, &p).is_ok(), "0.09 is inside the limit");
    r.book.rows[3].call.delta = 0.56;
    let reason = admit(&r, &p).unwrap_err().to_string();
    assert!(reason.contains("Straddle-Delta"), "{reason}");
}
