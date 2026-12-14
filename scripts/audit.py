#!/usr/bin/env python3
"""Independent recomputation of a dispersion scan from its audit export.

Reads the JSON written by `cargo run --release --example export` and
recomputes, with its own implementation (numpy/scipy, no code shared with
the Rust crate):

- parity forward, Black-76 implied volatilities, smile and 0.5-delta IV,
- implied correlation (Cboe convention) and its realized counterpart,
- trading strike per name, basket, quantities (constraints), hedge,
- spreads and hedging costs, break-even correlation and signal state.

Every recomputed value is compared with the exported result. Exit code 0
means all checks passed. `--selftest` additionally mutates the exported
results (quantity, unit, missing member, swapped contracts, sign) and
requires each mutation to be caught.

Usage: python3 -I scripts/audit.py local/audit.json [--selftest]
"""
import copy
import json
import math
import sys
from datetime import date, datetime, timedelta, timezone

import numpy as np
from scipy.optimize import brentq
from scipy.stats import norm
from zoneinfo import ZoneInfo

NY = ZoneInfo("America/New_York")
WINDOWS = (21, 63)
MIN_COVERAGE = 0.95
MARGIN = 0.05
STRESS = 0.9
MAX_STRADDLE_DELTA = 0.10
SHARE = 0.02
HOLIDAYS = {
    date(2026, 11, 26), date(2026, 12, 25), date(2027, 1, 1), date(2027, 1, 18),
    date(2027, 2, 15), date(2027, 3, 26), date(2027, 5, 31), date(2027, 6, 18),
    date(2027, 7, 5), date(2027, 9, 6), date(2027, 11, 25), date(2027, 12, 24),
}


class Audit:
    def __init__(self):
        self.failures = []
        self.checks = 0

    def close(self, name, ours, theirs, rel=1e-7, abs_=1e-9):
        self.checks += 1
        if ours is None or theirs is None:
            if ours is not theirs:
                self.failures.append(f"{name}: audit {ours!r} gegen Export {theirs!r}")
            return
        if not math.isclose(ours, theirs, rel_tol=rel, abs_tol=abs_):
            self.failures.append(f"{name}: audit {ours:.10g} gegen Export {theirs:.10g}")

    def equal(self, name, ours, theirs):
        self.checks += 1
        if ours != theirs:
            self.failures.append(f"{name}: audit {ours!r} gegen Export {theirs!r}")


def round_half_away(x):
    return math.floor(x + 0.5) if x >= 0 else -math.floor(-x + 0.5)


# ---------- option mathematics (Black-76 on the forward) ----------

def years_to_expiry(ts, expiry):
    close = datetime(expiry.year, expiry.month, expiry.day, 16, tzinfo=NY)
    now = datetime.fromtimestamp(ts, tz=timezone.utc)
    return (close - now).total_seconds() / (365 * 86400)


def black(f, k, t, df, sigma, call):
    sd = sigma * math.sqrt(t)
    d1 = math.log(f / k) / sd + sd / 2
    d2 = d1 - sd
    if call:
        return df * (f * norm.cdf(d1) - k * norm.cdf(d2))
    return df * (k * norm.cdf(-d2) - f * norm.cdf(-d1))


def implied(f, k, t, df, value, call):
    lower = df * max(f - k if call else k - f, 0.0)
    upper = df * (f if call else k)
    if not (lower < value < upper):
        return None
    g = lambda s: black(f, k, t, df, s, call) - value
    if g(0.01) > 0 or g(5.0) < 0:
        return None
    s = brentq(g, 0.01, 5.0, xtol=1e-15, rtol=1e-15, maxiter=500)
    vega = df * f * norm.pdf(math.log(f / k) / (s * math.sqrt(t)) + s * math.sqrt(t) / 2) * math.sqrt(t) / 100
    return s if vega >= 1e-4 else None


def quotes(chain):
    out = []
    for r in chain["rows"]:
        c, p = r.get("call"), r.get("put")
        if c and p:
            out.append((r["strike"], c["bid"], c["ask"], p["bid"], p["ask"]))
    return out


def valid(q):
    _, cb, ca, pb, pa = q
    return cb > 0 and pb > 0 and ca >= cb and pa >= pb


