import { describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../test/loadWasm';
import { initSync, render_image_pdf } from '../../../wasm/pkg/hotel_erp_wasm';
import { receiptAsPdf } from './paymentReceiptPdf';

// Minimal valid 1x1 RGBA PNG
const PNG_1X1 = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
  0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
  0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
  0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
  0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
]);

describe('paymentReceiptPdf & krilla image PDF WASM', () => {
  it('passes PDF uploads through untouched', async () => {
    const pdfBlob = new Blob([new Uint8Array([0x25, 0x50, 0x44, 0x46])], {
      type: 'application/pdf',
    });
    const out = await receiptAsPdf(pdfBlob);
    expect(out).toBe(pdfBlob);
  });

  it('rejects unsupported non-image/non-pdf blobs', async () => {
    const txtBlob = new Blob(['hello'], { type: 'text/plain' });
    await expect(receiptAsPdf(txtBlob)).rejects.toThrow();
  });

  it('renders a valid PDF from PNG bytes via real hotel_erp_wasm binary', () => {
    const wasmBytes = readWasmBinary('src/wasm/pkg/hotel_erp_wasm_bg.wasm');
    initSync({ module: wasmBytes });
    const out = render_image_pdf(PNG_1X1, 'image/png');
    expect(out.length).toBeGreaterThan(200);
    expect(String.fromCharCode(...out.subarray(0, 5))).toBe('%PDF-');
  });
});
