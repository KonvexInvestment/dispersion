mod common;
use dispersion::{report::analyze, selection::Settings, turnover::between};
#[test]
fn same_qty_same_conids_no_turnover_and_changed_strike_charges_both_sides() {
    let book = analyze(&common::fixture(), &Settings::default(), None, None)
        .unwrap()
        .book;
    let mut new = book.clone();
    new.rows.reverse();
    let same = between(&book, &new).unwrap();
    assert!(same.contracts == 0 && same.spread == 0.);
    let r = new.rows.last_mut().unwrap();
    r.call.id += 1000;
    r.put.id += 1000;
    r.strike += 20.;
    r.crossing *= 2.;
    let roll = between(&book, &new).unwrap();
    assert_eq!(roll.contracts, 4 * i64::from(book.rows[0].qty.abs()));
    assert!((roll.spread - 3. * book.rows[0].crossing).abs() < 1e-8);
    assert!(!roll.rows[0].same_pair);
}
#[test]
fn full_flip_and_a_single_lot_use_the_actual_number_of_option_contracts() {
    let snap = common::fixture();
    let base = analyze(&snap, &Settings::default(), None, None)
        .unwrap()
        .book;
    let rev = analyze(
        &snap,
        &Settings {
            reverse: true,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap()
    .book;
    let roll = between(&base, &rev).unwrap();
    assert_eq!(
        roll.contracts,
        base.rows
            .iter()
            .map(|r| 4 * i64::from(r.qty.abs()))
            .sum::<i64>()
    );
    assert!((roll.spread - 2. * base.crossing).abs() < 1e-8);
    let mut next = base.clone();
    let r = &mut next.rows[0];
    let unit = r.crossing / f64::from(r.qty.abs());
    r.qty -= 1;
    r.crossing += unit;
    let partial = between(&base, &next).unwrap();
    assert_eq!(partial.contracts, 2);
    assert!((partial.spread - unit).abs() < 1e-8);
    next.rows[0].strike += 5.;
    assert!(between(&base, &next).is_err());
}
