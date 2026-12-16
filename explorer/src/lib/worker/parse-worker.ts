import init, { parseAuto, parseCastep, MdGeomReader } from 'castep-outputs-wasm';
import type { Diagnostic, GridDataJs, MdGeomFrame, PdosBinDataJs } from 'castep-outputs-wasm';
import wasmUrl from '../../../../crates/castep-outputs-wasm/pkg/castep_outputs_wasm_bg.wasm?url';
import { extractSeedAndExt } from '../seed-grouper';

export interface ParseRequest {
  type: 'parse';
  id: number;
  filename: string;
  buffer: ArrayBuffer;
  castepFilters?: string;
}

export type ParseResponse =
  | { type: 'progress'; id: number; frames: number }
  | { type: 'result'; id: number; data: { format: string; data: unknown }; warnings: Diagnostic[] }
  | { type: 'error'; id: number; message: string };

const PROGRESS_EVERY = 25;

const ready = init(wasmUrl);

function post(message: ParseResponse, transfer: Transferable[] = []): void {
  self.postMessage(message, transfer);
}

function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === 'object' && err !== null && 'message' in err) return String(err.message);
  return String(err);
}

function parseMdGeom(id: number, buffer: ArrayBuffer, format: string): void {
  const reader = new MdGeomReader(new Uint8Array(buffer));
  try {
    const frames: MdGeomFrame[] = [];
    for (const frame of reader) {
      frames.push(frame);
      if (frames.length % PROGRESS_EVERY === 0) post({ type: 'progress', id, frames: frames.length });
    }
    post({ type: 'result', id, data: { format, data: frames }, warnings: reader.takeWarnings() });
  } finally {
    reader.free();
  }
}

function typedArrayTransfers(format: string, data: unknown): Transferable[] {
  if (format.endsWith('_fmt')) {
    const { columns } = data as GridDataJs;
    return columns.map((column) => column.values.buffer as ArrayBuffer);
  }
  if (format === 'pdos_bin') {
    const { weights } = data as PdosBinDataJs;
    return [weights.buffer as ArrayBuffer];
  }
  return [];
}

self.onmessage = async (event: MessageEvent<ParseRequest>) => {
  const { id, filename, buffer, castepFilters } = event.data;
  try {
    await ready;
    const { ext } = extractSeedAndExt(filename);
    if (ext === 'geom' || ext === 'md') {
      parseMdGeom(id, buffer, ext);
    } else if (ext === 'castep') {
      const res = parseCastep(new Uint8Array(buffer), { filters: castepFilters ?? 'HIGH' });
      post({ type: 'result', id, data: { format: 'castep', data: res.data }, warnings: res.warnings });
    } else {
      const out = parseAuto(filename, new Uint8Array(buffer));
      const transfer = typedArrayTransfers(out.data.format, out.data.data);
      post({ type: 'result', id, data: out.data, warnings: out.warnings }, transfer);
    }
  } catch (err) {
    post({ type: 'error', id, message: errorMessage(err) });
  }
};