def parity_forward(qs, df):
    iv = [(k + (cb - pa) / df, k + (ca - pb) / df) for (k, cb, ca, pb, pa) in qs if valid((k, cb, ca, pb, pa))]
    if not iv:
        return None
    lo = max(a for a, _ in iv)
    hi = min(b for _, b in iv)
    if lo <= hi:
        return (lo + hi) / 2
    mids = sorted(((a + b) / 2, 1 / max(b - a, 1e-9)) for a, b in iv)
    total = sum(w for _, w in mids)
    seen = 0.0
    for m, w in mids:
        seen += w
        if seen >= total / 2:
            return m
    return mids[-1][0]


def smile(qs, f, t, df):
    pts = {}
    for q in qs:
        if not valid(q):
            continue
        k, cb, ca, pb, pa = q
        call = k >= f
        mid = (cb + ca) / 2 if call else (pb + pa) / 2
        s = implied(f, k, t, df, mid, call)
        if s is not None and k not in pts:
            pts[k] = s
    return sorted(pts.items())


def vol_at(points, f, t, x):
    xs = [(math.log(k / f), s * s * t) for k, s in points]
    if x <= xs[0][0]:
        return math.sqrt(xs[0][1] / t), x < xs[0][0]
    if x >= xs[-1][0]:
        return math.sqrt(xs[-1][1] / t), x > xs[-1][0]
    for (a, va), (b, vb) in zip(xs, xs[1:]):
        if a <= x < b or (a < x <= b):
            return math.sqrt((va + (vb - va) * (x - a) / (b - a)) / t), False
    raise AssertionError


def surface(chain, rate, t):
    df = math.exp(-rate * t)
    qs = quotes(chain)
    f = parity_forward(qs, df)
    if f is None:
        return None
    pts = smile(qs, f, t, df)
    if len(pts) < 2:
        return None
    g = lambda x: x - vol_at(pts, f, t, x)[0] ** 2 * t / 2
    b = 0.5
    while g(b) < 0:
        b *= 2
        if b > 8:
            return None
    x = brentq(g, 0.0, b, xtol=1e-15, maxiter=500)
    sigma, extrapolated = vol_at(pts, f, t, x)
    if extrapolated:
        return None
    return {"forward": f, "sigma": sigma}


# ---------- correlation ----------

def ann_var(r):
    return float(np.var(np.asarray(r), ddof=1) * 252)


def corr_formula(si, members):
    a = sum((w * s) ** 2 for w, s in members)
    s = sum(w * s for w, s in members)
    b = s * s - a
    return (si * si - a) / b if b > 0 else None


def correlation(capture, expiry, rate):
    t = years_to_expiry(capture["finished"], expiry)
    index = capture["chains"][0]
    assert index["symbol"] == "SPX"
    si = surface(index, rate, t)
    need = max(WINDOWS) + 1
    closes = index["closes"][-need:]
    dates = [d for d, _ in closes]
    idx = np.diff(np.log(np.array([c for _, c in closes])))
    members, series = [], []
    top_total = sum(c["weight"] for c in capture["chains"][1:])
    for c in capture["chains"][1:]:
        s = surface(c, rate, t)
        if s is None:
            continue
        m = dict(c["closes"])
        if any(d not in m for d in dates):
            continue
        r = np.diff(np.log(np.array([m[d] for d in dates])))
        members.append({"symbol": c["symbol"], "raw": c["weight"], "sigma": s["sigma"],
                        "realized": [math.sqrt(ann_var(r[-n:])) for n in WINDOWS]})
        series.append(r)
    used = sum(m["raw"] for m in members)
    for m in members:
        m["weight"] = m["raw"] / used
    out = {
        "t": t, "members": members, "coverage": used / top_total,
        "index_sigma": si["sigma"], "index_forward": si["forward"],
        "implied": corr_formula(si["sigma"], [(m["weight"], m["sigma"]) for m in members]),
        "index_realized": [math.sqrt(ann_var(idx[-n:])) for n in WINDOWS],
        "last_close": dates[-1],
    }
    out["realized"] = [corr_formula(out["index_realized"][i], [(m["weight"], m["realized"][i]) for m in members])
                       for i in range(len(WINDOWS))]
    pw = []
    for i, n in enumerate(WINDOWS):
        num = den = 0.0
        for a in range(len(members)):
            for b in range(a + 1, len(members)):
                w = members[a]["weight"] * members[b]["weight"] * members[a]["realized"][i] * members[b]["realized"][i]
                num += w * np.corrcoef(series[a][-n:], series[b][-n:])[0, 1]
                den += w
        pw.append(num / den)
    out["pairwise"] = pw
    n = len(members)
    out["lower"] = -1 / (n - 1) if n > 1 else -1
    return out


