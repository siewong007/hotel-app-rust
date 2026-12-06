/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/** Loads a compiled `.wasm` binary from a path relative to `hotel-web-fe/`. */
export function readWasmBinary(relPath: string): Uint8Array<ArrayBuffer> {
  const buf = readFileSync(resolve(process.cwd(), relPath));
  return new Uint8Array(buf).slice();
}
