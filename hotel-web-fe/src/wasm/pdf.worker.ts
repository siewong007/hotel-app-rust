/// <reference lib="webworker" />
import type { LocaleCode } from '../i18n/locales';
import { getPdfFontKeys, loadPdfFontsForLocale } from '../utils/pdfFont';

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
      kind: 'image-pdf';
      imageBytes: ArrayBuffer;
      mimeType: string;
    };

let pdfReadyPromise: Promise<ErpPdfWasmModule> | null = null;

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

const toTransferableArrayBuffer = (bytes: Uint8Array): ArrayBuffer => {
  if (
    bytes.byteOffset === 0 &&
    bytes.byteLength === bytes.buffer.byteLength &&
    !(typeof SharedArrayBuffer !== 'undefined' && bytes.buffer instanceof SharedArrayBuffer)
  ) {
    return bytes.buffer as ArrayBuffer;
  }
  return bytes.slice().buffer;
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
    const pdfMod = await ensurePdfWasm();

    if (req.kind === 'table-report') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(pdfMod, req.locale);
      const pdfBytes = pdfMod.render_table_report_pdf_cached(
        req.specJson,
        regularKey,
        boldKey ?? null,
      );
      const buffer = toTransferableArrayBuffer(pdfBytes);
      self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
      return;
    }

    if (req.kind === 'folio-pdf') {
      const { regularKey, boldKey } = await ensureLocaleFontsRegistered(pdfMod, req.locale);
      const pdfBytes = pdfMod.render_folio_pdf_cached(
        req.specJson,
        regularKey,
        boldKey ?? null,
      );
      const buffer = toTransferableArrayBuffer(pdfBytes);
      self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
      return;
    }

    const pdfBytes = pdfMod.render_image_pdf(new Uint8Array(req.imageBytes), req.mimeType);
    const buffer = toTransferableArrayBuffer(pdfBytes);
    self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({ id: req.id, ok: false, error: message });
  }
};
