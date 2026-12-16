//! Full scan, schema 2: SPX and the 50 largest index members.
//!
//! Stage 1 reads contract details, daily closes, IB's daily implied
//! volatility and the strikes IB lists for the expiry. Stage 2 quotes calls
//! and puts around the forward until the 0.5-delta strike is bracketed
//! (bounded by ±8 % of the forward and a strike count). Open interest comes
//! with the same subscription (generic tick 101); missing open interest is
//! read afterwards for the strikes nearest to delta zero. Stage 3 adds wing
//! strikes for the names that can enter the basket and for SPXW, stage 4
//! quotes SPY, the MES future after the expiry and the Cboe reference indices.
//! Only market data and contract definitions are requested.
use super::*;
use tokio::sync::Semaphore;
use crate::capture::{
    self, Capture, Chain, HedgeQuote, Reference, StrikeRow, Surface, nearest, recenter, widen,
    wing_strikes,
};
use crate::vol;

/// Cboe indices read as explicit IND contracts at CBOE.
pub const REFERENCES: [&str; 8] = [
    "VIX", "COR1M", "COR3M", "VXAPL", "VXAZN", "VXGOG", "VXGS", "VXIBM",
];
/// Annual rate for discounting; dividends are in the parity forward.
pub const RATE: f64 = 0.04;
const FIRST_STOCK: usize = 7;
const FIRST_INDEX: usize = 9;
const ROUND_INDEX: usize = 6;
const MAX_STOCK: usize = 14;
const MAX_INDEX: usize = 24;
const BAND: f64 = 0.08;
/// Strikes nearest to delta zero whose open interest is read when the quote
/// did not carry it.
const OI_CANDIDATES: usize = 3;

pub struct ScanInput {
    pub expiry: NaiveDate,
    /// (symbol, weight in % of the fund), largest first, without SPX.
    pub names: Vec<(String, f64)>,
    pub weights_as_of: Option<NaiveDate>,
    /// Names that cannot enter the basket (earnings), with the reason;
    /// they get no wings.
    pub blocked: BTreeMap<String, String>,
    pub earnings_checksum: Option<String>,
    /// Eligible names, in weight order, that receive wing strikes.
    pub wings: usize,
}

impl ScanInput {
    /// Top-50 names of the weights; names without a clear earnings check
    /// up to the expiry are blocked from the basket and get no wings.
    pub fn new(
        expiry: NaiveDate,
        weights: &crate::inputs::Weights,
        earnings: Option<&crate::inputs::Earnings>,
        today: NaiveDate,
        count: usize,
    ) -> Self {
        let names = weights
            .top()
            .iter()
            .map(|r| (r.symbol.clone(), r.pct))
            .collect();
        use crate::inputs::Check;
        let blocked = weights
            .top()
            .iter()
            .filter_map(|r| {
                let why = match earnings.map(|e| e.check(&r.symbol, today, expiry)) {
                    Some(Check::Clear) => return None,
                    Some(Check::Event { date, timing }) => {
                        format!("Quartalszahlen {} ({timing:?}) vor Verfall", date.format("%d.%m.%Y"))
                    }
                    Some(Check::Unchecked(why)) => format!("Quartalstermin ungeprüft: {why}"),
                    None => "Keine Quartalsdatei".into(),
                };
                Some((r.symbol.clone(), why))
            })
            .collect();
        Self {
            expiry,
            names,
            weights_as_of: Some(weights.as_of),
            blocked,
            earnings_checksum: earnings.map(|e| e.checksum.clone()),
            wings: count + 5,
        }
    }
}

struct Prepared {
    chain: Chain,
    contracts: BTreeMap<i64, (Contract, Contract)>,
    sessions: Vec<crate::market::Session>,
    industry: String,
}

pub(super) fn key(strike: f64) -> i64 {
    (strike * 1000.).round() as i64
}

/// Completed daily values: today's bar counts only after 17:00 New York.
fn completed(series: BTreeMap<NaiveDate, f64>) -> Vec<(NaiveDate, f64)> {
    let now = Utc::now().with_timezone(&New_York);
    series
        .into_iter()
        .filter(|(date, _)| {
            *date < now.date_naive() || (*date == now.date_naive() && now.hour() >= 17)
        })
        .collect()
}

