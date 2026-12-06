import { csvCell } from '../utils/csv';
import { renderSafeCsvBytesInWorker } from './pdfClient';

export interface SafeCsvExportOptions {
  includeBom?: boolean;
}

/**
 * JS fallback producing byte-identical formula-safe RFC-4180 CSV bytes when Web Workers are unavailable (e.g. jsdom).
 */
export const buildSafeCsvBytesFallback = (
  rows: ReadonlyArray<ReadonlyArray<unknown>>,
  includeBom = true,
): Uint8Array => {
  const csv = rows.map((row) => row.map(csvCell).join(',')).join('\n');
  const encoder = new TextEncoder();
  const body = encoder.encode(csv);
  if (!includeBom) {
    return body;
  }
  const out = new Uint8Array(3 + body.byteLength);
  out[0] = 0xef;
  out[1] = 0xbb;
  out[2] = 0xbf;
  out.set(body, 3);
  return out;
};

/**
 * Serializes a 2D table of arbitrary cell values into formula-neutralized RFC-4180 CSV bytes
 * off the main thread via the shared WASM worker, falling back to `csvCell` without Workers.
 */
export const exportSafeCsvBytes = async (
  rows: ReadonlyArray<ReadonlyArray<unknown>>,
  options: SafeCsvExportOptions = {},
): Promise<Uint8Array> => {
  const includeBom = options.includeBom ?? true;
  const normalized: string[][] = rows.map((row) =>
    row.map((val) => (val === null || val === undefined ? '' : String(val))),
  );

  if (typeof Worker !== 'undefined') {
    try {
      return await renderSafeCsvBytesInWorker(JSON.stringify(normalized), includeBom);
    } catch {
      // Fall back to pure-JS RFC-4180 serialization if worker startup fails.
    }
  }

  return buildSafeCsvBytesFallback(normalized, includeBom);
};

/**
 * Triggers a browser download for pre-encoded CSV bytes.
 */
export const downloadCsvBlob = (csvBytes: Uint8Array, filename: string): Blob => {
  const copy = new Uint8Array(csvBytes.byteLength);
  copy.set(csvBytes);
  const blob = new Blob([copy], { type: 'text/csv;charset=utf-8;' });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  URL.revokeObjectURL(url);
  return blob;
};
