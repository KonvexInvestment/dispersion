//! Single-expiry integer straddles. Exposure is USD per SPX IV point.
use crate::{
    market::{Leg, MULT, Pair},
    selection::{Beta, Fit, Settings},
};
use anyhow::{Result, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub symbol: String,
    pub sector: String,
    pub class: String,
    pub strike: f64,
    pub call: Leg,
    pub put: Leg,
    pub beta: Beta,
    pub weight: f64,
    pub target: f64,
    pub qty: i32,
    pub cap: i32,
    pub spot: f64,
    pub iv: f64,
    pub oi: u32,
    pub spread: f64,
    pub raw: f64,
    pub factor: f64,
    pub stress: f64,
    pub theta: f64,
    pub gamma1: f64,
    pub delta1: f64,
    pub premium: f64,
    pub crossing: f64,
    pub oi_time: i64,
}
impl Row {
    pub fn from_pair(p: &Pair, beta: Beta, qty: i32, target: f64, weight: f64, cap: i32) -> Self {
        let n = qty as f64;
        let raw = n * p.vega();
        let delta1 = n * p.delta() * p.spot() * 0.01;
        let gamma1 = 0.5 * n * p.gamma() * (p.spot() * 0.01).powi(2);
        let premium = n * MULT * (p.call.mid() + p.put.mid());
        let crossing = 0.5 * n.abs() * MULT * ((p.call.ask - p.call.bid) + (p.put.ask - p.put.bid));
        Self {
            symbol: p.symbol.clone(),
            sector: p.sector.clone(),
            class: p.class.clone(),
            strike: p.strike,
            call: p.call.clone(),
            put: p.put.clone(),
            qty,
            target,
            weight,
            cap,
            spot: p.spot(),
            iv: p.iv(),
            oi: p.oi(),
            spread: p.spread(),
            raw,
            factor: raw * beta.level,
            stress: raw * beta.stress,
            beta,
            theta: n * p.theta(),
            gamma1,
            delta1,
            premium,
            crossing,
            oi_time: p.oi_time,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Book {
    pub rows: Vec<Row>,
    pub single: f64,
    pub index: f64,
    pub residual: f64,
    pub pct: f64,
    pub raw: f64,
    pub stress: f64,
    pub theta: f64,
    pub gamma1: f64,
    pub delta1: f64,
    pub premium: f64,
    pub crossing: f64,
    pub uncertainty: f64,
    pub distance: f64,
}
impl Book {
    pub fn total(mut rows: Vec<Row>) -> Self {
        let v = rows[1..].iter().map(|r| r.raw.abs()).sum::<f64>();
        for r in &mut rows[1..] {
            r.weight = r.raw.abs() / v;
        }
        rows[1..].sort_by(|a, b| b.weight.total_cmp(&a.weight));
        let sum = |f: fn(&Row) -> f64| rows.iter().map(f).sum::<f64>();
        let index = rows[0].factor;
        let single = rows[1..].iter().map(|x| x.factor).sum::<f64>();
        let residual = single + index;
        Self {
            single,
            index,
            residual,
            pct: residual / index.abs() * 100.,
            raw: sum(|r| r.raw),
            stress: sum(|r| r.stress),
            theta: sum(|r| r.theta),
            gamma1: sum(|r| r.gamma1),
            delta1: sum(|r| r.delta1),
            premium: sum(|r| r.premium),
            crossing: sum(|r| r.crossing),
            uncertainty: sum(|r| r.raw.abs() * r.beta.se * 0.9),
            distance: 0.5 * sum(|r| (r.target - r.weight).abs()),
            rows,
        }
    }
}

// Coordinate search on the integer lattice. Every trial preserves sign and
// capacity. Two simultaneous changes permit crossing a single-lot barrier.
fn allocate(ideal: &[f64], units: &[f64], caps: &[i32], goal: f64, tol: f64) -> Vec<i32> {
    let mut q: Vec<_> = ideal
        .iter()
        .zip(caps)
        .map(|(z, c)| (*z).round().clamp(1., *c as f64) as i32)
        .collect();
    let n = q.len();
    let exposure = |q: &[i32]| q.iter().zip(units).map(|(&a, b)| a as f64 * b).sum::<f64>();
    let deviation = |i: usize, z: i32| ((z as f64 - ideal[i]) * units[i] / goal).powi(2);
    let loss = |x: f64| {
        let e = (x / goal - 1.).abs();
        8. * e * e + 20000. * (e - tol * 0.25).max(0.).powi(2)
    };
    // First replace risk missing because of caps, in proportion to targets.
    for _ in 0..n + 1 {
        let remaining = goal - exposure(&q);
        if remaining <= goal * tol * 0.25 {
            break;
        }
        let free = (0..n)
            .filter(|&i| q[i] < caps[i])
            .map(|i| ideal[i] * units[i])
            .sum::<f64>();
        if free <= 0. {
            break;
        }
        let before = q.clone();
        for i in 0..n {
            q[i] = q[i]
                .saturating_add((remaining * ideal[i] / free).round() as i32)
                .min(caps[i]);
        }
        if q == before {
            break;
        }
    }
    for _ in 0..300 {
        let risk = exposure(&q);
        let mut best = loss(risk);
        let mut action = None;
        for i in 0..n {
            for dx in [-1, 1] {
                if !(1..=caps[i]).contains(&(q[i] + dx)) {
                    continue;
                }
                let first = risk + dx as f64 * units[i];
                let dev = deviation(i, q[i] + dx) - deviation(i, q[i]);
                if loss(first) + dev < best - 1e-14 {
                    best = loss(first) + dev;
                    action = Some((i, dx, i, 0));
                }
                for j in i + 1..n {
                    for dy in [-1, 1] {
                        if !(1..=caps[j]).contains(&(q[j] + dy)) {
                            continue;
                        }
                        let val =
                            loss(first + dy as f64 * units[j]) + dev + deviation(j, q[j] + dy)
                                - deviation(j, q[j]);
                        if val < best - 1e-14 {
                            best = val;
                            action = Some((i, dx, j, dy));
                        }
                    }
                }
            }
        }
        let Some((i, dx, j, dy)) = action else { break };
        q[i] += dx;
        q[j] += dy;
    }
    q
}
struct Input {
    weight: f64,
    beta: f64,
    vega: f64,
    cap: i32,
}
fn quantities(input: &[Input], goal: f64, tolerance: f64) -> Result<Vec<i32>> {
    ensure!(goal > 0.01 && goal.is_finite(), "Index-Vega zu klein");
    ensure!(
        input.iter().all(|x| x.vega > 1e-6 && x.vega.is_finite()),
        "Einzel-Vega zu klein"
    );
    let scale = goal / input.iter().map(|x| x.weight * x.beta).sum::<f64>();
    let ideal: Vec<_> = input.iter().map(|x| x.weight * scale / x.vega).collect();
    let units: Vec<_> = input.iter().map(|x| x.beta * x.vega).collect();
    let caps: Vec<_> = input.iter().map(|x| x.cap).collect();
    ensure!(caps.iter().all(|c| *c > 0), "OI-Kapazität erschöpft");
    Ok(allocate(&ideal, &units, &caps, goal, tolerance * 0.01))
}

pub fn size(fit: &Fit<'_>, s: &Settings) -> Result<Book> {
    let index = &fit.basket[0];
    let stocks = &fit.basket[1..];
    let goal = index.unit() * s.lots as f64;
    let input: Vec<_> = stocks
        .iter()
        .zip(&fit.weights)
        .map(|(x, w)| Input {
            weight: *w,
            beta: x.beta.level,
            vega: x.pair.vega(),
            cap: x.capacity(),
        })
        .collect();
    let q = quantities(&input, goal, s.tolerance)?;
    let direction = if s.reverse { -1 } else { 1 };
    let mut rows = vec![Row::from_pair(
        index.pair,
        index.beta.clone(),
        -direction * s.lots,
        0.,
        0.,
        index.capacity(),
    )];
    for (i, x) in stocks.iter().enumerate() {
        rows.push(Row::from_pair(
            x.pair,
            x.beta.clone(),
            direction * q[i],
            fit.weights[i],
            0.,
            input[i].cap,
        ));
    }
    Ok(Book::total(rows))
}

#[derive(Debug, Serialize)]
pub struct Resize {
    pub residual: f64,
    pub pct: f64,
    pub contracts: i64,
    pub spread: f64,
    pub outside: Vec<String>,
    pub distance: f64,
}
impl Book {
    /// Assess fixed-strike turnover only. The repriced exposures are immutable
    /// diagnostics. They can never replace quotes or the held quantities.
    pub fn resize(&self, exposures: &[(String, f64)], spot: f64, tolerance: f64) -> Option<Resize> {
        if self.rows.len() != exposures.len()
            || !self
                .rows
                .iter()
                .zip(exposures)
                .all(|(r, (s, _))| r.symbol == *s)
        {
            return None;
        }
        let index = exposures[0].1;
        let input: Vec<_> = self.rows[1..]
            .iter()
            .zip(&exposures[1..])
            .map(|(r, (_, v))| Input {
                weight: r.target,
                beta: r.beta.level,
                vega: v / (r.qty as f64 * r.beta.level),
                cap: r.cap,
            })
            .collect();
        let q = quantities(&input, index.abs(), tolerance).ok()?;
        let mut residual = index;
        let mut contracts = 0;
        let mut spread = 0.;
        let raw = input
            .iter()
            .zip(&q)
            .map(|(x, lots)| x.vega * (*lots as f64))
            .sum::<f64>();
        let mut distance = 0.;
        for ((x, lots), r) in input.iter().zip(q).zip(&self.rows[1..]) {
            let change = (r.qty.abs() - lots).abs();
            contracts += 2 * i64::from(change);
            spread += f64::from(change) * r.crossing / f64::from(r.qty.abs());
            residual += f64::from(lots * r.qty.signum()) * x.vega * x.beta;
            distance += (f64::from(lots) * x.vega / raw - x.weight).abs() * 0.5;
        }
        let outside = self
            .rows
            .iter()
            .filter(|r| (r.strike / (r.spot * (1. + spot / 100.)) - 1.).abs() > 0.05)
            .map(|r| r.class.clone())
            .collect();
        Some(Resize {
            residual,
            pct: residual / index.abs() * 100.,
            contracts,
            spread,
            outside,
            distance,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_size_keeps_tracking_even_when_distortion_can_zero_vega() {
        let k = 1700. / 1.08;
        let q = allocate(
            &[k * 0.4 / 50., k * 0.6 / 85.],
            &[30., 119.],
            &[20, 20],
            1700.,
            0.01,
        );
        assert_eq!(q, [13, 11]);
        assert_eq!(30 * q[0] + 119 * q[1] - 1700, -1);
        // 17 and 10 would give exact zero but imply a 50/50 raw-vega mix.
    }
    #[test]
    fn capacity_and_positive_lots_are_hard_constraints() {
        for n in [10, 15] {
            for target in [0.1, 100., 1000., 1000000.] {
                let caps: Vec<_> = (1..=n).map(|k| k as i32 * 3).collect();
                let q = allocate(&vec![target / 100.; n], &vec![10.; n], &caps, target, 0.01);
                assert!(q.iter().zip(&caps).all(|(&x, &cap)| x >= 1 && x <= cap));
            }
        }
    }
}
