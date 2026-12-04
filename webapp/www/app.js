// Influenza vaccine-averted burden tool: browser UI.
// All model computation happens in the WebAssembly engine (worker.js).
"use strict";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const STORAGE_KEY = "avb-inputs-v1";
const OUTCOMES = [
  { key: "nohosp", label: "Non-hospitalized illnesses" },
  { key: "hosp", label: "Hospitalized illnesses" },
  { key: "maill", label: "Medically-attended illnesses" },
  { key: "death", label: "Deaths" },
  { key: "overall", label: "Overall illnesses" },
];
const SCEN_METRICS = [
  { key: "pf_overall", label: "Prevented fraction (overall illnesses)", fmt: "pct" },
  { key: "nnv_overall", label: "Number needed to vaccinate (overall illnesses)", fmt: "int" },
  { key: "avert_hosp", label: "Averted hospitalized illnesses", fmt: "int" },
  { key: "avert_overall", label: "Averted overall illnesses", fmt: "int" },
  { key: "avert_nohosp", label: "Averted non-hospitalized illnesses", fmt: "int" },
  { key: "avert_maill", label: "Averted medically attended illnesses", fmt: "int" },
  { key: "avert_death", label: "Averted deaths", fmt: "int" },
];
const STRATEGY_NAMES = ["Base strategy", "Strategy 1", "Strategy 2", "Strategy 3", "Strategy 4"];
const LEVEL_NAMES = ["Base", "Coverage 1", "Coverage 2", "Coverage 3", "Coverage 4"];

// ---------------------------------------------------------------- state

const nulls = (n) => Array(n).fill(null);
const emptyParams = () => ({
  ve_hosp: { est: null, lcl: null, ucl: null },
  ve_ill: { est: null, lcl: null, ucl: null },
  mult_nonhosp: null, mult_ma: null, mult_deathhosp: null, death_overall: null,
});

function blankState() {
  return {
    country: "", season: "", target_group: "", pop_size: null,
    program: "actual", months: null, first_month: 1,
    ve_assumption: "waning", default_year0: true,
    year0: { params: emptyParams(), coverage: nulls(12), hosp: nulls(12) },
    seasons: [0, 1, 2, 3].map(emptyParams),
    coverage: nulls(48), hosp: nulls(48),
    nsim: 5000, seed: 123,
    scen: {
      coverage: [0, 1, 2, 3].map(() => nulls(4)),
      strategies: [0, 1, 2, 3].map(() => [0, 1, 2, 3].map(() => nulls(12))),
    },
  };
}

const EXAMPLE = {
  country: "Exampleland", season: "2022/23", target_group: "Adults aged 65 years and older",
  pop_size: 1000000, program: "actual", months: 24, first_month: 9,
  ve_assumption: "waning", default_year0: true,
  seasons: [
    { ve_hosp: { est: 0.45, lcl: 0.30, ucl: 0.57 }, ve_ill: { est: 0.40, lcl: 0.28, ucl: 0.50 },
      mult_nonhosp: 10, mult_ma: 0.45, mult_deathhosp: 0.08, death_overall: 0.6 },
    { ve_hosp: { est: 0.35, lcl: 0.20, ucl: 0.48 }, ve_ill: { est: 0.30, lcl: 0.15, ucl: 0.42 },
      mult_nonhosp: 12 },
  ],
  coverage: [0.05, 0.20, 0.15, 0.05, 0.02, 0.01, 0, 0, 0, 0, 0, 0,
             0.06, 0.22, 0.14, 0.04, 0.02, 0, 0, 0, 0, 0, 0, 0],
  hosp: [20, 40, 120, 450, 900, 700, 300, 100, 40, 20, 10, 10,
         30, 60, 200, 600, 1100, 800, 350, 120, 50, 25, 15, 10],
  scen: {
    coverage: [[0.6, 0.6], [0.7, 0.75]],
    strategies: [
      [[0.4, 0.4, 0.15, 0.05], [0.4, 0.4, 0.15, 0.05]],
      [[0.1, 0.3, 0.3, 0.2, 0.1], [0.1, 0.3, 0.3, 0.2, 0.1]],
    ],
  },
};

let state = blankState();
let lastRun = null; // { res, snap }
let lastScen = null; // { res, snap }
let inputsDirty = false;

/** Overlay `src` onto `dst`, keeping dst's shape (unknown keys are ignored). */
function merge(dst, src) {
  if (src === null || typeof src !== "object") return dst;
  if (Array.isArray(dst)) {
    if (!Array.isArray(src)) return dst;
    for (let i = 0; i < dst.length && i < src.length; i++) {
      if (dst[i] !== null && typeof dst[i] === "object") merge(dst[i], src[i]);
      else dst[i] = sanitize(src[i], dst[i]);
    }
    return dst;
  }
  for (const k of Object.keys(dst)) {
    if (!(k in src)) continue;
    if (dst[k] !== null && typeof dst[k] === "object") merge(dst[k], src[k]);
    else dst[k] = sanitize(src[k], dst[k]);
  }
  return dst;
}