# ---------- strike, basket, quantities, hedge, costs, signal ----------

def straddle(r):
    return r["call"]["delta"] + r["put"]["delta"]


def spread(leg):
    mid = (leg["bid"] + leg["ask"]) / 2
    return (leg["ask"] - leg["bid"]) / mid


def trading_strike(chain, floor, max_spread):
    known = [r for r in chain["rows"] if r.get("call") and r.get("put") and r["call"]["oi"] > 0 and r["put"]["oi"] > 0]
    ok = [r for r in known if min(r["call"]["oi"], r["put"]["oi"]) >= floor
          and max(spread(r["call"]), spread(r["put"])) * 100 <= max_spread]
    pick = min(ok or known, key=lambda r: abs(straddle(r)), default=None)
    return pick["strike"] if pick else None


def required_oi(settings, symbol):
    if symbol == "SPX":
        return settings["index_oi"] if settings.get("index_oi") is not None else settings["min_oi"]
    return settings["min_oi"]


def pair_reason(p, settings, blocked, members):
    s = p["symbol"]
    if s in blocked:
        return blocked[s]
    if s not in members:
        return "set"
    if s in settings["excluded"]:
        return "excluded"
    oi = min(p["call"]["oi"], p["put"]["oi"])
    if oi < required_oi(settings, s):
        return "oi"
    if max(spread(p["call"]), spread(p["put"])) * 100 > settings["max_spread"]:
        return "spread"
    if abs(p["call"]["delta"] + p["put"]["delta"]) > MAX_STRADDLE_DELTA:
        return "delta"
    return None


def trading_days(a, b):
    n, d = 0, a + timedelta(days=1)
    while d <= b:
        if d.weekday() < 5 and d not in HOLIDAYS:
            n += 1
        d += timedelta(days=1)
    return n


def costs(rows, days):
    move = math.sqrt(1 / 252) * math.sqrt(2 / math.pi)
    spreads = hedge = 0.0
    for r in rows:
        q = r["qty"]
        c, p = r["call"], r["put"]
        spreads += abs(q) * 100 * ((c["ask"] - c["bid"]) + (p["ask"] - p["bid"]))
        spot = (c["spot"] + p["spot"]) / 2
        sigma = (c["iv"] + p["iv"]) / 2
        shares = abs((c["gamma"] + p["gamma"]) * 100 * q) * spot * sigma * move
        hedge += days * (shares / 5 * 1.875 if r["symbol"] == "SPX" else shares * spot * 0.0002)
    return spreads, hedge


def break_even(corr, index_vega, basket, c, ratio):
    rs = [(m["weight"], ratio * m["sigma"]) for m in corr["members"]]
    a = sum((w * s) ** 2 for w, s in rs)
    s = sum(w * s for w, s in rs)
    b = s * s - a
    alpha = 100 * index_vega / (2 * corr["index_sigma"])
    l = sum(100 * v * ((ratio * sg) ** 2 - sg ** 2) / (2 * sg) for v, sg in basket)
    si2 = corr["index_sigma"] ** 2
    rho = (si2 - a + (c - l) / alpha) / b if b > 0 and alpha < 0 else None
    f = max(corr["realized"]) if all(x is not None for x in corr["realized"]) else None
    pnl = None if f is None else l + alpha * (a + f * b - si2) - c
    return rho, pnl