/// Days with both a close and an IV, as the factor diagnostic uses them.
pub fn joined(closes: &[(NaiveDate, f64)], ivs: &[(NaiveDate, f64)]) -> Vec<Day> {
    let iv: BTreeMap<_, _> = ivs.iter().copied().collect();
    closes
        .iter()
        .filter_map(|(date, close)| {
            let v = *iv.get(date)?;
            (v > 0. && v < 5.).then_some(Day {
                date: *date,
                close: *close,
                iv: v,
            })
        })
        .collect()
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.
    })
}

fn straddle_delta(r: &StrikeRow) -> Option<f64> {
    Some(r.call.as_ref()?.delta + r.put.as_ref()?.delta)
}

/// Trading strike: smallest |straddle delta| among strikes whose legs both
/// carry open interest at the floor and a spread within the limit. When no
/// strike qualifies, the strike with the smallest |straddle delta| among those
/// with known open interest is returned, so the basket view can show why the
/// name was refused.
pub fn trading_strike(chain: &Chain, floor: u32, max_spread: f64) -> Option<f64> {
    let known: Vec<_> = chain
        .rows
        .iter()
        .filter(|r| {
            r.call.as_ref().is_some_and(|l| l.oi > 0) && r.put.as_ref().is_some_and(|l| l.oi > 0)
        })
        .collect();
    let by_delta = |a: &&&StrikeRow, b: &&&StrikeRow| {
        straddle_delta(a)
            .unwrap()
            .abs()
            .total_cmp(&straddle_delta(b).unwrap().abs())
    };
    let eligible = known
        .iter()
        .filter(|r| {
            let (c, p) = (r.call.as_ref().unwrap(), r.put.as_ref().unwrap());
            c.oi.min(p.oi) >= floor && c.spread().max(p.spread()) * 100. <= max_spread
        })
        .min_by(by_delta);
    eligible
        .or_else(|| known.iter().min_by(by_delta))
        .map(|r| r.strike)
}

/// IB answers option strike lists (contract details without a strike) one
/// after another: about 5 s each on 16.12.2026. With ten scan jobs asking at
/// once, most lists waited past the timeout and two thirds of the names
/// dropped out. At most two lists are in flight, process-wide; the timeout
/// runs from the moment a list is asked for, and a list that times out is
/// asked for once more.
const STRIKE_LISTS: usize = 2;
const STRIKE_LIST_WAIT: Duration = Duration::from_secs(45);
const STRIKE_LIST_TRIES: u32 = 2;
static STRIKE_GATE: Semaphore = Semaphore::const_new(STRIKE_LISTS);

/// The most frequent reason legs stayed empty, as „n von m Legs: Grund“.
fn leg_summary(why: &[String], legs: usize) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for w in why {
        *counts.entry(w.as_str()).or_default() += 1;
    }
    let (reason, n) = counts.into_iter().max_by_key(|(_, n)| *n)?;
    Some(format!("{n} von {legs} Legs: {reason}"))
}

/// Runs `ask` behind `gate`, each try bounded by `wait`.
async fn gated<T, F, Fut>(gate: &Semaphore, wait: Duration, tries: u32, mut ask: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let _turn = gate.acquire().await?;
    for _ in 0..tries {
        if let Ok(v) = timeout(wait, ask()).await {
            return v;
        }
    }
    bail!(
        "Strike-Liste: Zeitüberschreitung, {tries} Versuche zu je {} s",
        wait.as_secs()
    )
}

impl Feed {
    pub(super) async fn listed(
        &self,
        under: &Contract,
        sym: &str,
        d: NaiveDate,
    ) -> Result<BTreeMap<i64, (Contract, Contract)>> {
        let class = option_class(sym);
        let query = Contract::options_on(under)?
            .expiring(expiry(d)?)
            .trading_class(class)
            .build();
        let details = gated(&STRIKE_GATE, STRIKE_LIST_WAIT, STRIKE_LIST_TRIES, || async {
            self.pace().await;
            Ok(self.client.contract_details(&query).fetch().await?)
        })
        .await?;
        let date = format_expiry(d);
        let mut calls = BTreeMap::new();
        let mut puts = BTreeMap::new();
        for x in details {
            let c = x.contract;
            let ok = c.contract_id > 0
                && c.multiplier == Some(MULT)
                && c.trading_class == class
                && c.currency == "USD"
                && c.security_type == Some(SecurityType::Option)
                && c.last_trade_date_or_contract_month
                    .as_ref()
                    .is_some_and(|e| e.to_string() == date);
            let Some(k) = c.strike.filter(|k| *k > 0. && ok) else {
                continue;
            };
            match c.right {
                Some(OptionRight::Call) => calls.insert(key(k), c),
                Some(OptionRight::Put) => puts.insert(key(k), c),
                None => None,
            };
        }
        let out: BTreeMap<_, _> = calls
            .into_iter()
            .filter_map(|(k, c)| Some((k, (c, puts.remove(&k)?))))
            .collect();
        ensure!(!out.is_empty(), "Keine gelisteten {class}-Paare für {d}");
        Ok(out)
    }

