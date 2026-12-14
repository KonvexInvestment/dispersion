use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::Europe::Berlin;
pub fn num(v: f64, places: usize) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let raw = format!("{:.*}", places, v.abs());
    let (a, b) = raw.split_once('.').unwrap_or((&raw, ""));
    let mut s = String::new();
    if v < 0. && raw.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        s.push('−');
    }
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i).is_multiple_of(3) {
            s.push('.');
        }
        s.push(c);
    }
    if !b.is_empty() {
        s.push(',');
        s.push_str(b);
    }
    s
}
pub fn signed(x: f64, p: usize) -> String {
    let s = num(x, p);
    if x > 0. && s.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        format!("+{s}")
    } else {
        s
    }
}
pub fn pct(v: f64) -> String {
    format!("{} %", num(v * 100., 1))
}
pub fn percent(v: f64, p: usize) -> String {
    format!("{} %", num(v, p))
}
pub fn usd(v: f64) -> String {
    format!("{} $", num(v, 0))
}
pub fn cash(v: f64, p: usize) -> String {
    format!("{} $", signed(v, p))
}
pub fn amount(v: f64) -> String {
    format!("{} $", num(v, 2))
}
pub fn strike(v: f64) -> String {
    num(v, if v.fract() == 0. { 0 } else { 2 })
}
pub fn short(d: NaiveDate) -> String {
    let m = [
        "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
        "Dez.",
    ];
    format!("{}. {}", d.day(), m[d.month0() as usize])
}
pub fn date(d: NaiveDate) -> String {
    format!("{} {}", short(d), d.year())
}
pub fn timestamp(t: i64, f: &str) -> String {
    DateTime::<Utc>::from_timestamp(t, 0)
        .filter(|_| t > 0)
        .map_or_else(
            || "–".into(),
            |v| v.with_timezone(&Berlin).format(f).to_string(),
        )
}
pub fn when(t: i64) -> String {
    timestamp(t, "%d.%m.%Y  ·  %H:%M:%S")
}
pub fn clock(t: i64) -> String {
    timestamp(t, "%H:%M:%S")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correct_units_and_decimal_separators() {
        assert_eq!(num(1200123.569, 2), "1.200.123,57");
        assert_eq!(num(-0.0001, 2), "0,00");
        assert_eq!(cash(-1.301, 2), "−1,30 $");
        assert_eq!(cash(121., 2), "+121,00 $");
        assert_eq!(pct(0.028), "2,8 %");
    }
}
