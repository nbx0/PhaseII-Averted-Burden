#!/usr/bin/env python3
"""Recalculate the original Excel workbook with a formula engine (pycel) and
compare it with the Rust engine, cell for cell.

usage: excel_reference.py <case.json> [--avb path/to/avb]

The macros are emulated:
  * "Run model" (SolveStartingVE): Solver is replaced by R's optimize() (Brent)
    on the same objective, |AVERAGE(D3:D10) - A3|, and the result is written to
    HelperFunctions!B/J like Solver would.
  * VE harmonisation (Inputs Worksheet_Change): VE against hospitalization below
    VE against illness is set equal to it before the inputs are entered.
  * "Run scenarios" (Run_Scenarios): each 'Scenarios Export' column is pasted
    into 'Scen EffectivelyVax'!A3:A62 and the yearly outputs are read back.

--patch-known-issues corrects three workbook inconsistencies (see
patch_known_issues) so that any remaining difference is a porting error.
Requires: pip install pycel
"""
import json
import logging
import math
import os
import re
import subprocess
import sys
import tempfile

from pycel import ExcelCompiler
from pycel.excelwrapper import ExcelOpxWrapper


def _defined_names(self):
    # pycel 1.0b30 predates openpyxl 3.1's DefinedNameDict
    if self.workbook is not None and self._defined_names is None:
        self._defined_names = {}
        names = self.workbook.defined_names
        for d_name in (names.values() if hasattr(names, "values") else names.definedName):
            try:
                dest = [(alias, ws) for ws, alias in d_name.destinations if ws in self.workbook]
            except Exception:
                continue
            if dest:
                self._defined_names[str(d_name.name)] = dest
    return self._defined_names


ExcelOpxWrapper.defined_names = property(_defined_names)

HERE = os.path.dirname(os.path.abspath(__file__))
WORKBOOK = os.path.join(HERE, "..", "..", "Phase 2 data input tool_final.xlsm")
MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
# Inputs-sheet rows: (VE hosp, VE ill, first multiplier row) per season; None = season 0 override
SEASON_ROWS = {None: (39, 40, 43), 0: (53, 54, 57), 1: (67, 68, 71), 2: (79, 80, 83), 3: (91, 92, 95)}
OUTCOME_ROWS = ["nohosp", "hosp", "maill", "death", "overall"]
RESULT_COLS = {"C": "presence", "E": "absence", "G": "avert", "I": "pf", "K": "nnv"}
SCEN_COLS = {"AQ": "pf_overall", "AV": "nnv_overall", "AH": "avert_hosp", "AL": "avert_overall",
             "AI": "avert_nohosp", "AK": "avert_maill", "AJ": "avert_death"}
SCEN_YEAR_ROWS = [27, 39, 51, 63]


def aggregate(function_num, options, *refs):
    """pycel plugin: AGGREGATE(9, 6, range) = SUM ignoring error values."""
    if function_num != 9 or options != 6:
        return "#VALUE!"
    total = 0.0
    for ref in refs:
        rows = ref if isinstance(ref, tuple) else ((ref,),)
        for row in rows:
            for v in row:
                if isinstance(v, (int, float)) and not isinstance(v, bool):
                    total += v
    return total


def brent_fmin(ax, bx, f, tol):
    """R's optimize() (Brent_fmin), as used by waning_ve() and the Rust engine."""
    c = (3.0 - math.sqrt(5.0)) * 0.5
    eps = math.sqrt(sys.float_info.epsilon)
    a, b = ax, bx
    v = w = x = a + c * (b - a)
    d = e = 0.0
    fx = fv = fw = f(x)
    tol3 = tol / 3.0
    while True:
        xm = (a + b) * 0.5
        tol1 = eps * abs(x) + tol3
        t2 = tol1 * 2.0
        if abs(x - xm) <= t2 - (b - a) * 0.5:
            return x
        p = q = r = 0.0
        if abs(e) > tol1:
            r = (x - w) * (fx - fv)
            q = (x - v) * (fx - fw)
            p = (x - v) * q - (x - w) * r
            q = (q - r) * 2.0
            if q > 0.0:
                p = -p
            else:
                q = -q
            r, e = e, d
        if abs(p) >= abs(q * 0.5 * r) or p <= q * (a - x) or p >= q * (b - x):
            e = (b - x) if x < xm else (a - x)
            d = c * e
        else:
            d = p / q
            u = x + d
            if u - a < t2 or b - u < t2:
                d = tol1 if x < xm else -tol1
        u = x + d if abs(d) >= tol1 else (x + tol1 if d > 0.0 else x - tol1)
        fu = f(u)
        if fu <= fx:
            if u < x:
                b = x
            else:
                a = x
            v, w, x = w, x, u
            fv, fw, fx = fw, fx, fu
        else:
            if u < x:
                a = u
            else:
                b = u
            if fu <= fw or w == x:
                v, fv, w, fw = w, fw, u, fu
            elif fu <= fv or v == x or v == w:
                v, fv = u, fu


