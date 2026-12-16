import type { Diagnostic } from 'castep-outputs-wasm';
import type { ParseRequest, ParseResponse } from './parse-worker';

interface PendingParse {
  resolve: (result: { data: any; warnings: Diagnostic[] }) => void;
  reject: (error: Error) => void;
  onProgress?: (frames: number) => void;
}

export class ParseWorkerClient {
  #worker = new Worker(new URL('./parse-worker.ts', import.meta.url), { type: 'module' });
  #nextId = 1;
  #pending = new Map<number, PendingParse>();

  constructor() {
    this.#worker.onmessage = (event: MessageEvent<ParseResponse>) => this.#handle(event.data);
    this.#worker.onerror = (event: ErrorEvent) => this.#failAll(new Error(event.message || 'parse worker crashed'));
  }

  /**
   * Parse `buffer` in the worker. The buffer is copied before transfer, so the
   * caller keeps its own copy (e.g. to re-parse a `.castep` with `FULL` filters).
   */
  parseFile(
    filename: string,
    buffer: ArrayBuffer,
    opts: { castepFilters?: string; onProgress?: (frames: number) => void } = {},
  ): Promise<{ data: any; warnings: any[] }> {
    const id = this.#nextId++;
    const copy = buffer.slice(0);
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject, onProgress: opts.onProgress });
      const request: ParseRequest = {
        type: 'parse',
        id,
        filename,
        buffer: copy,
        castepFilters: opts.castepFilters,
      };
      this.#worker.postMessage(request, [copy]);
    });
  }

  dispose(): void {
    this.#worker.terminate();
    this.#failAll(new Error('parse worker disposed'));
  }

  #handle(message: ParseResponse): void {
    const pending = this.#pending.get(message.id);
    if (!pending) return;
    switch (message.type) {
      case 'progress':
        pending.onProgress?.(message.frames);
        return;
      case 'result':
        this.#pending.delete(message.id);
        pending.resolve({ data: message.data, warnings: message.warnings });
        return;
      case 'error':
        this.#pending.delete(message.id);
        pending.reject(new Error(message.message));
        return;
    }
  }

  #failAll(error: Error): void {
    for (const pending of this.#pending.values()) pending.reject(error);
    this.#pending.clear();
  }
}
