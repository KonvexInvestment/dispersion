//! Option mathematics on the forward.
//!
//! Conventions, used everywhere in the crate:
//! - Black-76 on the forward F, discount D = exp(-r·T).
//! - T in years of 365 calendar days, measured to 16:00 New York time on expiry.
//! - Carry c = ln(F/S)/T stays fixed under spot and time shocks, so F' = S'·exp(c·τ)
//!   and dF/dS = F/S. Single-stock options are American; they are approximated as
//!   European on the parity forward.
//! - Greeks per option unit (one share or one index point of underlying):
//!   delta per unit of spot, gamma per unit of spot, vega per vol point (0.01),
//!   theta per calendar day, vanna as vega change per 1 % spot move, volga as vega
//!   change per vol point. Dollar values are unit × 100 × quantity.

use anyhow::{Result, bail};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::America::New_York;

pub const MIN_VOL: f64 = 0.01;
pub const MAX_VOL: f64 = 5.0;
/// Inversion is refused below this vega per vol point (price units per option unit).
pub const MIN_VEGA: f64 = 1e-4;

pub fn cdf(x: f64) -> f64 {
    0.5 * libm::erfc(-x / std::f64::consts::SQRT_2)
}

pub fn pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2. * std::f64::consts::PI).sqrt()
}

/// Years from `now` to 16:00 New York time on `expiry`, in calendar days / 365.
pub fn years_to_expiry(now: DateTime<Utc>, expiry: NaiveDate) -> f64 {
    let close = expiry.and_hms_opt(16, 0, 0).expect("valid time");
    let close = New_York
        .from_local_datetime(&close)
        .single()
        .expect("16:00 New York is unambiguous")
        .with_timezone(&Utc);
    (close - now).num_milliseconds() as f64 / (365. * 86_400_000.)
}

/// Inputs shared by all strikes of one expiry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub spot: f64,
    pub forward: f64,
    pub rate: f64,
    pub years: f64,
}

impl Curve {
    pub fn discount(&self) -> f64 {
        (-self.rate * self.years).exp()
    }
    pub fn carry(&self) -> f64 {
        (self.forward / self.spot).ln() / self.years
    }
    /// The same expiry after a spot move and elapsed calendar days, carry held fixed.
    pub fn shifted(&self, spot: f64, days: f64) -> Self {
        let years = (self.years - days / 365.).max(0.);
        Self {
            spot,
            forward: spot * (self.carry() * years).exp(),
            rate: self.rate,
            years,
        }
    }
}

fn d1(f: f64, k: f64, sigma: f64, t: f64) -> f64 {
    let sd = sigma * t.sqrt();
    (f / k).ln() / sd + sd / 2.
}

