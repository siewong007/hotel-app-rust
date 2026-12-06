/// <reference lib="webworker" />
import type { LocaleCode } from '../i18n/locales';
import { getPdfFontKeys, loadPdfFontsForLocale } from '../utils/pdfFont';

type ErpCoreWasmModule = typeof import('./core-pkg/hotel_erp_core_wasm');
type ErpPdfWasmModule = typeof import('./pkg/hotel_erp_wasm');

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

let coreReadyPromise: Promise<ErpCoreWasmModule> | null = null;
let pdfReadyPromise: Promise<ErpPdfWasmModule> | null = null;

const ensureCoreWasm = (): Promise<ErpCoreWasmModule> => {
  coreReadyPromise ??= Promise.all([
    import('./core-pkg/hotel_erp_core_wasm'),
    import('./core-pkg/hotel_erp_core_wasm_bg.wasm?url'),
  ])
    .then(async ([mod, urlMod]) => {
      await mod.default({ module_or_path: urlMod.default });
      return mod;
    })
    .catch((err) => {
      coreReadyPromise = null;
      throw err;
    });
  return coreReadyPromise;
};

const ensurePdfWasm = (): Promise<ErpPdfWasmModule> => {
  pdfReadyPromise ??= Promise.all([
    import('./pkg/hotel_erp_wasm'),
    import('./pkg/hotel_erp_wasm_bg.wasm?url'),
  ])
    .then(async ([mod, urlMod]) => {
      await mod.default({ module_or_path: urlMod.default });
      return mod;
    })
    .catch((err) => {
      pdfReadyPromise = null;
      throw err;
    });
  return pdfReadyPromise;
};

const ensureLocaleFontsRegistered = async (
  pdfMod: ErpPdfWasmModule,
  locale: LocaleCode,
): Promise<{ regularKey: string; boldKey?: string }> => {
  const keys = getPdfFontKeys(locale);
  const needRegular = !pdfMod.has_pdf_font(keys.regularKey);
  const needBold = Boolean(keys.boldKey && !pdfMod.has_pdf_font(keys.boldKey));

  if (!needRegular && !needBold) {
    return keys;
  }

  const bundle = await loadPdfFontsForLocale(locale);
  if (!pdfMod.has_pdf_font(bundle.regularKey)) {
    pdfMod.register_pdf_font(bundle.regularKey, bundle.regularBytes);
  }
  if (bundle.boldKey && bundle.boldBytes && !pdfMod.has_pdf_font(bundle.boldKey)) {
    pdfMod.register_pdf_font(bundle.boldKey, bundle.boldBytes);
  }
  return { regularKey: bundle.regularKey, boldKey: bundle.boldKey };
};

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    if (req.kind === 'csv-export') {
      const core = await ensureCoreWasm();
      const csvBytes = core.build_safe_csv_bytes(req.rowsJson, req.includeBom);
      const out = csvBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'strip-jpeg-exif') {
      const core = await ensureCoreWasm();
      const stripped = core.strip_jpeg_exif(new Uint8Array(req.jpegBytes));
      const out = stripped.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'analyze-image-quality') {
      const core = await ensureCoreWasm();
      const text = core.analyze_document_image_metrics_json(
        new Uint8Array(req.rgbaBuffer),
        req.width,
        req.height,
      );
      self.postMessage({ id: req.id, ok: true, text });
      return;
    }

    const pdfMod = await ensurePdfWasm();

    if (req.kind === 'table-report') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(pdfMod, req.locale);
      const pdfBytes = pdfMod.render_table_report_pdf_cached(
        req.specJson,
        regularKey,
        boldKey ?? null,
      );
      const out = pdfBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    if (req.kind === 'folio-pdf') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(pdfMod, req.locale);
      const pdfBytes = pdfMod.render_folio_pdf_cached(
        req.specJson,
        regularKey,
        boldKey ?? null,
      );
      const out = pdfBytes.slice();
      self.postMessage(
        { id: req.id, ok: true, buffer: out.buffer },
        [out.buffer],
      );
      return;
    }

    const pdfBytes = pdfMod.render_image_pdf(new Uint8Array(req.imageBytes), req.mimeType);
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
