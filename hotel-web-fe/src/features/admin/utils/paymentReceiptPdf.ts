import { t } from '../../../i18n';
import { renderImagePdf } from '../../../wasm/pdfClient';

const PDF_CONTENT_TYPE = 'application/pdf';

/**
 * Returns a PDF suitable for viewing in the browser. Existing PDF uploads are
 * returned untouched; supported image uploads (JPEG, PNG, WebP, GIF) are
 * wrapped into a single-page A4 PDF off the main thread by the krilla WASM worker.
 */
export async function receiptAsPdf(receipt: Blob): Promise<Blob> {
  const mime = receipt.type.toLowerCase();
  if (mime.startsWith(PDF_CONTENT_TYPE)) {
    return receipt;
  }

  if (!mime.startsWith('image/')) {
    throw new Error(t('paymentApprovals.errors.receiptUnsupported', undefined, 'admin'));
  }

  const rawBuffer = await receipt.arrayBuffer();
  const pdfBytes = await renderImagePdf(rawBuffer, mime);
  const copy = new Uint8Array(pdfBytes.byteLength);
  copy.set(pdfBytes);
  return new Blob([copy], { type: PDF_CONTENT_TYPE });
}
