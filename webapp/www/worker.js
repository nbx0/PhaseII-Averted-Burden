// Web worker hosting the compiled model engine (Rust -> WebAssembly).
"use strict";

let exports = null;

async function instantiate() {
  const imports = {
    env: {
      avb_progress: (done, total) => postMessage({ type: "progress", done, total }),
    },
  };
  const url = new URL("engine.wasm", self.location.href);
  let result;
  if (WebAssembly.instantiateStreaming) {
    try {
      result = await WebAssembly.instantiateStreaming(fetch(url), imports);
    } catch (_) {
      result = null; // wrong MIME type on some static hosts: fall back below
    }
  }
  if (!result) {
    const bytes = await (await fetch(url)).arrayBuffer();
    result = await WebAssembly.instantiate(bytes, imports);
  }
  exports = result.instance.exports;
}

function call(request) {
  const bytes = new TextEncoder().encode(JSON.stringify(request));
  const ptr = exports.avb_alloc(bytes.length);
  new Uint8Array(exports.memory.buffer, ptr, bytes.length).set(bytes);
  const len = exports.avb_call(ptr, bytes.length);
  exports.avb_free(ptr, bytes.length);
  const out = new Uint8Array(exports.memory.buffer, exports.avb_result_ptr(), len);
  return JSON.parse(new TextDecoder().decode(out));
}

let ready = instantiate().then(
  () => postMessage({ type: "ready" }),
  (err) => postMessage({ type: "fatal", message: String(err) }),
);

self.onmessage = async (event) => {
  const { id, request } = event.data;
  await ready;
  try {
    const response = call(request);
    postMessage({ type: "result", id, response });
  } catch (err) {
    // A trap leaves the instance unusable; start a fresh one for the next call.
    ready = instantiate();
    postMessage({ type: "error", id, message: String(err) });
  }
};
