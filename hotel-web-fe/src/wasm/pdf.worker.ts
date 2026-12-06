/// <reference lib="webworker" />
import type { LocaleCode } from '../i18n/locales';
import { getPdfFontKeys, loadPdfFontsForLocale } from '../utils/pdfFont';
import initWasm, {
  analyze_document_image_metrics_json,
  build_safe_csv_bytes,
  has_pdf_font,
  register_pdf_font,
  render_folio_pdf_cached,
  render_image_pdf,
  render_table_report_pdf_cached,
  strip_jpeg_exif,
} from './pkg/hotel_erp_wasm';
import erpWasmUrl from './pkg/hotel_erp_wasm_bg.wasm?url';

type WorkerRequest =
  | {
      id: number;
      kind: 'table-report';
      specJson: string;
      locale: LocaleCode;
    }
  | {
      id: number;
      kind: 'folio-pdf';
      specJson: string;
      locale: LocaleCode;
    }
  | {
      id: number;
      kind: 'csv-export';
      rowsJson: string;
      includeBom: boolean;
    }
  | {
      id: number;
      kind: 'image-pdf';
      imageBytes: ArrayBuffer;
      mimeType: string;
    }
  | {
      id: number;
      kind: 'strip-jpeg-exif';
      jpegBytes: ArrayBuffer;
    }
  | {
      id: number;
      kind: 'analyze-image-quality';
      rgbaBuffer: ArrayBuffer;
      width: number;
      height: number;
    };

let wasmReadyPromise: Promise<void> | null = null;

const ensureWasm = (): Promise<void> => {
  wasmReadyPromise ??= initWasm({ module_or_path: erpWasmUrl })
    .then(() => undefined)
    .catch((err) => {
      wasmReadyPromise = null;
      throw err;
    });
  return wasmReadyPromise;
};

const ensureLocaleFontsRegistered = async (locale: LocaleCode): Promise<{ regularKey: string; boldKey?: string }> => {
  const keys = getPdfFontKeys(locale);
  const needRegular = !has_pdf_font(keys.regularKey);
  const needBold = Boolean(keys.boldKey && !has_pdf_font(keys.boldKey));

  if (!needRegular && !needBold) {
    return keys;
  }

  const bundle = await loadPdfFontsForLocale(locale);
  if (!has_pdf_font(bundle.regularKey)) {
    register_pdf_font(bundle.regularKey, bundle.regularBytes);
  }
  if (bundle.boldKey && bundle.boldBytes && !has_pdf_font(bundle.boldKey)) {
    register_pdf_font(bundle.boldKey, bundle.boldBytes);
  }
  return { regularKey: bundle.regularKey, boldKey: bundle.boldKey };
};

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    await ensureWasm();

    if (req.kind === 'table-report') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(req.locale);
      const pdfBytes = render_table_report_pdf_cached(req.specJson, regularKey, boldKey ?? null);
      const out = pdfBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'folio-pdf') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(req.locale);
      const pdfBytes = render_folio_pdf_cached(req.specJson, regularKey, boldKey ?? null);
      const out = pdfBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'csv-export') {
      const csvBytes = build_safe_csv_bytes(req.rowsJson, req.includeBom);
      const out = csvBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'strip-jpeg-exif') {
      const stripped = strip_jpeg_exif(new Uint8Array(req.jpegBytes));
      const out = stripped.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'analyze-image-quality') {
      const text = analyze_document_image_metrics_json(
        new Uint8Array(req.rgbaBuffer),
        req.width,
        req.height,
      );
      self.postMessage({ id: req.id, ok: true, text });
      return;
    }

    const pdfBytes = render_image_pdf(new Uint8Array(req.imageBytes), req.mimeType);
    const out = pdfBytes.slice();
    self.postMessage(
      { id: req.id, ok: true, buffer: out.buffer },
      [out.buffer],
    );
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({ id: req.id, ok: false, error: message });
  }
};
