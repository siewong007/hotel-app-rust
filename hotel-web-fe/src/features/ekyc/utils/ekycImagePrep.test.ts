import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import fc from 'fast-check';
import { readWasmBinary } from '../../../test/loadWasm';
import { inspectBackupHeaderAsync } from '../../../wasm/erpToolsClient';
import { resetPdfClientForTests } from '../../../wasm/pdfClient';
import {
  analyzeDocumentRgbaMetrics,
  assessLumaSharpnessScore,
  initEkycWasmSync,
  prepareCompactDataUrlImage,
  prepareEkycImageUpload,
  resetEkycWasmForTests,
  stripJpegExifBytes,
} from './ekycImagePrep';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder('latin1');

function buildSyntheticJpegWithExifAndIcc(): Uint8Array<ArrayBuffer> {
  const bytes: number[] = [];
  // SOI
  bytes.push(0xff, 0xd8);
  // APP1 EXIF segment (length = 2 + 10 = 12 = 0x0C)
  bytes.push(0xff, 0xe1, 0x00, 0x0c);
  bytes.push(...textEncoder.encode('Exif\0\0GPS!'));
  // APP2 ICC_PROFILE segment (length = 2 + 14 = 16 = 0x10)
  bytes.push(0xff, 0xe2, 0x00, 0x10);
  bytes.push(...textEncoder.encode('ICC_PROFILE\0\x01\x01'));
  // COM segment (length = 2 + 4 = 6 = 0x06)
  bytes.push(0xff, 0xfe, 0x00, 0x06);
  bytes.push(...textEncoder.encode('note'));
  // SOS + entropy + EOI
  bytes.push(0xff, 0xda, 0x00, 0x04, 0x12, 0x34, 0xab, 0xcd, 0xff, 0xd9);
  return new Uint8Array(bytes);
}