    async fn prepare(&self, sym: &str, weight: f64, d: NaiveDate) -> Result<Prepared> {
        let detail = self.underlying_details(sym).await?;
        let sessions = regular_hours(&detail)?;
        let industry = detail.industry.trim().to_owned();
        let c = underlying(sym);
        let closes = completed(
            self.history(&c, WhatToShow::Trades)
                .await
                .context("Tageskurse")?,
        );
        ensure!(closes.len() >= 64, "Zu wenige Tageskurse ({})", closes.len());
        // IB's IV series is a separate input: a missing day removes no close.
        let mut note = None;
        let ivs = match self.history(&c, WhatToShow::OptionImpliedVolatility).await {
            Ok(v) => completed(v),
            Err(e) => {
                note = Some(format!("IB-IV-Historie fehlt: {e:#}"));
                vec![]
            }
        };
        let contracts = self.listed(&detail.contract, sym, d).await?;
        let listed = contracts.values().map(|(c, _)| c.strike.unwrap()).collect();
        Ok(Prepared {
            chain: Chain {
                symbol: sym.into(),
                class: option_class(sym).into(),
                weight,
                spot: closes.last().unwrap().1,
                listed,
                rows: vec![],
                closes,
                ivs,
                issue: note,
            },
            contracts,
            sessions,
            industry,
        })
    }

    /// Bid, ask, IB model values and, when sent, the own right's open interest.
    async fn capture_quote(&self, c: &Contract, frozen: bool) -> Result<Leg> {
        let right = c.right.context("Optionsrecht fehlt")?;
        self.pace().await;
        let mut s = self
            .client
            .market_data(c)
            .generic_ticks([GenericTick::OPTION_OPEN_INTEREST])
            .subscribe()
            .await?;
        let mut q = Quote::default();
        let mut oi = None;
        let mut ready: Option<Instant> = None;
        let _ = timeout(Duration::from_secs(12), async {
            loop {
                let next = match ready {
                    // Once the quote is complete, wait briefly for open interest.
                    Some(at) => match tokio::time::timeout_at(at, s.next()).await {
                        Ok(x) => x,
                        Err(_) => break,
                    },
                    None => s.next().await,
                };
                let Some(t) = next else { break };
                match t? {
                    SubscriptionItem::Data(TickTypes::Size(v)) if oi_matches(right, v.tick_type) => {
                        oi = oi_value(right, v.tick_type, v.size).or(oi);
                    }
                    SubscriptionItem::Data(v) => q.update(v)?,
                    SubscriptionItem::Gap(_) => bail!("Kurslücke"),
                    _ => {}
                }
                if q.leg(c, 0, frozen).is_some() {
                    if oi.is_some() {
                        break;
                    }
                    ready.get_or_insert(Instant::now() + Duration::from_millis(1500));
                }
            }
            Ok::<_, anyhow::Error>(())
        })
        .await;
        q.leg(c, oi.unwrap_or(0), frozen)
            .with_context(|| q.missing(frozen))
    }

    /// Quotes both legs of each strike, with one retry. Returns the rows and
    /// why legs stayed empty after the last try.
    async fn quote_strikes(
        &self,
        p: &Prepared,
        strikes: &[f64],
        frozen: bool,
    ) -> (Vec<StrikeRow>, Vec<String>) {
        let mut why = vec![];
        let mut rows: Vec<StrikeRow> = strikes
            .iter()
            .map(|k| StrikeRow {
                strike: *k,
                call: None,
                put: None,
            })
            .collect();
        // One retry for legs that did not complete in time.
        for _ in 0..2 {
            why.clear();
            let mut todo = vec![];
            for (i, r) in rows.iter().enumerate() {
                let Some((c, put)) = p.contracts.get(&key(r.strike)) else {
                    continue;
                };
                if r.call.is_none() {
                    todo.push((i, true, c));
                }
                if r.put.is_none() {
                    todo.push((i, false, put));
                }
            }
            if todo.is_empty() {
                break;
            }
            let jobs = todo.into_iter().map(|(i, call, c)| async move {
                (i, call, self.capture_quote(c, frozen).await)
            });
            for (i, call, leg) in futures::future::join_all(jobs).await {
                match leg {
                    Ok(leg) if call => rows[i].call = Some(leg),
                    Ok(leg) => rows[i].put = Some(leg),
                    Err(e) => why.push(format!("{e:#}")),
                }
            }
        }
        (rows, why)
    }

