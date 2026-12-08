import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchArrayBufferWithProgress } from './fetchProgress';

const originalFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = originalFetch;
  vi.restoreAllMocks();
});

function streamFromChunks(chunks: Uint8Array[]): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const c of chunks) controller.enqueue(c);
      controller.close();
    },
  });
}

describe('fetchArrayBufferWithProgress', () => {
  it('streams chunks, emits monotonic fractions ending at 1, and concatenates bytes', async () => {
    const c1 = new Uint8Array([1, 2, 3, 4]);
    const c2 = new Uint8Array([5, 6, 7, 8]);
    const c3 = new Uint8Array([9, 10]);

    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(streamFromChunks([c1, c2, c3]), {
        status: 200,
        headers: { 'content-length': '10' },
      }),
    ) as unknown as typeof fetch;

    const events: Array<{ loaded: number; total: number; fraction: number }> = [];
    const buf = await fetchArrayBufferWithProgress('/asset.bin', {
      minIntervalMs: 0,
      onProgress: (loaded, total, fraction) => {
        events.push({ loaded, total, fraction });
      },
    });

    expect(Array.from(new Uint8Array(buf))).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    expect(events.length).toBeGreaterThanOrEqual(2);
    expect(events[events.length - 1]).toEqual({ loaded: 10, total: 10, fraction: 1 });
    for (let i = 1; i < events.length; i++) {
      expect(events[i].fraction).toBeGreaterThanOrEqual(events[i - 1].fraction);
    }
  });

  it('uses expectedBytes instead of compressed Content-Length when Content-Encoding is set', async () => {
    const c1 = new Uint8Array(60);
    const c2 = new Uint8Array(40);

    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(streamFromChunks([c1, c2]), {
        status: 200,
        headers: {
          'content-encoding': 'br',
          'content-length': '25',
        },
      }),
    ) as unknown as typeof fetch;

    const fractions: number[] = [];
    const buf = await fetchArrayBufferWithProgress('/asset.bin', {
      expectedBytes: 200,
      minIntervalMs: 0,
      onProgress: (_loaded, _total, fraction) => {
        fractions.push(fraction);
      },
    });

    expect(buf.byteLength).toBe(100);
    // First chunk (60/200 = 0.30) must not jump to 1.0 despite content-length=25
    expect(fractions[0]).toBeCloseTo(0.3, 4);
    expect(fractions[fractions.length - 1]).toBe(1);
    for (const f of fractions.slice(0, -1)) {
      expect(f).toBeLessThanOrEqual(0.99);
    }
  });

  it('falls back cleanly when response body is null', async () => {
    const payload = new Uint8Array([11, 22, 33]).buffer;
    const mockRes = {
      ok: true,
      status: 200,
      body: null,
      headers: new Headers(),
      arrayBuffer: vi.fn().mockResolvedValue(payload),
    } as unknown as Response;

    globalThis.fetch = vi.fn().mockResolvedValue(mockRes) as unknown as typeof fetch;

    const onProgress = vi.fn();
    const buf = await fetchArrayBufferWithProgress('/fallback.bin', { onProgress });

    expect(buf).toBe(payload);
    expect(onProgress).toHaveBeenCalledWith(3, 3, 1);
  });

  it('throws with HTTP status when response is not ok', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(null, { status: 404 }),
    ) as unknown as typeof fetch;

    await expect(fetchArrayBufferWithProgress('/missing.bin')).rejects.toThrow('404');
  });
});
