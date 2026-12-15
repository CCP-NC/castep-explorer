// Universal ESM entry point for castep-outputs (browser, Web Worker, Node, Bun, Deno).
//
// During development this file lives in `js/` and imports the wasm-pack output
// from `../pkg/`. `scripts/assemble.mjs` copies it into `pkg/` rewriting that
// prefix to `./`, giving a self-contained package.
import wasmInit, { MdGeomReader } from "../pkg/castep_outputs_wasm.js";

export * from "../pkg/castep_outputs_wasm.js";

// Make MdGeomReader usable with `for...of`.
if (!MdGeomReader.prototype[Symbol.iterator]) {
  MdGeomReader.prototype[Symbol.iterator] = function* () {
    for (;;) {
      const frame = this.nextFrame();
      if (frame === undefined) return;
      yield frame;
    }
  };
}

const WASM_FILE = "../pkg/castep_outputs_wasm_bg.wasm";

let initPromise = null;

const isNode = () =>
  typeof process !== "undefined" && Boolean(process.versions && process.versions.node);

/**
 * Initialise the WebAssembly module. Safe to call repeatedly; only the first
 * call does any work.
 *
 * @param {RequestInfo | URL | Response | BufferSource | WebAssembly.Module} [wasmInput]
 *   Optional explicit source for the `.wasm` binary.
 * @returns {Promise<void>}
 */
export function init(wasmInput) {
  if (!initPromise) {
    initPromise = (async () => {
      if (wasmInput !== undefined && wasmInput !== null) {
        await wasmInit({ module_or_path: wasmInput });
      } else if (isNode()) {
        const { readFile } = await import(/* webpackIgnore: true */ "node:fs/promises");
        const bytes = await readFile(new URL(WASM_FILE, import.meta.url));
        await wasmInit({ module_or_path: bytes });
      } else {
        await wasmInit({ module_or_path: new URL(WASM_FILE, import.meta.url) });
      }
    })().catch((err) => {
      initPromise = null;
      throw err;
    });
  }
  return initPromise;
}

export default init;