    /// Quotes around the forward until the 0.5-delta strike is bracketed.
    async fn capture_chain(&self, mut p: Prepared, frozen: bool, years: f64) -> Prepared {
        let index = p.chain.symbol == "SPX";
        let spot = p.chain.spot;
        let mut strikes = nearest(&p.chain.listed, spot, if index { FIRST_INDEX } else { FIRST_STOCK });
        if index {
            let round: Vec<f64> = p
                .chain
                .listed
                .iter()
                .copied()
                .filter(|k| (k % 25.).abs() < 1e-9)
                .collect();
            strikes.extend(nearest(&round, spot, ROUND_INDEX));
            strikes.sort_by(|a, b| a.total_cmp(b));
            strikes.dedup();
        }
        let limit = if index { MAX_INDEX } else { MAX_STOCK };
        let (mut rows, mut why) = self.quote_strikes(&p, &strikes, frozen).await;
        let issue = loop {
            p.chain.rows = rows.clone();
            p.chain.rows.sort_by(|a, b| a.strike.total_cmp(&b.strike));
            if let Some(s) = median(p.chain.legs().map(|l| l.spot).collect()) {
                p.chain.spot = s;
            }
            let err = match Surface::build(&p.chain, RATE, years) {
                Ok(_) => break None,
                Err(e) => e,
            };
            let quoted: Vec<f64> = rows.iter().map(|r| r.strike).collect();
            let forward = vol::parity_forward(&p.chain.quotes(), (-RATE * years).exp())
                .map(|f| f.value)
                .unwrap_or(p.chain.spot);
            // Jump to the estimated 0.5-delta strike when the quoted range
            // misses it; otherwise add one strike per side.
            let sigma = median(p.chain.legs().map(|l| l.iv).collect()).unwrap_or(0.3);
            let center = forward * (0.5 * sigma * sigma * years).exp();
            let lo = quoted.iter().copied().fold(f64::MAX, f64::min);
            let hi = quoted.iter().copied().fold(f64::MIN, f64::max);
            let first = if index { FIRST_INDEX } else { FIRST_STOCK };
            let extra = if center < lo || center > hi {
                recenter(&p.chain.listed, &quoted, center, first, BAND)
            } else {
                widen(&p.chain.listed, &quoted, forward, BAND)
            };
            if extra.is_empty() || quoted.len() + extra.len() > limit {
                let legs = 2 * rows.len();
                break Some(match leg_summary(&why, legs) {
                    Some(s) => format!("Keine 0,5-Delta-IV: {err} · {s}"),
                    None => format!("Keine 0,5-Delta-IV: {err}"),
                });
            }
            let (more, more_why) = self.quote_strikes(&p, &extra, frozen).await;
            rows.extend(more);
            why.extend(more_why);
        };
        if let Some(e) = issue {
            p.chain.issue = Some(match p.chain.issue.take() {
                Some(n) => format!("{e}; {n}"),
                None => e,
            });
        }
        p
    }

    /// Open interest for the strikes nearest to delta zero that lack it.
    /// IB sends tick 101 only on a realtime request.
    async fn fill_interest(&self, p: &mut Prepared) {
        let mut rows: Vec<usize> = (0..p.chain.rows.len())
            .filter(|i| straddle_delta(&p.chain.rows[*i]).is_some())
            .collect();
        rows.sort_by(|a, b| {
            let d = |i: &usize| straddle_delta(&p.chain.rows[*i]).unwrap().abs();
            d(a).total_cmp(&d(b))
        });
        for i in rows.into_iter().take(OI_CANDIDATES) {
            let k = p.chain.rows[i].strike;
            let Some((c, put)) = p.contracts.get(&key(k)) else {
                continue;
            };
            let row = &mut p.chain.rows[i];
            if row.call.as_ref().is_some_and(|l| l.oi == 0)
                && let Ok(n) = self.interest(c).await
                && let Some(l) = row.call.as_mut()
            {
                l.oi = n;
            }
            if row.put.as_ref().is_some_and(|l| l.oi == 0)
                && let Ok(n) = self.interest(put).await
                && let Some(l) = row.put.as_mut()
            {
                l.oi = n;
            }
        }
    }