/// Discounted Black-76 price.
pub fn price(c: &Curve, strike: f64, sigma: f64, call: bool) -> f64 {
    let d = c.discount();
    if c.years <= 0. || sigma <= 0. {
        let intrinsic = if call { c.forward - strike } else { strike - c.forward };
        return d * intrinsic.max(0.);
    }
    let d1 = d1(c.forward, strike, sigma, c.years);
    let d2 = d1 - sigma * c.years.sqrt();
    if call {
        d * (c.forward * cdf(d1) - strike * cdf(d2))
    } else {
        d * (strike * cdf(-d2) - c.forward * cdf(-d1))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Greeks {
    pub price: f64,
    pub delta: f64,
    pub gamma: f64,
    pub vega: f64,
    pub theta: f64,
    pub vanna: f64,
    pub volga: f64,
}

impl Greeks {
    pub fn scaled(self, units: f64) -> Self {
        Self {
            price: self.price * units,
            delta: self.delta * units,
            gamma: self.gamma * units,
            vega: self.vega * units,
            theta: self.theta * units,
            vanna: self.vanna * units,
            volga: self.volga * units,
        }
    }
}

impl std::ops::Add for Greeks {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self {
            price: self.price + o.price,
            delta: self.delta + o.delta,
            gamma: self.gamma + o.gamma,
            vega: self.vega + o.vega,
            theta: self.theta + o.theta,
            vanna: self.vanna + o.vanna,
            volga: self.volga + o.volga,
        }
    }
}

/// Greeks per option unit in the units of the module documentation.
pub fn greeks(c: &Curve, strike: f64, sigma: f64, call: bool) -> Greeks {
    let p = price(c, strike, sigma, call);
    if c.years <= 0. || sigma <= 0. {
        let itm = if call { c.forward > strike } else { c.forward < strike };
        let sign = if call { 1. } else { -1. };
        return Greeks {
            price: p,
            delta: if itm { sign } else { 0. },
            ..Greeks::default()
        };
    }
    let (f, s, t, d) = (c.forward, c.spot, c.years, c.discount());
    let sd = sigma * t.sqrt();
    let d1 = d1(f, strike, sigma, t);
    let d2 = d1 - sd;
    let n = pdf(d1);
    let forward_delta = if call { cdf(d1) } else { cdf(d1) - 1. };
    let ratio = f / s;
    let vega_unit = d * f * n * t.sqrt();
    let dv_dt = -c.rate * p + d * (c.carry() * f * forward_delta + f * n * sigma / (2. * t.sqrt()));
    Greeks {
        price: p,
        delta: d * forward_delta * ratio,
        gamma: d * n * ratio * ratio / (f * sd),
        vega: vega_unit * 0.01,
        theta: -dv_dt / 365.,
        vanna: -d * n * d2 / sigma * ratio * 0.01 * 0.01 * s,
        volga: vega_unit * d1 * d2 / sigma * 0.01 * 0.01,
    }
}

/// Implied volatility from a discounted option price.
pub fn implied(c: &Curve, strike: f64, value: f64, call: bool) -> Result<f64> {
    let d = c.discount();
    let lower = d * if call { (c.forward - strike).max(0.) } else { (strike - c.forward).max(0.) };
    let upper = d * if call { c.forward } else { strike };
    if !value.is_finite() || c.years <= 0. {
        bail!("Preis oder Laufzeit ungültig");
    }
    if value <= lower || value >= upper {
        bail!("Preis {value:.4} außerhalb der Arbitrage-Schranken ({lower:.4}, {upper:.4})");
    }
    let f = |s: f64| price(c, strike, s, call) - value;
    let (lo, hi) = (f(MIN_VOL), f(MAX_VOL));
    if lo > 0. || hi < 0. {
        bail!("Implizite Vola außerhalb von 1–500 %");
    }
    let mut sigma = (2. * std::f64::consts::PI / c.years).sqrt() * value / (d * c.forward);
    sigma = sigma.clamp(MIN_VOL, MAX_VOL);
    let (mut a, mut b) = (MIN_VOL, MAX_VOL);
    for _ in 0..100 {
        let diff = f(sigma);
        if diff.abs() < 1e-12 * value.max(1e-8) {
            break;
        }
        if diff > 0. {
            b = sigma;
        } else {
            a = sigma;
        }
        let vega = greeks(c, strike, sigma, call).vega * 100.;
        let next = sigma - diff / vega;
        sigma = if vega > 0. && next > a && next < b { next } else { (a + b) / 2. };
        if b - a < 1e-14 {
            break;
        }
    }
    if greeks(c, strike, sigma, call).vega < MIN_VEGA {
        bail!("Vega zu klein für eine stabile Inversion");
    }
    Ok(sigma)
}

/// Bid and ask of call and put at one strike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrikeQuote {
    pub strike: f64,
    pub call_bid: f64,
    pub call_ask: f64,
    pub put_bid: f64,
    pub put_ask: f64,
}