def run(doc):
    au = Audit()
    snap = doc["snapshot"]
    cap = snap["capture"]
    rep = doc["report"]
    settings = doc["settings"]
    rate = doc["rate"]
    expiry = date.fromisoformat(snap["expiry"])
    blocked = cap.get("blocked", {})

    # Correlation.
    corr = correlation(cap, expiry, rate)
    ex = rep["correlation"]
    au.close("Laufzeit", corr["t"], ex["years"], rel=1e-12)
    au.close("Abdeckung", corr["coverage"], ex["coverage"])
    au.close("SPX Forward", corr["index_forward"], ex["index_forward"])
    au.close("SPX 0,5-Delta-IV", corr["index_sigma"], ex["index_sigma"], rel=1e-8)
    au.equal("Rechenmenge", [m["symbol"] for m in corr["members"]], [m["symbol"] for m in ex["members"]])
    for m, e in zip(corr["members"], ex["members"]):
        au.close(f"{m['symbol']} Gewicht", m["weight"], e["weight"], rel=1e-12)
        au.close(f"{m['symbol']} 0,5-Delta-IV", m["sigma"], e["sigma"], rel=1e-8)
        for i, n in enumerate(WINDOWS):
            au.close(f"{m['symbol']} Vola {n}T", m["realized"][i], e["realized"][i], rel=1e-10)
    au.close("ρ implizit", corr["implied"], ex["implied"], rel=1e-7)
    for i, n in enumerate(WINDOWS):
        au.close(f"ρ realisiert {n}T", corr["realized"][i], ex["realized"][i], rel=1e-9)
        au.close(f"paarweise {n}T", corr["pairwise"][i], ex["pairwise"][i], rel=1e-9)
    au.close("Untergrenze", corr["lower"], ex["lower"], rel=1e-12)

    # Trading strikes as chosen at the scan.
    chains = {c["symbol"]: c for c in cap["chains"]}
    for p in snap["pairs"]:
        k = trading_strike(chains[p["symbol"]], required_oi(settings, p["symbol"]), settings["max_spread"])
        au.close(f"{p['symbol']} Handelsstrike", k, p["strike"], rel=0, abs_=1e-9)

    # Basket and candidate reasons.
    members = {m["symbol"] for m in corr["members"]}
    chosen = []
    for p, c in zip(snap["pairs"][1:], rep["candidates"]):
        au.equal(f"{p['symbol']} Kandidat", p["symbol"], c["symbol"])
        why = pair_reason(p, settings, blocked, members)
        au.equal(f"{p['symbol']} zulässig", why is None, c["reason"] is None)
        if why is None and len(chosen) < settings["count"]:
            chosen.append(p)
    book = rep["book"]
    rows = book["rows"]
    au.equal("Korb", ["SPX"] + sorted(p["symbol"] for p in chosen), ["SPX"] + sorted(r["symbol"] for r in rows[1:]))
    pairs = {p["symbol"]: p for p in snap["pairs"]}
    for r in rows:
        p = pairs[r["symbol"]]
        au.equal(f"{r['symbol']} Kontrakte", (p["call"]["id"], p["put"]["id"]), (r["call"]["id"], r["put"]["id"]))
        au.close(f"{r['symbol']} Strike", p["strike"], r["strike"], rel=0, abs_=0)

    # Quantities: constraints and reported vegas.
    idx_pair = pairs["SPX"]
    unit = lambda p: 100 * (p["call"]["vega"] + p["put"]["vega"])
    au.equal("SPX Menge", -settings["lots"], rows[0]["qty"])
    index_raw = rows[0]["qty"] * unit(idx_pair)
    single = 0.0
    for r in rows[1:]:
        p = pairs[r["symbol"]]
        cap_ = math.floor(min(p["call"]["oi"], p["put"]["oi"]) * SHARE)
        au.equal(f"{r['symbol']} Menge im Rahmen", 1 <= r["qty"] <= cap_, True)
        au.close(f"{r['symbol']} Vega", r["qty"] * unit(p), r["raw"])
        single += r["qty"] * unit(p)
    au.close("Index-Vega", index_raw, book["index"])
    au.close("Vega-Rest", single + index_raw, book["residual"], abs_=1e-6)
    au.equal("Vega-Band", abs(single + index_raw) <= settings["tolerance"] / 100 * abs(index_raw) + 1e-9, True)

    # Hedge per underlying.
    mes = cap.get("mes")
    for r, h in zip(rows, rep["hedge"]["lines"]):
        delta = r["qty"] * 100 * (r["call"]["delta"] + r["put"]["delta"])
        au.close(f"{r['symbol']} Options-Delta", delta, h["delta"])
        if r["symbol"] != "SPX":
            au.equal(f"{r['symbol']} Hedge", -round_half_away(delta), h["units"])
        elif settings.get("index_hedge", "mes") == "mes" and mes:
            au.equal("SPX Hedge MES", -round_half_away(delta / mes["multiplier"]), h["units"])

    # Costs.
    captured = datetime.fromtimestamp(snap["captured"], tz=timezone.utc).astimezone(NY).date()
    days = trading_days(captured, expiry)
    au.equal("Handelstage bis Verfall", days, rep["costs"]["days"])
    sp, hg = costs(rows, days)
    au.close("Spreadkosten", sp, rep["costs"]["spreads"])
    au.close("Hedgekosten", hg, rep["costs"]["hedge"])

    # Break-even and signal.
    sig = rep.get("signal")
    msig = {m["symbol"]: m["sigma"] for m in corr["members"]}
    basket = [(r["raw"], msig.get(r["symbol"], (r["call"]["iv"] + r["put"]["iv"]) / 2)) for r in rows[1:]]
    total = sp + hg
    rho, pnl = break_even(corr, rows[0]["raw"], basket, total, 1.0)
    rho_low, pnl_low = break_even(corr, rows[0]["raw"], basket, total, STRESS)
    if sig:
        au.close("Kosten im Signal", total, sig["costs"])
        au.close("ρ_BE", rho, sig["base"]["rho"], rel=1e-7)
        au.close("ρ_BE 0,9σ", rho_low, sig["low"]["rho"], rel=1e-7)
        au.close("E[P&L] Basis", pnl, sig["base"]["pnl_at_forecast"], rel=1e-6, abs_=1e-3)
        au.close("E[P&L] 0,9σ", pnl_low, sig["low"]["pnl_at_forecast"], rel=1e-6, abs_=1e-3)
        blockers = []
        wa = cap.get("weights_as_of")
        if wa is None or (captured - date.fromisoformat(wa)).days > 10:
            blockers.append("weights")
        if cap.get("earnings_checksum") is None:
            blockers.append("earnings")
        if snap["frozen"]:
            blockers.append("frozen")
        if trading_days(date.fromisoformat(corr["last_close"]), captured) > 1:
            blockers.append("closes")
        if corr["coverage"] < MIN_COVERAGE:
            blockers.append("coverage")
        if any(r["symbol"] not in members for r in rows[1:]):
            blockers.append("member")
        if corr["implied"] is None or not (corr["lower"] <= corr["implied"] <= 1):
            blockers.append("conflict")
        if rho is None or rho > 1:
            blockers.append("rho")
        f = max(corr["realized"]) if None not in corr["realized"] else None
        if f is None:
            blockers.append("forecast")
        if blockers:
            state = "NoSignal"
        elif rho < corr["lower"]:
            state = "NoEntry"
        elif rho - f >= MARGIN - 1e-9 and pnl_low >= 0:
            state = "Entry"
        elif rho - f >= -1e-9:
            state = "Borderline"
        else:
            state = "NoEntry"
        au.equal("Signal", state, sig["state"])
    return au