function sanitize(v, fallback) {
  if (v === null) return null;
  if (typeof v === "number") return Number.isFinite(v) ? v : null;
  if (typeof v === "string" || typeof v === "boolean") return v;
  return fallback;
}

function getPath(obj, path) {
  return path.split(".").reduce((o, k) => (o == null ? undefined : o[k]), obj);
}

function setPath(obj, path, value) {
  const keys = path.split(".");
  const last = keys.pop();
  const parent = keys.reduce((o, k) => o[k], obj);
  parent[last] = value;
}

function saveLocal() {
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(state)); } catch (_) { /* storage disabled */ }
}

function loadLocal() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) state = merge(blankState(), JSON.parse(raw));
  } catch (_) { state = blankState(); }
}

// ---------------------------------------------------------------- helpers

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function nSeasons() {
  const m = state.months;
  return Number.isInteger(m) && m >= 12 && m <= 48 ? Math.ceil(m / 12) : 0;
}

function seasonLen(s) {
  return Math.min((s + 1) * 12, state.months) - s * 12;
}

function monthName(j) {
  const f = Number.isInteger(state.first_month) ? state.first_month : 1;
  return MONTHS[(f - 1 + j) % 12];
}

/** Port of the workbook's season-label formula (e.g. "2022/23" -> "2023/2024" for k = 1). */
function seasonLabel(text, k) {
  const s = String(text ?? "").trim();
  if (!s) return "";
  const sep = s.includes("-") ? "-" : s.includes("/") ? "/" : "";
  if (!sep) {
    const v = Number(s);
    return Number.isFinite(v) ? String(v + k) : "";
  }
  const start = Number(s.split(sep)[0].trim());
  return Number.isFinite(start) ? `${start + k}/${start + k + 1}` : "";
}

function seasonTitle(k, text = state.season) {
  const l = seasonLabel(text, k);
  return l ? `Season ${k + 1} (${esc(l)})` : `Season ${k + 1}`;
}

const pctText = (v, d = 1) => (v == null || !Number.isFinite(v) ? "—" : `${(v * 100).toFixed(d)}%`);
const intText = (v) => (v == null || !Number.isFinite(v) ? "—" : Math.round(v).toLocaleString("en-US"));
const fmt = (kind, v) => (kind === "pct" ? pctText(v) : intText(v));
const toPct = (v) => (v == null ? "" : String(+(v * 100).toPrecision(12)));