impl StrikeQuote {
    pub fn valid(&self) -> bool {
        self.call_bid > 0.
            && self.put_bid > 0.
            && self.call_ask >= self.call_bid
            && self.put_ask >= self.put_bid
            && [self.call_bid, self.call_ask, self.put_bid, self.put_ask]
                .iter()
                .all(|x| x.is_finite())
    }
    pub fn call_mid(&self) -> f64 {
        (self.call_bid + self.call_ask) / 2.
    }
    pub fn put_mid(&self) -> f64 {
        (self.put_bid + self.put_ask) / 2.
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forward {
    pub value: f64,
    /// All parity intervals overlap.
    pub consistent: bool,
    pub strikes: usize,
}

/// Common forward from the put-call parity intervals of all strikes with valid quotes.
pub fn parity_forward(quotes: &[StrikeQuote], discount: f64) -> Result<Forward> {
    let intervals: Vec<(f64, f64)> = quotes
        .iter()
        .filter(|q| q.valid())
        .map(|q| {
            (
                q.strike + (q.call_bid - q.put_ask) / discount,
                q.strike + (q.call_ask - q.put_bid) / discount,
            )
        })
        .collect();
    if intervals.is_empty() {
        bail!("Kein Strike mit gültigem Bid und Ask für Call und Put");
    }
    let lo = intervals.iter().map(|x| x.0).fold(f64::MIN, f64::max);
    let hi = intervals.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    if lo <= hi {
        return Ok(Forward {
            value: (lo + hi) / 2.,
            consistent: true,
            strikes: intervals.len(),
        });
    }
    let mut mids: Vec<(f64, f64)> = intervals
        .iter()
        .map(|(a, b)| ((a + b) / 2., 1. / (b - a).max(1e-9)))
        .collect();
    mids.sort_by(|x, y| x.0.total_cmp(&y.0));
    let total: f64 = mids.iter().map(|x| x.1).sum();
    let mut seen = 0.;
    let mut value = mids[mids.len() - 1].0;
    for (m, w) in &mids {
        seen += w;
        if seen >= total / 2. {
            value = *m;
            break;
        }
    }
    Ok(Forward {
        value,
        consistent: false,
        strikes: intervals.len(),
    })
}

/// Implied volatility per strike from the out-of-the-money mid.
#[derive(Clone, Debug, PartialEq)]
pub struct Smile {
    pub curve: Curve,
    /// (strike, sigma), sorted by strike.
    pub points: Vec<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmileVol {
    pub sigma: f64,
    pub extrapolated: bool,
}

impl Smile {
    pub fn from_quotes(curve: Curve, quotes: &[StrikeQuote]) -> Self {
        let mut points: Vec<(f64, f64)> = quotes
            .iter()
            .filter(|q| q.valid())
            .filter_map(|q| {
                let call = q.strike >= curve.forward;
                let mid = if call { q.call_mid() } else { q.put_mid() };
                implied(&curve, q.strike, mid, call).ok().map(|s| (q.strike, s))
            })
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.dedup_by(|a, b| a.0 == b.0);
        Self { curve, points }
    }

    /// Volatility at log-moneyness ln(K/F): total variance linear in between, flat outside.
    pub fn at_log_moneyness(&self, k: f64) -> Option<SmileVol> {
        let t = self.curve.years;
        let xs: Vec<(f64, f64)> = self
            .points
            .iter()
            .map(|(strike, s)| ((strike / self.curve.forward).ln(), s * s * t))
            .collect();
        let (first, last) = (xs.first()?, xs.last()?);
        if k <= first.0 {
            return Some(SmileVol {
                sigma: (first.1 / t).sqrt(),
                extrapolated: k < first.0,
            });
        }
        if k >= last.0 {
            return Some(SmileVol {
                sigma: (last.1 / t).sqrt(),
                extrapolated: k > last.0,
            });
        }
        let i = xs.partition_point(|x| x.0 <= k);
        let ((a, va), (b, vb)) = (xs[i - 1], xs[i]);
        let w = va + (vb - va) * (k - a) / (b - a);
        Some(SmileVol {
            sigma: (w / t).sqrt(),
            extrapolated: false,
        })
    }

    pub fn at_strike(&self, strike: f64) -> Option<SmileVol> {
        self.at_log_moneyness((strike / self.curve.forward).ln())
    }

    /// Volatility where the undiscounted call delta N(d1) equals 0.5, i.e. ln(K/F) = σ²T/2.
    pub fn at_half_delta(&self) -> Option<SmileVol> {
        let t = self.curve.years;
        let g = |k: f64| -> Option<f64> { Some(k - self.at_log_moneyness(k)?.sigma.powi(2) * t / 2.) };
        let (mut a, mut b) = (0., 0.5_f64);
        if g(a)? > 0. {
            return None;
        }
        while g(b)? < 0. {
            b *= 2.;
            if b > 8. {
                return None;
            }
        }
        for _ in 0..200 {
            let m = (a + b) / 2.;
            if g(m)? < 0. {
                a = m;
            } else {
                b = m;
            }
        }
        self.at_log_moneyness((a + b) / 2.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(spot: f64, rate: f64, carry: f64, years: f64) -> Curve {
        Curve {
            spot,
            forward: spot * (carry * years).exp(),
            rate,
            years,
        }
    }

    #[test]
    fn hull_example() {
        // Hull, Options, Futures and Other Derivatives: S 42, K 40, r 10 %, σ 20 %, T 0.5.
        let c = curve(42., 0.1, 0.1, 0.5);
        assert!((price(&c, 40., 0.2, true) - 4.76).abs() < 0.005);
        assert!((price(&c, 40., 0.2, false) - 0.81).abs() < 0.005);
    }

    #[test]
    fn greeks_match_finite_differences() {
        let c = curve(100., 0.04, 0.02, 0.25);
        for &(k, s, call) in &[(90., 0.35, false), (100., 0.25, true), (115., 0.4, true)] {
            let g = greeks(&c, k, s, call);
            let h = 1e-3;
            let p = |cv: &Curve, sig: f64| price(cv, k, sig, call);
            let up = c.shifted(c.spot + h, 0.);
            let dn = c.shifted(c.spot - h, 0.);
            let delta = (p(&up, s) - p(&dn, s)) / (2. * h);
            let gamma = (p(&up, s) - 2. * p(&c, s) + p(&dn, s)) / (h * h);
            let vega = (p(&c, s + 1e-5) - p(&c, s - 1e-5)) / 2e-5 * 0.01;
            let theta = p(&c.shifted(c.spot, 1e-3), s) - p(&c, s);
            let theta = theta / 1e-3;
            let vega_at = |cv: &Curve, sig: f64| greeks(cv, k, sig, call).vega;
            let hs = c.spot * 1e-4;
            let vanna = (vega_at(&c.shifted(c.spot + hs, 0.), s) - vega_at(&c.shifted(c.spot - hs, 0.), s))
                / (2. * hs)
                * 0.01
                * c.spot;
            let volga = (vega_at(&c, s + 1e-5) - vega_at(&c, s - 1e-5)) / 2e-5 * 0.01;
            assert!((g.delta - delta).abs() < 1e-6, "delta {k}");
            assert!((g.gamma - gamma).abs() < 1e-4, "gamma {k}");
            assert!((g.vega - vega).abs() < 1e-6, "vega {k}");
            assert!((g.theta - theta).abs() < 1e-5, "theta {k} {} {}", g.theta, theta);
            assert!((g.vanna - vanna).abs() < 1e-6, "vanna {k} {} {}", g.vanna, vanna);
            assert!((g.volga - volga).abs() < 1e-6, "volga {k} {} {}", g.volga, volga);
        }
    }

    #[test]
    fn implied_round_trip_and_rejections() {
        let c = curve(7000., 0.04, 0.012, 31. / 365.);
        for &k in &[6000., 6800., 7000., 7300., 7800.] {
            for &s in &[0.08, 0.15, 0.4, 1.2] {
                for call in [true, false] {
                    let p = price(&c, k, s, call);
                    if greeks(&c, k, s, call).vega < MIN_VEGA {
                        continue;
                    }
                    let back = implied(&c, k, p, call).unwrap();
                    assert!((back - s).abs() < 1e-9, "{k} {s} {call}");
                }
            }
        }
        let intrinsic = c.discount() * (c.forward - 6800.);
        assert!(implied(&c, 6800., intrinsic - 0.01, true).is_err());
        assert!(implied(&c, 6800., c.discount() * c.forward + 1., true).is_err());
        assert!(implied(&c, 9000., 1e-9, true).is_err());
    }

    #[test]
    fn parity_forward_overlap_and_conflict() {
        let d = 0.997;
        let q = |k: f64, cb: f64, ca: f64, pb: f64, pa: f64| StrikeQuote {
            strike: k,
            call_bid: cb,
            call_ask: ca,
            put_bid: pb,
            put_ask: pa,
        };
        // Both intervals contain 100.5: [100.0, 101.0] and [100.2, 100.8] after discounting.
        let a = q(100., 2.0 * d, 3.0 * d, 2.0 * d, 2.0 * d);
        let b = q(101., 1.0 * d + 0.2 * d, 1.0 * d + 0.8 * d, 1.0 * d + 1.0 * d, 1.0 * d + 1.0 * d);
        let f = parity_forward(&[a, b], d).unwrap();
        assert!(f.consistent);
        assert!((f.value - 100.5).abs() < 1e-9, "{}", f.value);
        // Disjoint intervals: weighted median of mids, flagged.
        let c = q(100., 5. * d, 5.1 * d, 1. * d, 1. * d);
        let f = parity_forward(&[a, c], d).unwrap();
        assert!(!f.consistent);
    }

    #[test]
    fn half_delta_differs_from_forward_at_high_vol() {
        let c = curve(100., 0.04, 0.0, 0.5);
        let quotes: Vec<StrikeQuote> = (60..=160)
            .step_by(5)
            .map(|k| {
                let k = k as f64;
                let s = 0.8;
                let (cp, pp) = (price(&c, k, s, true), price(&c, k, s, false));
                StrikeQuote {
                    strike: k,
                    call_bid: cp,
                    call_ask: cp,
                    put_bid: pp,
                    put_ask: pp,
                }
            })
            .collect();
        let smile = Smile::from_quotes(c, &quotes);
        let half = smile.at_half_delta().unwrap();
        assert!((half.sigma - 0.8).abs() < 1e-9);
        let strike = c.forward * (0.8_f64.powi(2) * c.years / 2.).exp();
        assert!(strike - c.forward > 15., "0.5-delta strike {strike} vs forward {}", c.forward);
    }
}
