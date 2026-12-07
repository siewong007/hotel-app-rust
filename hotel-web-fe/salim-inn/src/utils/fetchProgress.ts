export const KNOWN_ASSET_BYTES = {
  exteriorBin: 7_051_000,
  exteriorTexPack: 2_560_000,
  roomsBin: 2_508_000,
  roomsTexPack: 1_458_000,
  splatSpz: 1_112_500,
  cinemaSeg0: 6_629_753,
} as const;

export interface FetchProgressOptions {
  expectedBytes?: number;
  onProgress?: (loaded: number, total: number, fraction: number) => void;
  minIntervalMs?: number;
}

/**
 * Fetches a binary asset as an ArrayBuffer while streaming progress updates
 * from ReadableStream chunks. Guards against compressed HTTP responses where
 * Content-Length reflects wire bytes rather than decompressed chunk bytes.
 */
export async function fetchArrayBufferWithProgress(
  url: string,
  opts: FetchProgressOptions = {},
): Promise<ArrayBuffer> {
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`Asset fetch failed (${url}): ${res.status}`);
  }

  if (!res.body || typeof res.body.getReader !== 'function') {
    const buf = await res.arrayBuffer();
    opts.onProgress?.(buf.byteLength, buf.byteLength, 1);
    return buf;
  }

  const contentLength = Number(res.headers.get('content-length') ?? 0);
  const hasEncoding = Boolean(res.headers.get('content-encoding'));
  const total = hasEncoding
    ? (opts.expectedBytes ?? 0)
    : contentLength > 0
      ? contentLength
      : (opts.expectedBytes ?? 0);
  const minIntervalMs = opts.minIntervalMs ?? 32;

  const reader = res.body.getReader();
  const chunks: Uint8Array[] = [];
  let received = 0;
  let lastEmit = 0;
  let lastFraction = 0;

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    if (!value || value.byteLength === 0) continue;

    chunks.push(value);
    received += value.byteLength;

    const rawFraction =
      total > 0
        ? Math.min(0.99, received / total)
        : Math.min(0.95, 1 - Math.exp(-received / 2_000_000));
    const fraction = Math.max(lastFraction, rawFraction);
    const now = typeof performance !== 'undefined' ? performance.now() : Date.now();

    if (now - lastEmit >= minIntervalMs || fraction - lastFraction >= 0.02) {
      lastEmit = now;
      lastFraction = fraction;
      opts.onProgress?.(received, Math.max(received, total), fraction);
    }
  }

  const out = new Uint8Array(received);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }

  opts.onProgress?.(received, Math.max(received, total), 1);
  return out.buffer;
}
