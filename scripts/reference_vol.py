"""Independent reference values for src/vol.rs.

Writes tests/data/vol_reference.json. Two methods per point:
- closed form with scipy.stats.norm (own code, not a port of the Rust file),
- discounted payoff integrated over the lognormal density with scipy.integrate.quad.
Greeks follow the conventions documented in src/vol.rs: carry c = ln(F/S)/T fixed,
vega per vol point, theta per calendar day, vanna per 1 % spot, volga per vol point.

Run: python3 -I scripts/reference_vol.py
"""
import json
import math
import pathlib

import numpy as np
from scipy import integrate
from scipy.stats import norm


def closed_form(S, K, sigma, T, r, c, call):
    F = S * math.exp(c * T)
    D = math.exp(-r * T)
    sd = sigma * math.sqrt(T)
    d1 = math.log(F / K) / sd + sd / 2
    d2 = d1 - sd
    if call:
        p = D * (F * norm.cdf(d1) - K * norm.cdf(d2))
        fd = norm.cdf(d1)
    else:
        p = D * (K * norm.cdf(-d2) - F * norm.cdf(-d1))
        fd = norm.cdf(d1) - 1
    n = norm.pdf(d1)
    vega_unit = D * F * n * math.sqrt(T)
    dvdt = -r * p + D * (c * F * fd + F * n * sigma / (2 * math.sqrt(T)))
    return {
        "price": p,
        "delta": D * fd * F / S,
        "gamma": D * n * (F / S) ** 2 / (F * sd),
        "vega": vega_unit / 100,
        "theta": -dvdt / 365,
        "vanna": -D * n * d2 / sigma * (F / S) * S * 1e-4,
        "volga": vega_unit * d1 * d2 / sigma * 1e-4,
    }


def integrated(S, K, sigma, T, r, c, call):
    F = S * math.exp(c * T)
    D = math.exp(-r * T)
    mu = math.log(F) - sigma * sigma * T / 2
    sd = sigma * math.sqrt(T)

    def integrand(z):
        x = math.exp(mu + sd * z)
        payoff = max(x - K, 0.0) if call else max(K - x, 0.0)
        return payoff * norm.pdf(z)

    zk = (math.log(K) - mu) / sd
    lo, hi = (zk, 12.0) if call else (-12.0, zk)
    value, _ = integrate.quad(integrand, lo, hi, epsabs=1e-13, epsrel=1e-12, limit=200)
    return D * value


def main():
    rng = np.random.default_rng(20261214)
    points = []
    while len(points) < 200:
        S = float(np.exp(rng.uniform(math.log(20), math.log(8000))))
        T = float(rng.uniform(2 / 365, 2.0))
        r = float(rng.uniform(0.0, 0.08))
        c = float(rng.uniform(-0.05, 0.08))
        sigma = float(rng.uniform(0.05, 1.5))
        F = S * math.exp(c * T)
        K = float(F * math.exp(rng.normal(0, 0.6 * sigma * math.sqrt(T))))
        call = bool(rng.integers(0, 2))
        ref = closed_form(S, K, sigma, T, r, c, call)
        if ref["price"] < 1e-6 * S:
            continue
        ref["integrated"] = integrated(S, K, sigma, T, r, c, call)
        points.append({"spot": S, "strike": K, "sigma": sigma, "years": T, "rate": r,
                       "carry": c, "call": call, **ref})
    out = pathlib.Path(__file__).resolve().parent.parent / "tests" / "data" / "vol_reference.json"
    out.write_text(json.dumps({"generator": "scripts/reference_vol.py", "points": points}, indent=1))
    worst = max(abs(p["price"] - p["integrated"]) / max(p["price"], 1e-12) for p in points)
    print(f"{len(points)} Punkte, größte relative Abweichung Formel/Integration {worst:.2e}")


if __name__ == "__main__":
    main()