    async fn top_of_book(&self, c: &Contract) -> Result<(Option<f64>, Option<f64>, Option<f64>, bool, i64)> {
        self.pace().await;
        let received = Utc::now().timestamp();
        let mut s = self.client.market_data(c).subscribe().await?;
        let (mut bid, mut ask, mut last, mut mode) = (None, None, None, None);
        let _ = timeout(Duration::from_secs(8), async {
            while let Some(t) = s.next().await {
                let (kind, price) = match t {
                    Ok(SubscriptionItem::Data(TickTypes::MarketDataType(m))) => {
                        mode = Some(m);
                        continue;
                    }
                    Ok(SubscriptionItem::Data(TickTypes::Price(p))) => (p.tick_type, p.price),
                    Ok(SubscriptionItem::Data(TickTypes::PriceSize(p))) => {
                        (p.price_tick_type, p.price)
                    }
                    Err(_) => break,
                    _ => continue,
                };
                match kind {
                    TickType::Bid if price > 0. => bid = Some(price),
                    TickType::Ask if price > 0. => ask = Some(price),
                    TickType::Last if price > 0. => last = Some(price),
                    TickType::Close if price > 0. && last.is_none() => last = Some(price),
                    _ => {}
                }
                if bid.is_some() && ask.is_some() && last.is_some() {
                    break;
                }
            }
        })
        .await;
        Ok((bid, ask, last, mode == Some(MarketDataType::Realtime), received))
    }

    async fn hedge_quote(&self, c: &Contract, multiplier: f64, last_trade: Option<NaiveDate>) -> Result<HedgeQuote> {
        let (bid, ask, _, realtime, received) = self.top_of_book(c).await?;
        let (bid, ask) = (bid.context("Geldkurs fehlt")?, ask.context("Briefkurs fehlt")?);
        ensure!(ask >= bid, "Briefkurs unter Geldkurs");
        Ok(HedgeQuote {
            symbol: c.symbol.to_string(),
            local: c.local_symbol.clone(),
            id: c.contract_id,
            multiplier,
            last_trade,
            bid,
            ask,
            received,
            realtime,
        })
    }

    /// The MES contract whose last trading day follows the option expiry.
    async fn mes(&self, d: NaiveDate) -> Result<HedgeQuote> {
        let query = Contract::futures("MES").any_month().build();
        self.pace().await;
        let details = timeout(
            Duration::from_secs(15),
            self.client.contract_details(&query).fetch(),
        )
        .await
        .context("MES: Zeitüberschreitung")??;
        let (c, last) = details
            .into_iter()
            .filter_map(|x| {
                let text = x
                    .contract
                    .last_trade_date_or_contract_month
                    .as_ref()?
                    .to_string();
                let date = NaiveDate::parse_from_str(text.get(..8)?, "%Y%m%d").ok()?;
                (date > d && x.contract.multiplier == Some(5.)).then_some((x.contract, date))
            })
            .min_by_key(|(_, date)| *date)
            .context("Kein MES-Kontrakt nach dem Verfall")?;
        self.hedge_quote(&c, 5., Some(last)).await
    }

    async fn reference(&self, sym: &str) -> Result<Reference> {
        let c = Contract::index(sym)
            .on_exchange("CBOE")
            .in_currency("USD")
            .build();
        let history = completed(self.history(&c, WhatToShow::Trades).await?);
        let (_, _, last, realtime, received) = self.top_of_book(&c).await?;
        Ok(Reference {
            symbol: sym.into(),
            last,
            received,
            realtime,
            history,
        })
    }