function download(name, text, type) {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function csv(rows) {
  const cell = (v) => {
    if (v == null) return "";
    const s = String(v);
    return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  };
  return rows.map((r) => r.map(cell).join(",")).join("\n") + "\n";
}

// ---------------------------------------------------------------- engine

const engine = (() => {
  const worker = new Worker("worker.js");
  const pending = new Map();
  let nextId = 1;
  let onProgress = null;
  let readyResolve;
  const ready = new Promise((r) => { readyResolve = r; });
  worker.onmessage = (e) => {
    const m = e.data;
    if (m.type === "ready") readyResolve(true);
    else if (m.type === "fatal") {
      $("#engine-status").textContent = `Engine failed to load: ${m.message}`;
    } else if (m.type === "progress") {
      if (onProgress) onProgress(m.done, m.total);
    } else if (m.type === "result" || m.type === "error") {
      const p = pending.get(m.id);
      pending.delete(m.id);
      if (!p) return;
      if (m.type === "result") p.resolve(m.response);
      else p.reject(new Error(m.message));
    }
  };
  return {
    ready,
    call(request, progress) {
      onProgress = progress || null;
      return new Promise((resolve, reject) => {
        const id = nextId++;
        pending.set(id, { resolve, reject });
        worker.postMessage({ id, request });
      });
    },
  };
})();

function engineInputs() {
  const s = nSeasons();
  const months = state.months;
  return {
    pop_size: state.pop_size,
    program: state.program,
    months,
    ve_assumption: state.ve_assumption,
    default_year0: state.default_year0,
    year0: state.year0,
    seasons: state.seasons.slice(0, s),
    coverage: Number.isInteger(months) ? state.coverage.slice(0, months) : [],
    hosp: Number.isInteger(months) ? state.hosp.slice(0, months) : [],
  };
}

// ---------------------------------------------------------------- inputs form

function veTable(pre, required) {
  const cls = required ? "req" : "opt";
  const row = (k, label) => `
    <tr><th class="left">${label}</th>
      ${["est", "lcl", "ucl"].map((c) => `<td><input type="number" step="any" class="${cls}" data-path="${pre}.${k}.${c}" data-kind="pct" aria-label="${label} ${c}"></td>`).join("")}
    </tr>`;
  return `
    <table>
      <thead><tr><th class="left">Vaccine effectiveness <span class="unit">(%)</span></th><th>Estimate</th><th>Lower CI</th><th>Upper CI</th></tr></thead>
      <tbody>${row("ve_hosp", "VE against hospitalization")}${row("ve_ill", "VE against mild illness")}</tbody>
    </table>`;
}

function multTable(pre, required) {
  const req = required ? "req" : "opt";
  const row = (k, label, kind, cls) => `
    <tr><th class="left">${label}</th>
      <td><input type="number" step="any" class="${cls}" data-path="${pre}.${k}" data-kind="${kind}" aria-label="${label}"></td></tr>`;
  return `
    <table class="mult">
      <thead><tr><th class="left">Multipliers</th><th>Value</th></tr></thead>
      <tbody>
        ${row("mult_nonhosp", "Number of non-hospitalized illnesses for each hospitalized illness", "num", req)}
        ${row("mult_ma", "Proportion of illnesses that were medically attended <span class=unit>(%)</span>", "pct", req)}
        ${row("mult_deathhosp", "(Optional) Proportion of hospitalizations resulting in death <span class=unit>(%)</span>", "pct", "opt")}
        ${row("death_overall", "(Optional) Proportion of all influenza deaths occurring in hospital setting <span class=unit>(%)</span>", "pct", "opt")}
      </tbody>
    </table>`;
}

function monthTable(covPre, hospPre, offset, len, s) {
  const rows = [];
  for (let k = 0; k < len; k++) {
    const j = offset + k;
    rows.push(`<tr>
      <td>${s < 0 ? k - 11 : j + 1}</td><td class="left">${monthName(k)}</td>
      <td><input type="number" step="any" min="0" max="100" class="req" data-path="${covPre}.${s < 0 ? k : j}" data-kind="pct" aria-label="Coverage month ${k + 1}"></td>
      <td><input type="number" step="any" min="0" class="req" data-path="${hospPre}.${s < 0 ? k : j}" data-kind="num" aria-label="Hospitalizations month ${k + 1}"></td>
    </tr>`);
  }
  const totalId = s < 0 ? "year0" : s;
  return `
    <table class="months">
      <thead><tr><th>#</th><th class="left">Month</th><th>Monthly vaccine coverage <span class="unit">(%)</span></th><th>Monthly hospitalizations</th></tr></thead>
      <tbody>${rows.join("")}</tbody>
      <tfoot><tr><th colspan="2" class="left">Season total</th>
        <td class="calc" data-path="season_total.${totalId}"></td>
        <td class="calc" data-path="season_hosp_total.${totalId}"></td></tr></tfoot>
    </table>`;
}

function renderSeasons() {
  const box = $("#season-blocks");
  const S = nSeasons();
  if (!S) {
    box.innerHTML = `<div class="card"><p class="muted">Enter the number of months (12 to 48) to show the season inputs.</p></div>`;
    return;
  }
  let html = "";
  if (!state.default_year0) {
    html += `
      <div class="card season">
        <h2>Season 0 (warm-up year)</h2>
        <div class="season-grid">
          <div>${veTable("year0.params", true)}<br>${multTable("year0.params", true)}</div>
          <div>${monthTable("year0.coverage", "year0.hosp", 0, 12, -1)}</div>
        </div>
      </div>`;
  }
  for (let s = 0; s < S; s++) {
    const req = s === 0;
    html += `
      <div class="card season">
        <h2>${seasonTitle(s)}</h2>
        ${req ? "" : `<p class="hint">VE and multipliers are optional for this season; blank values reuse the previous season's value (shown in grey).</p>`}
        <div class="season-grid">
          <div>${veTable(`seasons.${s}`, req)}<br>${multTable(`seasons.${s}`, req)}</div>
          <div>${monthTable("coverage", "hosp", s * 12, seasonLen(s), s)}</div>
        </div>
      </div>`;
  }
  box.innerHTML = html;
  fillValues(box);
  updateDerived();
}

function fillValues(root) {
  for (const el of $$("[data-path]", root)) {
    if (!(el instanceof HTMLInputElement || el instanceof HTMLSelectElement)) continue;
    const v = getPath(state, el.dataset.path);
    const kind = el.dataset.kind;
    if (kind === "pct") el.value = toPct(v);
    else el.value = v == null ? "" : String(v);
  }
}

function readField(el) {
  const kind = el.dataset.kind || (el.type === "number" ? "num" : "text");
  const raw = el.value.trim();
  if (kind === "text") return el.value;
  if (kind === "bool") return raw === "true";
  if (kind === "sel") return raw;
  if (raw === "") return null;
  const n = Number(raw);
  if (!Number.isFinite(n)) return null;
  if (kind === "pct") return n / 100;
  return n;
}

/** Totals, fallback placeholders and red flags that the workbook shows live. */
function updateDerived() {
  const S = nSeasons();
  const fb = (s, getter) => {
    for (let k = s - 1; k >= 0; k--) {
      const v = getter(state.seasons[k]);
      if (v != null) return [v, k];
    }
    return [null, -1];
  };
  for (let s = 1; s < S; s++) {
    for (const el of $$(`[data-path^="seasons.${s}."]`)) {
      const sub = el.dataset.path.split(".").slice(2).join(".");
      const [v, k] = fb(s, (p) => getPath(p, sub));
      el.placeholder = v == null ? "" : `${el.dataset.kind === "pct" ? toPct(v) : v} (S${k + 1})`;
    }
  }
  const ratio = (s) => {
    const own = state.seasons[s] && state.seasons[s].mult_nonhosp;
    return own != null ? own : fb(s, (p) => p.mult_nonhosp)[0] || 0;
  };
  const setTotal = (id, cov, hosp, r) => {
    const c = $(`[data-path="season_total.${id}"]`);
    const h = $(`[data-path="season_hosp_total.${id}"]`);
    if (!c || !h) return;
    const ct = cov.reduce((a, v) => a + (v || 0), 0);
    const ht = hosp.reduce((a, v) => a + (v || 0), 0);
    c.textContent = pctText(ct);
    h.textContent = intText(ht);
    c.classList.toggle("bad", ct > 1 + 1e-9);
    const over = state.pop_size != null && ht * (1 + r) > state.pop_size;
    h.classList.toggle("bad", over);
    h.title = over ? "Annual infections exceed the target population; check the multiplier and monthly hospitalizations." : "";
  };
  for (let s = 0; s < S; s++) {
    const a = s * 12;
    const b = a + seasonLen(s);
    setTotal(s, state.coverage.slice(a, b), state.hosp.slice(a, b), ratio(s));
  }
  if (!state.default_year0) {
    setTotal("year0", state.year0.coverage, state.year0.hosp, state.year0.params.mult_nonhosp || 0);
  }
}

function clearFieldErrors() {
  for (const el of $$("[aria-invalid]")) el.removeAttribute("aria-invalid");
}

function showMessages(boxSel, errors, warnings) {
  const box = $(boxSel);
  clearFieldErrors();
  const item = (m) => {
    const target = m.field && document.querySelector(`[data-path="${CSS.escape(m.field)}"]`);
    if (target && errors.includes(m)) target.setAttribute("aria-invalid", "true");
    return target && target.matches("input,select")
      ? `<li><a href="#" data-focus="${esc(m.field)}">${esc(m.msg)}</a></li>`
      : `<li>${esc(m.msg)}</li>`;
  };
  let html = "";
  if (errors.length) html += `<div class="msg error"><b>Please correct the following:</b><ul>${errors.map(item).join("")}</ul></div>`;
  if (warnings.length) html += `<div class="msg warn"><b>Warnings:</b><ul>${warnings.map(item).join("")}</ul></div>`;
  box.innerHTML = html;
}

function renderAll() {
  const sel = $("#first-month");
  if (!sel.options.length) {
    sel.innerHTML = MONTHS.map((m, i) => `<option value="${i + 1}">${m}</option>`).join("");
  }
  fillValues($("#tab-inputs"));
  renderSeasons();
  renderScenarioInputs();
}

function onInputEvent(e) {
  const el = e.target;
  if (!(el instanceof HTMLInputElement || el instanceof HTMLSelectElement) || !el.dataset.path) return;
  const path = el.dataset.path;
  if (path.startsWith("season_")) return;
  let value = readField(el);
  if (path === "months" || path === "first_month" || path === "nsim" || path === "seed") {
    value = value == null ? null : Math.trunc(value);
  }
  if (path === "default_year0") value = el.value === "true";
  setPath(state, path, value);
  el.removeAttribute("aria-invalid");
  inputsDirty = true;
  saveLocal();
  const structural = ["months", "default_year0", "first_month", "season"].includes(path);
  if (structural && e.type === "change") {
    renderSeasons();
    renderScenarioInputs();
  } else if (path.startsWith("scen.")) {
    updateScenarioDerived();
  } else {
    updateDerived();
    if (path.startsWith("coverage.")) updateScenarioDerived();
  }
  markStale();
}

function markStale() {
  if (lastRun) $("#results-messages").innerHTML = `<div class="msg warn">Inputs have changed since these results were produced. Run the model again to update them.</div>`;
  if (lastScen) $("#scen-messages").innerHTML = `<div class="msg warn">Inputs have changed since these scenario results were produced. Run the scenarios again to update them.</div>`;
}

// ---------------------------------------------------------------- run model

async function runModel() {
  const btn = $("#btn-run");
  const bar = $("#run-progress");
  const status = $("#run-status");
  btn.disabled = true;
  bar.hidden = false;
  bar.value = 0;
  status.textContent = "Running…";
  const t0 = performance.now();
  const snap = structuredClone(state);
  try {
    const res = await engine.call(
      { cmd: "run", inputs: engineInputs(), nsim: state.nsim ?? 5000, seed: state.seed ?? 123 },
      (d, t) => { bar.value = d / t; status.textContent = `Simulation ${d.toLocaleString("en-US")} of ${t.toLocaleString("en-US")}`; },
    );
    if (!res.ok) {
      showMessages("#input-messages", res.errors, []);
      status.textContent = "Inputs need attention.";
      return;
    }
    showMessages("#input-messages", [], res.warnings);
    lastRun = { res, snap };
    inputsDirty = false;
    status.textContent = `Done in ${((performance.now() - t0) / 1000).toFixed(2)} s.`;
    renderResults();
    selectTab("results");
  } catch (err) {
    status.textContent = `Engine error: ${err.message}`;
  } finally {
    btn.disabled = false;
    bar.hidden = true;
  }
}

function renderResults() {
  if (!lastRun) return;
  const { res, snap } = lastRun;
  const idx = (name) => res.metrics.indexOf(name);
  const deathLabel = snap.seasons[0] && snap.seasons[0].death_overall != null ? "Deaths" : "Hospitalized deaths";
  $("#results-meta").innerHTML = `
    <dt>Target group</dt><dd>${esc(snap.target_group) || "—"}</dd>
    <dt>Country</dt><dd>${esc(snap.country) || "—"}</dd>
    <dt>Population size</dt><dd>${intText(snap.pop_size)}</dd>
    <dt>Program</dt><dd>${snap.program === "actual" ? "1. Actual program" : "2. Hypothetical program"}</dd>
    <dt>VE assumption</dt><dd>${snap.ve_assumption === "waning" ? "Waning VE, cubic function" : "Constant VE for 8 months"}</dd>`;
  const groups = [
    ["presence", "int"], ["absence", "int"], ["avert", "int"], ["pf", "pct"], ["nnv", "int"],
  ];
  let body = "";
  res.labels.forEach((label, b) => {
    const title = b === 0 ? "Overall" : seasonTitle(b - 1, snap.season);
    OUTCOMES.forEach((o, i) => {
      const isDeath = o.key === "death";
      const missing = isDeath && !res.has_deaths[b];
      const cells = groups.map(([g, kind]) => {
        const k = idx(`${g}_${o.key}`);
        if (missing) return `<td class="num">—</td><td class="ui"></td>`;
        return `<td class="num">${fmt(kind, res.point[b][k])}</td><td class="ui">(${fmt(kind, res.lcl[b][k])} – ${fmt(kind, res.ucl[b][k])})</td>`;
      }).join("");
      body += `<tr class="${i === 0 ? "overall" : ""}">
        ${i === 0 ? `<td class="season" rowspan="${OUTCOMES.length}">${title}</td>` : ""}
        <td class="left">${isDeath ? deathLabel : o.label}</td>${cells}</tr>`;
    });
  });
  $("#results-table").innerHTML = `
    <table class="results">
      <thead>
        <tr><th class="left" rowspan="2">Season</th><th class="left" rowspan="2">Outcomes</th>
          <th colspan="2">Presence of vaccine</th><th colspan="2">Absence of vaccine</th>
          <th colspan="2">Averted</th><th colspan="2">Prevented fraction</th><th colspan="2">NNV</th></tr>
        <tr>${groups.map(() => "<th>Estimate</th><th>(95% UI)</th>").join("")}</tr>
      </thead>
      <tbody>${body}</tbody>
    </table>`;
  $("#results-note").textContent =
    `Point estimates use the inputs as entered. 95% uncertainty intervals (UI) are the 2.5th and 97.5th percentiles of ` +
    `${res.nsim.toLocaleString("en-US")} Monte Carlo simulations (seed ${res.seed}). Season 0 (warm-up) is excluded. ` +
    `NNV = number needed to vaccinate to avert one outcome.`;
  $("#results-messages").innerHTML = res.warnings.length
    ? `<div class="msg warn"><ul>${res.warnings.map((w) => `<li>${esc(w.msg)}</li>`).join("")}</ul></div>` : "";
  $("#btn-csv").disabled = false;
  $("#btn-monthly-csv").disabled = false;
}

function resultsCsv() {
  const { res, snap } = lastRun;
  const rows = [["season", "metric", "point_estimate", "mc_mean", "lcl_2.5", "ucl_97.5"]];
  res.labels.forEach((label, b) => {
    const season = b === 0 ? "Overall" : (seasonLabel(snap.season, b - 1) || `Season ${b}`);
    res.metrics.forEach((m, k) => rows.push([season, m, res.point[b][k], res.mean[b][k], res.lcl[b][k], res.ucl[b][k]]));
  });
  download("averted_burden_results.csv", csv(rows), "text/csv");
}

function monthlyCsv() {
  const { res, snap } = lastRun;
  const keys = Object.keys(res.monthly);
  const rows = [["month_index", "season", "month", "coverage", "hospitalizations_input", ...keys]];
  const f = Number.isInteger(snap.first_month) ? snap.first_month : 1;
  res.table.forEach((r, t) => {
    rows.push([t - 11, Math.floor(t / 12), MONTHS[(f - 1 + t) % 12], r.mnth_coverage, r.mnth_hosp, ...keys.map((k) => res.monthly[k][t])]);
  });
  download("averted_burden_monthly.csv", csv(rows), "text/csv");
}

// ---------------------------------------------------------------- scenarios

function baseCoverage(s) {
  const a = s * 12;
  return state.coverage.slice(a, a + seasonLen(s)).reduce((x, v) => x + (v || 0), 0);
}

function renderScenarioInputs() {
  const S = nSeasons();
  const covBox = $("#scen-coverage");
  const stratBox = $("#scen-strategies");
  if (!S) {
    covBox.innerHTML = stratBox.innerHTML = `<p class="muted">Enter the number of months on the Inputs tab first.</p>`;
    return;
  }
  const seasons = [...Array(S).keys()];
  covBox.innerHTML = `
    <table>
      <thead><tr><th class="left">Coverage level <span class="unit">(%)</span></th>${seasons.map((s) => `<th>${seasonTitle(s)}</th>`).join("")}</tr></thead>
      <tbody>
        <tr><th class="left">Base</th>${seasons.map((s) => `<td class="calc" data-path="scen.base.${s}"></td>`).join("")}</tr>
        ${[0, 1, 2, 3].map((i) => `<tr><th class="left">Coverage ${i + 1}</th>${seasons.map((s) => `<td><input type="number" step="any" min="0" max="100" class="opt" data-path="scen.coverage.${i}.${s}" data-kind="pct" aria-label="Coverage ${i + 1} season ${s + 1}"></td>`).join("")}</tr>`).join("")}
      </tbody>
    </table>`;
  stratBox.innerHTML = `<div class="strategy-tables">${seasons.map((s) => {
    const rows = [];
    for (let k = 0; k < seasonLen(s); k++) {
      rows.push(`<tr><td>${s * 12 + k + 1}</td><td class="left">${monthName(k)}</td>
        <td class="calc" data-path="scen.baseshare.${s}.${k}"></td>
        ${[0, 1, 2, 3].map((j) => `<td><input type="number" step="any" min="0" max="100" class="opt" data-path="scen.strategies.${j}.${s}.${k}" data-kind="pct" aria-label="Strategy ${j + 1} season ${s + 1} month ${k + 1}"></td>`).join("")}</tr>`);
    }
    return `
      <div><h3>${seasonTitle(s)}</h3>
      <table>
        <thead><tr><th>#</th><th class="left">Month</th><th>Base</th>${[1, 2, 3, 4].map((j) => `<th>Strategy ${j} <span class="unit">(%)</span></th>`).join("")}</tr></thead>
        <tbody>${rows.join("")}</tbody>
        <tfoot><tr><th colspan="2" class="left">Total</th><td class="calc" data-path="scen.basetotal.${s}"></td>
          ${[0, 1, 2, 3].map((j) => `<td class="calc" data-path="scen.strategy_total.${j}.${s}"></td>`).join("")}</tr></tfoot>
      </table></div>`;
  }).join("")}</div>`;
  fillValues($("#tab-scenarios"));
  updateScenarioDerived();
}

function updateScenarioDerived() {
  const S = nSeasons();
  for (let s = 0; s < S; s++) {
    const base = baseCoverage(s);
    const cell = $(`[data-path="scen.base.${s}"]`);
    if (cell) cell.textContent = pctText(base);
    let bt = 0;
    for (let k = 0; k < seasonLen(s); k++) {
      const share = base > 0 ? (state.coverage[s * 12 + k] || 0) / base : 0;
      bt += share;
      const c = $(`[data-path="scen.baseshare.${s}.${k}"]`);
      if (c) c.textContent = pctText(share);
    }
    const btc = $(`[data-path="scen.basetotal.${s}"]`);
    if (btc) btc.textContent = pctText(bt);
    for (let j = 0; j < 4; j++) {
      const vals = state.scen.strategies[j][s].slice(0, seasonLen(s));
      const any = vals.some((v) => v != null);
      const tot = vals.reduce((a, v) => a + (v || 0), 0);
      const c = $(`[data-path="scen.strategy_total.${j}.${s}"]`);
      if (c) {
        c.textContent = any ? pctText(tot) : "";
        c.classList.toggle("bad", any && Math.abs(tot - 1) > 1e-6);
      }
    }
  }
}

async function runScenarios() {
  const btn = $("#btn-run-scen");
  const status = $("#scen-status");
  btn.disabled = true;
  status.textContent = "Running…";
  const snap = structuredClone(state);
  try {
    const S = nSeasons();
    const res = await engine.call({
      cmd: "scenarios",
      inputs: engineInputs(),
      scenarios: {
        coverage: state.scen.coverage.map((r) => r.slice(0, S)),
        strategies: state.scen.strategies.map((st) => st.slice(0, S)),
      },
    });
    if (!res.ok) {
      const onInputs = res.errors.filter((e) => !e.field.startsWith("scen."));
      showMessages("#scen-messages", res.errors, []);
      status.textContent = onInputs.length ? "Fix the model inputs on the Inputs tab first." : "Scenario inputs need attention.";
      return;
    }
    showMessages("#scen-messages", [], res.warnings);
    lastScen = { res, snap };
    status.textContent = `Done: ${res.runs.length} scenario combinations.`;
    renderScenarioResults();
  } catch (err) {
    status.textContent = `Engine error: ${err.message}`;
  } finally {
    btn.disabled = false;
  }
}

function renderScenarioResults() {
  if (!lastScen) return;
  const { res, snap } = lastScen;
  const metric = SCEN_METRICS.find((m) => m.key === $("#scen-metric").value) || SCEN_METRICS[3];
  const k = res.metrics.indexOf(metric.key);
  const levels = res.levels.map((l, i) => (l ? i : -1)).filter((i) => i >= 0);
  const strategies = res.strategies.map((s, i) => (s ? i : -1)).filter((i) => i >= 0);
  const value = (li, si, b) => {
    const run = res.runs.find((r) => r.level === li && r.strategy === si);
    if (!run) return null;
    if (metric.key.endsWith("death") && !res.has_deaths[b]) return null;
    return run.buckets[b][k];
  };
  let html = "";
  for (let b = 1; b < res.labels.length; b++) {
    const s = b - 1;
    const head = levels.map((li) => `<th>${LEVEL_NAMES[li]}<br><span class="unit">${pctText(res.levels[li][s])}</span></th>`).join("");
    const rows = strategies.map((si) => `<tr><th class="left">${STRATEGY_NAMES[si]}</th>${levels.map((li) => `<td>${fmt(metric.fmt, value(li, si, b))}</td>`).join("")}</tr>`).join("");
    const chart = barChart(
      levels.map((li) => ({ label: `${LEVEL_NAMES[li]} (${pctText(res.levels[li][s])})`, values: strategies.map((si) => value(li, si, b)) })),
      strategies.map((si) => STRATEGY_NAMES[si]),
      metric.fmt,
    );
    html += `
      <div class="scen-year">
        <h3>Year ${b}: ${esc(metric.label)} &middot; ${seasonTitle(s, snap.season)}</h3>
        <div class="scen-flex">
          <div class="table-wrap"><table><thead><tr><th class="left">Deployment \\ Coverage</th>${head}</tr></thead><tbody>${rows}</tbody></table></div>
          <div class="chart">${chart}</div>
        </div>
      </div>`;
  }
  $("#scen-results").innerHTML = html;
  $("#scen-results-card").hidden = false;
}

const PALETTE = ["#005ea2", "#e66100", "#2e8540", "#9d4edd", "#b3261e"];

function niceStep(range) {
  const raw = range / 5;
  const p = 10 ** Math.floor(Math.log10(raw));
  const f = raw / p;
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10) * p;
}

/** Grouped bar chart as an SVG string. */
function barChart(groups, series, kind) {
  const W = 620, H = 320, L = 70, R = 10, T = 12, B = 70;
  const vals = groups.flatMap((g) => g.values).filter((v) => v != null && Number.isFinite(v));
  if (!vals.length) return `<p class="muted">No values to chart.</p>`;
  let lo = Math.min(0, ...vals), hi = Math.max(0, ...vals);
  if (hi === lo) hi = lo + 1;
  const step = niceStep(hi - lo);
  lo = Math.floor(lo / step) * step;
  hi = Math.ceil(hi / step) * step;
  const y = (v) => T + (H - T - B) * (1 - (v - lo) / (hi - lo));
  const gw = (W - L - R) / groups.length;
  const bw = Math.max(4, (gw * 0.8) / series.length);
  let svg = `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Scenario chart">`;
  for (let v = lo; v <= hi + step / 2; v += step) {
    svg += `<g class="grid"><line x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}"/></g>`;
    svg += `<text x="${L - 6}" y="${y(v) + 4}" text-anchor="end">${esc(fmt(kind, v))}</text>`;
  }
  groups.forEach((g, gi) => {
    const x0 = L + gi * gw + gw * 0.1;
    g.values.forEach((v, si) => {
      if (v == null || !Number.isFinite(v)) return;
      const top = y(Math.max(v, 0)), bot = y(Math.min(v, 0));
      svg += `<rect x="${x0 + si * bw}" y="${top}" width="${bw - 1}" height="${Math.max(0.5, bot - top)}" fill="${PALETTE[si % PALETTE.length]}"><title>${esc(series[si])}, ${esc(g.label)}: ${esc(fmt(kind, v))}</title></rect>`;
    });
    svg += `<text x="${L + gi * gw + gw / 2}" y="${H - B + 16}" text-anchor="middle">${esc(g.label)}</text>`;
  });
  svg += `<g class="axis"><line x1="${L}" x2="${W - R}" y1="${y(0)}" y2="${y(0)}"/><line x1="${L}" x2="${L}" y1="${T}" y2="${H - B}"/></g>`;
  series.forEach((s, si) => {
    const x = L + si * 110;
    svg += `<rect x="${x}" y="${H - 28}" width="10" height="10" fill="${PALETTE[si % PALETTE.length]}"/><text x="${x + 14}" y="${H - 19}">${esc(s)}</text>`;
  });
  return svg + "</svg>";
}

// ---------------------------------------------------------------- tabs & toolbar

function selectTab(name) {
  for (const b of $$(".tabs button")) b.setAttribute("aria-selected", String(b.dataset.tab === name));
  for (const s of $$("main > .tab")) s.hidden = s.id !== `tab-${name}`;
  if (location.hash !== `#${name}`) history.replaceState(null, "", `#${name}`);
}

function loadInputs(obj) {
  state = merge(blankState(), obj);
  lastRun = null;
  lastScen = null;
  saveLocal();
  renderAll();
  $("#results-table").innerHTML = `<p class="muted">Run the model on the Inputs tab to see results.</p>`;
  for (const id of ["#results-messages", "#input-messages", "#scen-messages", "#results-meta", "#results-note"]) $(id).innerHTML = "";
  $("#scen-results-card").hidden = true;
  $("#btn-csv").disabled = true;
  $("#btn-monthly-csv").disabled = true;
}

function init() {
  loadLocal();
  renderAll();

  const scenMetric = $("#scen-metric");
  scenMetric.innerHTML = SCEN_METRICS.map((m) => `<option value="${m.key}">${esc(m.label)}</option>`).join("");
  scenMetric.value = "avert_overall";
  scenMetric.addEventListener("change", renderScenarioResults);

  for (const root of [$("#tab-inputs"), $("#tab-scenarios")]) {
    root.addEventListener("input", onInputEvent);
    root.addEventListener("change", onInputEvent);
  }
  for (const box of ["#input-messages", "#scen-messages"]) {
    $(box).addEventListener("click", (e) => {
      const a = e.target.closest("[data-focus]");
      if (!a) return;
      e.preventDefault();
      const el = document.querySelector(`[data-path="${CSS.escape(a.dataset.focus)}"]`);
      if (el) { el.scrollIntoView({ block: "center" }); el.focus(); }
    });
  }
  for (const b of $$(".tabs button")) b.addEventListener("click", () => selectTab(b.dataset.tab));
  $("#btn-run").addEventListener("click", runModel);
  $("#btn-run-scen").addEventListener("click", runScenarios);
  $("#btn-csv").addEventListener("click", resultsCsv);
  $("#btn-monthly-csv").addEventListener("click", monthlyCsv);
  $("#btn-example").addEventListener("click", () => loadInputs(EXAMPLE));
  $("#btn-save").addEventListener("click", () => download("averted_burden_inputs.json", JSON.stringify(state, null, 2), "application/json"));
  $("#btn-clear").addEventListener("click", () => {
    if (confirm("Clear all inputs and results?")) loadInputs({});
  });
  $("#file-open").addEventListener("change", async (e) => {
    const file = e.target.files[0];
    e.target.value = "";
    if (!file) return;
    let obj;
    try {
      obj = JSON.parse((await file.text()).replace(/^\uFEFF/, ""));
    } catch (err) {
      alert(`"${file.name}" is not a valid JSON file (${err.message}).\n\nChoose a file created with "Save inputs".`);
      return;
    }
    const known = ["pop_size", "months", "program", "seasons", "coverage", "hosp"];
    const isInputs = obj !== null && typeof obj === "object" && !Array.isArray(obj) && known.some((k) => k in obj);
    if (!isInputs) {
      alert(`"${file.name}" does not contain inputs for this tool.\n\nChoose a file created with "Save inputs".`);
      return;
    }
    loadInputs(obj);
  });

  const tab = location.hash.slice(1);
  selectTab(["inputs", "results", "scenarios", "about"].includes(tab) ? tab : "inputs");

  engine.ready.then(() => {
    $("#engine-status").textContent = "Engine ready (WebAssembly)";
    $("#btn-run").disabled = false;
    $("#btn-run-scen").disabled = false;
  });
}

document.addEventListener("DOMContentLoaded", init);