def mutations(doc):
    def qty(d):
        d["report"]["book"]["rows"][1]["qty"] += 1
    def unit(d):
        d["report"]["book"]["rows"][2]["raw"] *= 100
    def member(d):
        d["report"]["correlation"]["members"].pop(3)
    def swap(d):
        r = d["report"]["book"]["rows"][1]
        r["call"]["id"], r["put"]["id"] = r["put"]["id"], r["call"]["id"]
    def sign(d):
        d["report"]["book"]["rows"][0]["qty"] *= -1
    def iv(d):
        d["report"]["correlation"]["members"][0]["sigma"] *= 1.001
    def hedge(d):
        d["report"]["hedge"]["lines"][1]["units"] += 1
    return {"Menge": qty, "Einheit": unit, "fehlender Titel": member,
            "vertauschte Kontrakte": swap, "Vorzeichen": sign, "IV": iv, "Hedge": hedge}


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not args:
        print(__doc__)
        return 2
    doc = json.load(open(args[0]))
    au = run(doc)
    print(f"{au.checks} Prüfungen, {len(au.failures)} Abweichungen")
    for f in au.failures[:50]:
        print("  ", f)
    ok = not au.failures
    if "--selftest" in sys.argv:
        for name, mutate in mutations(doc).items():
            d = copy.deepcopy(doc)
            mutate(d)
            try:
                caught = bool(run(d).failures)
            except Exception as e:  # a crash on corrupt results also counts as caught
                caught = True
                name += f" ({type(e).__name__})"
            print(f"Mutation {name}: {'erkannt' if caught else 'NICHT erkannt'}")
            ok &= caught
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