    pub async fn capture(
        &self,
        input: &ScanInput,
        limits: &Settings,
        progress: Progress<'_>,
    ) -> Result<Snapshot> {
        limits.validate()?;
        let d = input.expiry;
        let started = Utc::now().timestamp();
        let names: Vec<(String, f64)> = std::iter::once(("SPX".to_string(), 0.))
            .chain(input.names.iter().cloned())
            .collect();
        let total = names.len();
        let mut issues = vec![];
        let mut failed: Vec<Chain> = vec![];
        let mut prepared = vec![];
        progress("Historie & Strikes", 0, total);
        let mut jobs = stream::iter(names.clone())
            .map(|(s, w)| async move { (s.clone(), w, self.prepare(&s, w, d).await) })
            .buffered(10);
        while let Some((sym, weight, v)) = jobs.next().await {
            match v {
                Ok(p) => prepared.push(p),
                Err(e) if sym == "SPX" => return Err(e.context("SPX")),
                Err(e) => {
                    let reason = format!("{e:#}");
                    issues.push(Issue {
                        symbol: sym.clone(),
                        reason: reason.clone(),
                    });
                    failed.push(Chain {
                        symbol: sym.clone(),
                        class: option_class(&sym).into(),
                        weight,
                        issue: Some(reason),
                        ..Chain::default()
                    });
                }
            }
            progress("Historie & Strikes", prepared.len() + failed.len(), total);
        }
        drop(jobs);
        self.healthy()?;
        let sessions = prepared
            .iter()
            .skip(1)
            .fold(prepared[0].sessions.clone(), |acc, p| intersect(&acc, &p.sessions));
        ensure!(!sessions.is_empty(), "Kein gemeinsames IB-Handelsfenster");
        let now = Utc::now().timestamp();
        let frozen = !in_window() || !sessions.iter().any(|s| s.contains(now));
        self.client
            .switch_market_data_type(if frozen {
                MarketDataType::Frozen
            } else {
                MarketDataType::Realtime
            })
            .await?;
        let years = vol::years_to_expiry(Utc::now(), d);
        let n = prepared.len();
        progress("Optionskurse um den Forward", 0, n);
        let mut chains = vec![];
        let mut jobs = stream::iter(prepared)
            .map(|p| self.capture_chain(p, frozen, years))
            .buffered(4);
        while let Some(p) = jobs.next().await {
            chains.push(p);
            progress("Optionskurse um den Forward", chains.len(), n);
        }
        drop(jobs);
        self.healthy()?;
        // Open interest that did not arrive with the quotes.
        let missing: Vec<usize> = (0..chains.len())
            .filter(|i| {
                let c = &chains[*i].chain;
                trading_strike(c, limits.required_oi(&c.symbol), limits.max_spread).is_none()
                    || c.rows.iter().any(|r| {
                        r.call.as_ref().is_some_and(|l| l.oi == 0)
                            || r.put.as_ref().is_some_and(|l| l.oi == 0)
                    })
            })
            .collect();
        if !missing.is_empty() {
            self.client
                .switch_market_data_type(MarketDataType::Realtime)
                .await?;
            progress("Open Interest", 0, missing.len());
            for (done, i) in missing.iter().enumerate() {
                self.fill_interest(&mut chains[*i]).await;
                progress("Open Interest", done + 1, missing.len());
            }
            if frozen {
                self.client
                    .switch_market_data_type(MarketDataType::Frozen)
                    .await?;
            }
        }
        // Trading pairs, SPX first, then weight order.
        let mut pairs = vec![];
        for p in &chains {
            let c = &p.chain;
            let Some(k) = trading_strike(c, limits.required_oi(&c.symbol), limits.max_spread)
            else {
                issues.push(Issue {
                    symbol: c.symbol.clone(),
                    reason: c
                        .issue
                        .clone()
                        .unwrap_or_else(|| "Kein Strike mit Kursen und Open Interest".into()),
                });
                continue;
            };
            let row = c.row(k).unwrap();
            let (call, put) = (row.call.clone().unwrap(), row.put.clone().unwrap());
            let pair = Pair {
                symbol: c.symbol.clone(),
                sector: if c.symbol == "SPX" {
                    "Index".into()
                } else if p.industry.is_empty() {
                    "Ohne Branche".into()
                } else {
                    p.industry.clone()
                },
                class: c.class.clone(),
                expiry: d,
                strike: k,
                oi_time: call.received.min(put.received),
                call,
                put,
                frozen,
                history: joined(&c.closes, &c.ivs),
                strikes_checked: c.rows.len(),
            };
            match pair.validate() {
                Ok(()) => pairs.push(pair),
                Err(e) if c.symbol == "SPX" => return Err(e.context("SPXW")),
                Err(e) => issues.push(Issue {
                    symbol: c.symbol.clone(),
                    reason: format!("{e:#}"),
                }),
            }
        }
        ensure!(
            pairs.first().is_some_and(|p| p.symbol == "SPX"),
            "SPXW ohne handelbaren Strike"
        );
        // Wings for SPXW and the names that can enter the basket.
        let mut wing: Vec<usize> = vec![0];
        wing.extend(
            (1..chains.len())
                .filter(|i| {
                    let s = &chains[*i].chain.symbol;
                    !input.blocked.contains_key(s) && pairs.iter().any(|p| &p.symbol == s)
                })
                .take(input.wings),
        );
        progress("Flügel-Strikes", 0, wing.len());
        for (done, i) in wing.iter().enumerate() {
            let p = &chains[*i];
            if let Ok(s) = Surface::build(&p.chain, RATE, years) {
                let quoted: Vec<f64> = p.chain.rows.iter().map(|r| r.strike).collect();
                let extra = wing_strikes(&p.chain.listed, s.forward.value, &quoted);
                let (rows, _) = self.quote_strikes(p, &extra, frozen).await;
                let c = &mut chains[*i].chain;
                c.rows.extend(rows);
                c.rows.sort_by(|a, b| a.strike.total_cmp(&b.strike));
            }
            progress("Flügel-Strikes", done + 1, wing.len());
        }
        self.healthy()?;
        progress("Hedge und Referenzen", 0, REFERENCES.len() + 2);
        let spy = match self
            .hedge_quote(&Contract::stock("SPY").build(), 1., None)
            .await
        {
            Ok(q) => Some(q),
            Err(e) => {
                issues.push(Issue {
                    symbol: "SPY".into(),
                    reason: format!("{e:#}"),
                });
                None
            }
        };
        let mes = match self.mes(d).await {
            Ok(q) => Some(q),
            Err(e) => {
                issues.push(Issue {
                    symbol: "MES".into(),
                    reason: format!("{e:#}"),
                });
                None
            }
        };
        let mut references = vec![];
        for (i, sym) in REFERENCES.iter().enumerate() {
            match self.reference(sym).await {
                Ok(r) => references.push(r),
                Err(e) => issues.push(Issue {
                    symbol: sym.to_string(),
                    reason: format!("{e:#}"),
                }),
            }
            progress("Hedge und Referenzen", i + 3, REFERENCES.len() + 2);
        }
        self.healthy()?;
        // Chains in input order: SPX, then by weight; failed names included.
        let mut all: Vec<Chain> = chains.into_iter().map(|p| p.chain).collect();
        all.extend(failed);
        all.sort_by_key(|c| names.iter().position(|(s, _)| *s == c.symbol));
        let finished = Utc::now().timestamp();
        let snap = Snapshot {
            version: self.client.server_version(),
            port: self.port,
            expiry: d,
            captured: finished,
            total,
            frozen,
            pairs,
            issues,
            sessions,
            schema: capture::SCHEMA,
            capture: Some(Box::new(Capture {
                started,
                finished,
                frozen,
                weights_as_of: input.weights_as_of,
                chains: all,
                spy,
                mes,
                references,
                issues: vec![],
                blocked: input.blocked.clone(),
                earnings_checksum: input.earnings_checksum.clone(),
            })),
            demo: false,
        };
        snap.validate()?;
        Ok(snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::{mpsc, oneshot};

    /// Answers one request after another, `each` apiece, and keeps working on
    /// requests whose caller gave up, as TWS did on 16.12.2026.
    fn serial_server(each: Duration) -> mpsc::UnboundedSender<oneshot::Sender<()>> {
        let (tx, mut rx) = mpsc::unbounded_channel::<oneshot::Sender<()>>();
        tokio::spawn(async move {
            while let Some(reply) = rx.recv().await {
                tokio::time::sleep(each).await;
                let _ = reply.send(());
            }
        });
        tx
    }

    async fn ask(server: &mpsc::UnboundedSender<oneshot::Sender<()>>) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        server.send(reply)?;
        Ok(answer.await?)
    }

    #[test]
    fn leg_summary_names_the_most_frequent_reason() {
        let mut why = vec!["Kurs des Basiswerts in Tick 13 fehlt".to_string(); 3];
        why.push("Geldkurs fehlt".into());
        assert_eq!(
            leg_summary(&why, 16).as_deref(),
            Some("3 von 16 Legs: Kurs des Basiswerts in Tick 13 fehlt")
        );
        assert_eq!(leg_summary(&[], 16), None);
    }

    #[tokio::test(start_paused = true)]
    async fn strike_lists_queue_behind_the_gate_instead_of_timing_out() {
        let each = Duration::from_secs(5);
        // Before: ten scan jobs ask at once, 45 s each.
        let server = serial_server(each);
        let before: Vec<bool> = stream::iter(0..51)
            .map(|_| async { timeout(STRIKE_LIST_WAIT, ask(&server)).await.is_ok() })
            .buffered(10)
            .collect()
            .await;
        let lost = before.iter().filter(|ok| !**ok).count();
        assert!(lost >= 25, "{lost} of 51 lost before");

        // Now: the same ten jobs, at most two lists in flight.
        let server = serial_server(each);
        let gate = Semaphore::new(STRIKE_LISTS);
        let start = Instant::now();
        let after: Vec<Result<()>> = stream::iter(0..51)
            .map(|_| gated(&gate, STRIKE_LIST_WAIT, STRIKE_LIST_TRIES, || ask(&server)))
            .buffered(10)
            .collect()
            .await;
        assert!(after.iter().all(Result::is_ok));
        // Serial answers bound the time from below, the gate adds nothing.
        assert_eq!(start.elapsed(), 51 * each);
    }

    #[tokio::test(start_paused = true)]
    async fn a_strike_list_that_times_out_is_asked_once_more_then_fails() {
        let gate = Semaphore::new(1);
        let mut calls = 0;
        let start = Instant::now();
        let v = gated(&gate, STRIKE_LIST_WAIT, STRIKE_LIST_TRIES, || {
            calls += 1;
            let first = calls == 1;
            async move {
                if first {
                    std::future::pending::<()>().await;
                }
                Ok(7)
            }
        })
        .await
        .unwrap();
        assert_eq!((v, calls), (7, 2));
        assert_eq!(start.elapsed(), STRIKE_LIST_WAIT);

        let start = Instant::now();
        let e = gated(&gate, STRIKE_LIST_WAIT, STRIKE_LIST_TRIES, || {
            std::future::pending::<Result<()>>()
        })
        .await
        .unwrap_err();
        assert!(e.to_string().starts_with("Strike-Liste: Zeitüberschreitung"));
        assert_eq!(start.elapsed(), 2 * STRIKE_LIST_WAIT);
        // An IB error is not retried.
        let mut calls = 0;
        let e = gated(&gate, STRIKE_LIST_WAIT, STRIKE_LIST_TRIES, || {
            calls += 1;
            async { Err::<(), _>(anyhow::anyhow!("Kein Kontrakt")) }
        })
        .await
        .unwrap_err();
        assert_eq!((e.to_string().as_str(), calls), ("Kein Kontrakt", 1));
    }

    fn leg(delta: f64, oi: u32, bid: f64, ask: f64) -> Leg {
        Leg {
            id: 1,
            local: String::new(),
            oi,
            bid,
            ask,
            iv: 0.3,
            delta,
            gamma: 0.01,
            theta: -0.1,
            vega: 0.2,
            spot: 100.,
            model: (bid + ask) / 2.,
            received: 1,
        }
    }

    #[test]
    fn trading_strike_prefers_delta_zero_within_the_limits() {
        let row = |k: f64, dc: f64, oi: u32, spread: f64| StrikeRow {
            strike: k,
            call: Some(leg(dc, oi, 5., 5. + spread)),
            put: Some(leg(dc - 1., oi, 5., 5. + spread)),
        };
        let mut chain = Chain {
            rows: vec![
                row(95., 0.58, 900, 0.1),
                row(100., 0.51, 300, 0.1),
                row(105., 0.40, 2000, 0.1),
            ],
            ..Chain::default()
        };
        // 100 has the smallest |Δ| but too little open interest.
        assert_eq!(trading_strike(&chain, 500, 12.), Some(95.));
        // Without any strike at the floor, the smallest |Δ| is shown.
        assert_eq!(trading_strike(&chain, 5000, 12.), Some(100.));
        chain.rows[0] = row(95., 0.58, 900, 1.5);
        assert_eq!(trading_strike(&chain, 500, 12.), Some(105.));
        chain.rows.iter_mut().for_each(|r| r.put.as_mut().unwrap().oi = 0);
        assert_eq!(trading_strike(&chain, 500, 12.), None);
    }

    #[test]
    fn a_missing_iv_day_keeps_the_close() {
        let d = |n| NaiveDate::from_ymd_opt(2026, 12, n).unwrap();
        let closes = vec![(d(1), 100.), (d(2), 101.), (d(3), 102.)];
        let ivs = vec![(d(1), 0.2), (d(3), 0.21)];
        assert_eq!(joined(&closes, &ivs).len(), 2);
        assert_eq!(closes.len(), 3);
    }
}
