// Smoke test: run every validation case through the WebAssembly build and
// check that it reproduces the native build exactly.
// usage: node validation/wasm_smoke.mjs   (after ./build.sh and cargo build --release)
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
let progressCalls = 0;
const { instance } = await WebAssembly.instantiate(readFileSync(join(root, "www/engine.wasm")), {
  env: { avb_progress: () => { progressCalls++; } },
});
const ex = instance.exports;

function call(request) {
  const bytes = new TextEncoder().encode(JSON.stringify(request));
  const ptr = ex.avb_alloc(bytes.length);
  new Uint8Array(ex.memory.buffer, ptr, bytes.length).set(bytes);
  const len = ex.avb_call(ptr, bytes.length);
  ex.avb_free(ptr, bytes.length);
  return JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ex.avb_result_ptr(), len)));
}

let failed = 0;
const dir = join(root, "validation/cases");
for (const f of readdirSync(dir).filter((x) => x.endsWith(".json"))) {
  const inputs = JSON.parse(readFileSync(join(dir, f), "utf8"));
  const request = { cmd: "run", inputs, nsim: 5000, seed: 123 };
  const t0 = performance.now();
  const wasm = call(request);
  const ms = performance.now() - t0;
  const reqFile = join(tmpdir(), `avb-smoke-${f}`);
  writeFileSync(reqFile, JSON.stringify(request));
  const native = JSON.parse(execFileSync(join(root, "target/release/avb"), ["api", reqFile], { maxBuffer: 1 << 26 }));
  // Transcendental functions (ln/exp/pow) may differ in the last bit between
  // the platform libm and the wasm libm, so compare numerically.
  const maxRel = (a, b) => {
    let m = 0;
    a.flat().forEach((x, i) => {
      const y = b.flat()[i];
      if (x === null || y === null) { if (x !== y) m = Infinity; return; }
      m = Math.max(m, Math.abs(x - y) / Math.max(Math.abs(y), 1e-9));
    });
    return m;
  };
  const dPoint = maxRel(wasm.point, native.point);
  const dMc = Math.max(maxRel(wasm.mean, native.mean), maxRel(wasm.lcl, native.lcl), maxRel(wasm.ucl, native.ucl));
  const same = dPoint < 1e-12 && dMc < 1e-6;
  if (!wasm.ok || !same) failed++;
  console.log(`${f}: ok=${wasm.ok} point_rel_diff=${dPoint.toExponential(1)} mc_rel_diff=${dMc.toExponential(1)} ${ms.toFixed(0)} ms`);
}

const bad = call({ cmd: "run", inputs: { months: 7 } });
console.log(`invalid input rejected: ${!bad.ok} (${bad.errors?.[0]?.msg})`);
if (bad.ok) failed++;
const scen = call({
  cmd: "scenarios",
  inputs: JSON.parse(readFileSync(join(dir, "actual_24m_waning.json"), "utf8")),
  scenarios: { coverage: [[0.6, 0.6]], strategies: [[[0.5, 0.5], [0.5, 0.5]]] },
});
console.log(`scenarios ok=${scen.ok} runs=${scen.runs?.length}`);
if (!scen.ok || scen.runs.length !== 4) failed++;
console.log(`progress callbacks: ${progressCalls}`);
process.exit(failed ? 1 : 0);