describe('ekycImagePrep WASM pipeline', () => {
  beforeAll(() => {
    const wasmBytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
    initEkycWasmSync(wasmBytes);
  });

  afterAll(() => {
    resetEkycWasmForTests();
  });

  it('strips APP1 Exif and COM segments while keeping ICC_PROFILE and passing PNGs through', () => {
    const dirtyJpg = buildSyntheticJpegWithExifAndIcc();
    const cleaned = stripJpegExifBytes(dirtyJpg);
    expect(cleaned).not.toBeNull();
    const cleanedArr = cleaned!;
    expect(cleanedArr.slice(0, 2)).toEqual(new Uint8Array([0xff, 0xd8]));
    expect(cleanedArr.slice(-2)).toEqual(new Uint8Array([0xff, 0xd9]));
    const ascii = textDecoder.decode(cleanedArr);
    expect(ascii).not.toContain('Exif');
    expect(ascii).not.toContain('note');
    expect(ascii).toContain('ICC_PROFILE');

    const pngHeader = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    expect(stripJpegExifBytes(pngHeader)).toEqual(pngHeader);
  });

  it('scores sharp checkerboards much higher than flat luma patches', () => {
    const sharp = new Uint8Array(16 * 16);
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 16; x++) {
        sharp[y * 16 + x] = (x + y) % 2 === 0 ? 240 : 15;
      }
    }
    const flat = new Uint8Array(16 * 16).fill(128);

    const sharpScore = assessLumaSharpnessScore(sharp, 16, 16);
    const flatScore = assessLumaSharpnessScore(flat, 16, 16);

    expect(sharpScore).not.toBeNull();
    expect(sharpScore!).toBeGreaterThan(10_000);
    expect(flatScore).toBe(0);
  });

  it('prepares a synthetic JPEG File end-to-end by stripping EXIF bytes without base64 bloat', async () => {
    const dirtyJpg = buildSyntheticJpegWithExifAndIcc();
    const file = new File([dirtyJpg], 'id_front.jpg', { type: 'image/jpeg' });
    const prepared = await prepareEkycImageUpload(file);

    expect(prepared.exifStripped).toBe(true);
    expect(prepared.file.size).toBeLessThan(file.size);
    expect(prepared.file.type).toBe('image/jpeg');
    const outBytes = new Uint8Array(await prepared.file.arrayBuffer());
    const outText = textDecoder.decode(outBytes);
    expect(outText).not.toContain('Exif');
    expect(outText).toContain('ICC_PROFILE');
  });

  it('flags underexposure, specular flash glare, and sharp lighting via RGBA metrics WASM kernel', () => {
    const darkRgba = new Uint8Array(16 * 16 * 4);
    for (let i = 0; i < darkRgba.length; i += 4) {
      darkRgba[i] = 15;
      darkRgba[i + 1] = 15;
      darkRgba[i + 2] = 15;
      darkRgba[i + 3] = 255;
    }
    const darkMetrics = analyzeDocumentRgbaMetrics(darkRgba, 16, 16);
    expect(darkMetrics).not.toBeNull();
    expect(darkMetrics!.is_too_dark).toBe(true);
    expect(darkMetrics!.has_glare).toBe(false);
    expect(darkMetrics!.is_blurry).toBe(true);

    const glareRgba = new Uint8Array(16 * 16 * 4);
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 16; x++) {
        const off = (y * 16 + x) * 4;
        const v = y < 4 && x < 12 ? 255 : (x + y) % 2 === 0 ? 170 : 35;
        glareRgba[off] = v;
        glareRgba[off + 1] = v;
        glareRgba[off + 2] = v;
        glareRgba[off + 3] = 255;
      }
    }
    const glareMetrics = analyzeDocumentRgbaMetrics(glareRgba, 16, 16);
    expect(glareMetrics).not.toBeNull();
    expect(glareMetrics!.has_glare).toBe(true);
    expect(glareMetrics!.is_too_dark).toBe(false);
    expect(glareMetrics!.is_blurry).toBe(false);
    expect(glareMetrics!.glare_ratio).toBeGreaterThan(0.08);
  });

  it('produces an EXIF-stripped base64 data URL in prepareCompactDataUrlImage', async () => {
    const dirtyJpg = buildSyntheticJpegWithExifAndIcc();
    const file = new File([dirtyJpg], 'avatar.jpg', { type: 'image/jpeg' });
    const dataUrl = await prepareCompactDataUrlImage(file, 512);
    expect(dataUrl.startsWith('data:image/jpeg;base64,')).toBe(true);
    const decoded = atob(dataUrl.slice('data:image/jpeg;base64,'.length));
    expect(decoded).not.toContain('Exif');
    expect(decoded).toContain('ICC_PROFILE');
  });

  it('never silently drops EXIF stripping or backup fallback when Worker transfers detach ArrayBuffers', async () => {
    const origWorker = globalThis.Worker;
    class DetachingFailWorker {
      onmessage: ((ev: MessageEvent) => void) | null = null;
      onerror: ((ev: Event) => void) | null = null;
      postMessage(data: { id: number }, transfer?: Transferable[]) {
        if (Array.isArray(transfer)) {
          for (const item of transfer) {
            if (item instanceof ArrayBuffer && item.byteLength > 0) {
              structuredClone(item, { transfer: [item] });
            }
          }
        }
        queueMicrotask(() => {
          this.onmessage?.({
            data: { id: data.id, ok: false, error: 'simulated worker error after transfer' },
          } as MessageEvent);
        });
      }
      terminate() {}
    }

    vi.stubGlobal('Worker', DetachingFailWorker);
    resetPdfClientForTests();
    try {
      const dirtyJpg = buildSyntheticJpegWithExifAndIcc();
      const file = new File([dirtyJpg], 'id_front.jpg', { type: 'image/jpeg' });
      const prepared = await prepareEkycImageUpload(file);
      expect(prepared.exifStripped).toBe(true);
      expect(prepared.file.size).toBeLessThan(file.size);

      const jsonBytes = textEncoder.encode('{"version":"1.0","tables":{}}');
      const inspected = await inspectBackupHeaderAsync(jsonBytes);
      expect(inspected.valid).toBe(true);
      expect(inspected.format).toBe('json');
      expect(jsonBytes.byteLength).toBeGreaterThan(0);
    } finally {
      resetPdfClientForTests();
      if (origWorker === undefined) {
        vi.unstubAllGlobals();
      } else {
        vi.stubGlobal('Worker', origWorker);
      }
    }
  });

  it('stripJpegExifBytes preserves SOI/EOI markers across arbitrary APP1/COM payloads', () => {
    fc.assert(
      fc.property(
        fc.uint8Array({ minLength: 4, maxLength: 64 }),
        (payload) => {
          const segLen = 2 + 6 + payload.length;
          const bytes: number[] = [
            0xff, 0xd8,
            0xff, 0xe1, (segLen >> 8) & 0xff, segLen & 0xff,
            0x45, 0x78, 0x69, 0x66, 0x00, 0x00,
            ...payload,
            0xff, 0xda, 0x00, 0x04, 0x12, 0x34, 0xab, 0xcd, 0xff, 0xd9,
          ];
          const input = new Uint8Array(bytes);
          const cleaned = stripJpegExifBytes(input);
          expect(cleaned).not.toBeNull();
          expect(cleaned!.slice(0, 2)).toEqual(new Uint8Array([0xff, 0xd8]));
          expect(cleaned!.slice(-2)).toEqual(new Uint8Array([0xff, 0xd9]));
          expect(cleaned!.byteLength).toBeLessThan(input.byteLength);
        },
      ),
      { numRuns: 50 },
    );
  });
});