def average_ve(s):
    vals = [max(0.0, s + (-1.37 * 2.0 * m) + (0.18 * 4.0 * (m * m)) - (0.03 * 8.0 * (m * m * m))) for m in range(8)]
    mean = sum(vals) / 8.0
    return mean + sum(x - mean for x in vals) / 8.0


def starting_ve(target):
    return brent_fmin(0.0, 100.0, lambda s: abs(average_ve(s) - target), sys.float_info.epsilon ** 0.25)


def harmonise(p):
    h, i = p.get("ve_hosp") or {}, p.get("ve_ill") or {}
    keys = ("est", "lcl", "ucl")
    if all(h.get(k) is not None for k in keys) and all(i.get(k) is not None for k in keys) and h["est"] < i["est"]:
        p["ve_hosp"] = dict(i)


def num(v):
    if isinstance(v, bool):
        return math.nan
    if isinstance(v, (int, float)):
        return float(v)
    return math.nan  # blank, "", or Excel error


def put(xl, addr, value):
    xl.evaluate(addr)  # pycel only sets cells already in its cell map
    xl.set_value(addr, value)


def enter_inputs(xl, case):
    s = lambda addr, v: put(xl, addr, v)
    s("Selections!L1", 1)
    s("Selections!L2", 1)
    s("Inputs!F8", case["pop_size"])
    s("Inputs!F10", "1. Actual program" if case.get("program", "actual") == "actual" else "2. Hypothetical program")
    s("Inputs!B12", case["months"])
    s("Inputs!B14", MONTHS[(case.get("first_month") or 1) - 1])
    s("Inputs!F16", "Waning VE, cubic function (default)" if case.get("ve_assumption", "waning") == "waning" else "Constant VE for 8 months")
    s("Inputs!F18", "Yes" if case.get("default_year0", True) else "No")

    def params(season, p):
        hrow, irow, mrow = SEASON_ROWS[season]
        for row, ci in ((hrow, p.get("ve_hosp") or {}), (irow, p.get("ve_ill") or {})):
            for col, k in (("B", "est"), ("D", "lcl"), ("F", "ucl")):
                if ci.get(k) is not None:
                    s(f"Inputs!{col}{row}", ci[k])
        for off, k in enumerate(("mult_nonhosp", "mult_ma", "mult_deathhosp", "death_overall")):
            if p.get(k) is not None:
                s(f"Inputs!F{mrow + off}", p[k])

    for i, p in enumerate(case.get("seasons", [])):
        params(i, p)
    for j in range(case["months"]):
        s(f"Inputs!J{52 + j}", case["coverage"][j])
        s(f"Inputs!P{52 + j}", case["hosp"][j])
    if not case.get("default_year0", True):
        y0 = case["year0"]
        params(None, y0["params"])
        for k in range(12):
            s(f"Inputs!J{38 + k}", y0["coverage"][k])
            s(f"Inputs!P{38 + k}", y0["hosp"][k])


def solve_starting_ve(xl):
    for r in (3, 17, 31, 45, 59):
        for tcol, bcol in (("A", "B"), ("I", "J")):
            target = num(xl.evaluate(f"HelperFunctions!{tcol}{r}"))
            if not math.isnan(target):
                put(xl, f"HelperFunctions!{bcol}{r}", starting_ve(target))


