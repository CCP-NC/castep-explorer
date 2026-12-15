import type { MdGeomFrame } from "../pkg/castep_outputs_wasm";
export * from "../pkg/castep_outputs_wasm";

declare module "../pkg/castep_outputs_wasm" {
  interface MdGeomReader extends Iterable<MdGeomFrame> {}
}

/**
 * Initialise the WebAssembly module. Idempotent: repeated calls share one promise.
 * In Node/Bun the sibling `.wasm` file is read from disk; in browsers it is fetched.
 */
export function init(
  wasmInput?: RequestInfo | URL | Response | BufferSource | WebAssembly.Module,
): Promise<void>;
export default init;
