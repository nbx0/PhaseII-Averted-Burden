#!/usr/bin/env python3
"""Compare Rust engine results with the original R script output.

usage: compare.py <rust_long.csv> <r_long.csv>

Point estimates (`param`) are deterministic and must agree to 1e-6 relative.
Monte Carlo summaries use different random streams, so they are compared
loosely (relative tolerance on the mean and on the 95% interval bounds).
"""
import csv
import math
import sys

PARAM_TOL = 1e-6
MEAN_TOL = 0.03
CI_TOL = 0.10


def num(s):
    s = s.strip()
    if s in ("", "NA", "NaN", "null"):
        return math.nan
    if s in ("Inf", "inf"):
        return math.inf
    if s in ("-Inf", "-inf"):
        return -math.inf
    return float(s)


def load(path):
    with open(path, newline="") as f:
        return {(r["year"], r["metric"]): r for r in csv.DictReader(f)}


def rel(a, b):
    if math.isnan(a) and math.isnan(b):
        return 0.0
    if math.isinf(a) or math.isinf(b):
        return 0.0 if a == b else math.inf
    if math.isnan(a) or math.isnan(b):
        return math.inf
    return abs(a - b) / max(abs(b), 1e-9)


def main():
    rust, ref = load(sys.argv[1]), load(sys.argv[2])
    fails = 0
    worst = {"param": (0, None), "mean": (0, None), "lcl": (0, None), "ucl": (0, None)}
    for key, r in ref.items():
        if key not in rust:
            print(f"missing in rust: {key}")
            fails += 1
            continue
        x = rust[key]
        metric = key[1]
        for col, tol in (("param", PARAM_TOL), ("mean", MEAN_TOL), ("lcl", CI_TOL), ("ucl", CI_TOL)):
            b = num(r[col])
            if col == "param" and math.isnan(b):
                continue  # R does not report overall absence/presence/avert params
            a = num(x[col])
            # R sums missing deaths to 0 (na.rm) and derives NaN/Inf from that;
            # skip death indicators when no death multiplier was supplied.
            if metric.endswith("_death") and (b == 0 or math.isnan(b) or math.isinf(b)):
                continue
            d = rel(a, b)
            # interval bounds of ratios near zero are noisy; use absolute slack
            if col != "param" and abs(b) < 1e-3 and abs(a - b) < 1e-3:
                d = 0.0
            if d > worst[col][0]:
                worst[col] = (d, f"{key[0]}/{metric}: rust={a:.6g} R={b:.6g}")
            if d > tol:
                level = "FAIL" if col == "param" else "warn"
                print(f"{level} {col:5s} {key[0]:>7s} {metric:18s} rust={a:.6g} R={b:.6g} rel={d:.3g}")
                if col == "param":
                    fails += 1
    for col, (d, where) in worst.items():
        print(f"max rel diff {col:5s}: {d:.3g}  ({where})")
    print("PASS" if fails == 0 else f"FAIL ({fails} point-estimate mismatches)")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