def run_scenarios(xl, case, n_seasons):
    sc = case.get("scenarios") or {}
    for i, level in enumerate(sc.get("coverage", [])[:4]):
        for s_, v in enumerate(level[:4]):
            if v is not None:
                put(xl, f"Scenarios!{'CDEF'[s_]}{6 + i}", v)
    for j, strat in enumerate(sc.get("strategies", [])[:4]):
        for s_, shares in enumerate(strat[:4]):
            for k, v in enumerate(shares[:12]):
                if v is not None:
                    put(xl, f"Scenarios!{'DEFG'[j]}{14 + 14 * s_ + k}", v)
    out = []
    for col in range(25):
        letter = chr(ord("A") + col)
        vals = [xl.evaluate(f"'Scenarios Export'!{letter}{r}") for r in range(2, 62)]
        if not isinstance(vals[12], (int, float)):
            continue  # scenario not active (Scenario Results hides it)
        for r, v in enumerate(vals):
            put(xl, f"'Scen EffectivelyVax'!A{3 + r}", v if isinstance(v, (int, float)) else None)
        years = []
        for y in range(n_seasons):
            years.append({m: num(xl.evaluate(f"'Scen Hypothetical vaccine model'!{c}{SCEN_YEAR_ROWS[y]}")) for c, m in SCEN_COLS.items()})
        out.append({"level": col // 5, "strategy": col % 5, "years": years})
    return out


def patch_known_issues(wb):
    """Workbook inconsistencies; the web app follows the R script instead."""
    # 1. Month 13 splits effectively/not effectively vaccinated with two different seasons' VE.
    wb["Current vaccine model"]["F16"].value = "=C16*D16*(1-HelperFunctions!G$17)"
    # 2. Season-0 VE curves use the default (averaged) VE even when season 0 is entered by the user.
    wb["HelperFunctions"]["A3"].value = "=Export!D2*100"
    wb["HelperFunctions"]["I3"].value = "=Export!G2*100"
    # 3. Season-0 waning returns and scenario season-0 coverage read the default coverage rows.
    default_cov = re.compile(r"Inputs!\$?J\$?(2[4-9]|3[0-5])\b")
    for name in ("EffectivelyVax", "Scenarios Export"):
        for row in wb[name].iter_rows():
            for c in row:
                if isinstance(c.value, str) and default_cov.search(c.value):
                    c.value = default_cov.sub(lambda m: f"Export!$B${int(m.group(1)) - 22}", c.value)


def excel_side(case, patch=False):
    xl = ExcelCompiler(filename=WORKBOOK, plugins=[__name__])
    if patch:
        patch_known_issues(xl.excel.workbook)
    # pycel never recalculates a formula cell that has a cached value in the file
    for ws in xl.excel.workbook.worksheets:
        ws_values = xl.excel.workbook_dataonly[ws.title]
        for row in ws.iter_rows():
            for c in row:
                if not isinstance(c.value, (int, float, type(None))) and (
                        not isinstance(c.value, str) or c.value.startswith("=")):
                    ws_values[c.coordinate].value = None
    enter_inputs(xl, case)
    solve_starting_ve(xl)
    months = case["months"]
    n_seasons = (months + 11) // 12
    export_cols = "BCDEFGHIJKLMN"
    export = [[num(xl.evaluate(f"Export!{c}{2 + t}")) for c in export_cols] for t in range(12 + months)]
    results = []
    for b in range(n_seasons + 1):
        block = {}
        for o, outcome in enumerate(OUTCOME_ROWS):
            for col, group in RESULT_COLS.items():
                block[f"{group}_{outcome}"] = num(xl.evaluate(f"Results!{col}{6 + 5 * b + o}"))
        results.append(block)
    scen = run_scenarios(xl, case, n_seasons) if case.get("scenarios") else []
    return export, results, scen


def engine_side(case, avb):
    def call(req):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump(req, f)
        try:
            return json.loads(subprocess.check_output([avb, "api", f.name]))
        finally:
            os.unlink(f.name)

    point = call({"cmd": "point", "inputs": case})
    if not point["ok"]:
        sys.exit(f"engine rejected inputs: {point['errors']}")
    scen = call({"cmd": "scenarios", "inputs": case, "scenarios": case["scenarios"]}) if case.get("scenarios") else None
    return point, scen


def rel(a, b):
    if math.isnan(a) or math.isnan(b) or math.isinf(a) or math.isinf(b):
        return 0.0 if (math.isnan(a) or math.isinf(a)) and (math.isnan(b) or math.isinf(b)) else math.inf
    return abs(a - b) / max(abs(b), 1e-9)


def main():
    logging.getLogger("pycel").setLevel(logging.CRITICAL)  # errors in unused blank rows are expected
    args = sys.argv[1:]
    avb = os.path.join(HERE, "..", "target", "release", "avb")
    if "--avb" in args:
        avb = args[args.index("--avb") + 1]
    case_path = args[0]
    patch = "--patch-known-issues" in args
    with open(case_path) as f:
        case = json.load(f)
    for p in case.get("seasons", []):
        harmonise(p)
    if not case.get("default_year0", True):
        harmonise(case["year0"]["params"])

    export, results, scen = excel_side(case, patch)
    point, eng_scen = engine_side(case, avb)
    names = point["metrics"]
    # Excel's Results/scenario formulas sum 12 rows per season, so a partial final season is an error there.
    partial = case["months"] // 12 + 1 if case["months"] % 12 else None
    skipped = 0

    report = {}

    def track(section, key, a, b):
        d = rel(a, b)
        worst = report.setdefault(section, [0.0, "", 0])
        worst[2] += 1
        if d > worst[0]:
            worst[0], worst[1] = d, f"{key}: app={a:.10g} excel={b:.10g}"

    cols = ["mnth_coverage", "mnth_hosp", "adjve_ill", "adjve_ill_lcl", "adjve_ill_ucl", "adjve_hosp", "adjve_hosp_lcl",
            "adjve_hosp_ucl", "mult_ma", "mult_deathhosp", "mult_nonhosp", "death_overall", "target_pop_size"]
    for t, (xrow, erow) in enumerate(zip(export, point["table"])):
        evals = [erow["mnth_coverage"], erow["mnth_hosp"], *erow["adjve_ill"], *erow["adjve_hosp"], erow["mult_ma"],
                 erow["mult_deathhosp"], erow["mult_nonhosp"], erow["death_overall"], erow["target_pop_size"]]
        for c, x, e in zip(cols, xrow, evals):
            track("1 monthly table (Export sheet)", f"row {t + 2} {c}", num(e) if e is not None else math.nan, x)

    for b, block in enumerate(results):
        label = "Overall" if b == 0 else f"season {b}"
        for m, x in block.items():
            if m.endswith("_death") and not point["has_deaths"][b]:
                continue
            if b == partial and math.isnan(x):
                skipped += 1
                continue
            a = point["point"][b][names.index(m)]
            track("2 point estimates (Results tab)", f"{label} {m}", math.nan if a is None else a, x)

    if eng_scen is not None:
        if not eng_scen["ok"]:
            sys.exit(f"engine rejected scenarios: {eng_scen['errors']}")
        runs = {(r["level"], r["strategy"]): r for r in eng_scen["runs"]}
        missing = [(s["level"], s["strategy"]) for s in scen if (s["level"], s["strategy"]) not in runs]
        extra = sorted(set(runs) - {(s["level"], s["strategy"]) for s in scen})
        if missing or extra:
            print(f"scenario sets differ: only in Excel {missing}, only in app {extra}")
        for s in scen:
            r = runs.get((s["level"], s["strategy"]))
            if r is None:
                continue
            for y, vals in enumerate(s["years"]):
                for m, x in vals.items():
                    if m.endswith("_death") and not point["has_deaths"][y + 1]:
                        continue
                    if y + 1 == partial and math.isnan(x):
                        skipped += 1
                        continue
                    a = r["buckets"][y + 1][names.index(m)]
                    track("3 scenarios (Scenario Output)", f"cov{s['level']}/strat{s['strategy']} year {y + 1} {m}",
                          math.nan if a is None else a, x)

    print(f"== {os.path.basename(case_path)}{' (workbook issues patched)' if patch else ''}")
    if skipped:
        print(f"   note: Excel returns errors for partial season {partial}; {skipped} cells not compared")
    status = 0
    for section in sorted(report):
        d, where, n = report[section]
        ok = d < 1e-9
        status |= 0 if ok else 1
        print(f"{'MATCH' if ok else 'DIFF '} {section:34s} cells={n:5d} max rel diff={d:.2e}  {where if not ok or d > 0 else ''}")
    return status


if __name__ == "__main__":
    sys.exit(main())
