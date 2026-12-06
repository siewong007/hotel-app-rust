import { getActiveLocale, type LocaleCode } from '../i18n';

export type PdfOrientation = 'portrait' | 'landscape';
export type PdfAlign = 'left' | 'center' | 'right';

export interface PdfSubtitleLine {
  text: string;
  size?: number;
  bold?: boolean;
  align?: PdfAlign;
}

export interface PdfColumnSpec {
  width_mm?: number;
  align?: PdfAlign;
  bold?: boolean;
}

export interface PdfSectionSpec {
  heading?: string;
  heading_size?: number;
  page_break_before?: boolean;
  show_head?: boolean;
  head?: string[];
  head_fill?: [number, number, number];
  head_text_color?: [number, number, number];
  body: string[][];
  foot?: string[];
  foot_fill?: [number, number, number];
  columns?: PdfColumnSpec[];
  font_size?: number;
  cell_padding_mm?: number;
  grid_border?: boolean;
}

export interface PdfTableReportSpec {
  orientation?: PdfOrientation;
  margin_mm?: number;
  title: string;
  title_align?: PdfAlign;
  title_size?: number;
  subtitle_lines?: PdfSubtitleLine[];
  sections: PdfSectionSpec[];
  footer_template?: string;
}

export interface PdfFolioMetaRow {
  label: string;
  value: string;
}

export interface PdfFolioMetaColumn {
  heading: string;
  rows: PdfFolioMetaRow[];
}

export interface PdfFolioTotalsRow {
  label: string;
  value: string;
  bold?: boolean;
  accent_color?: [number, number, number];
}

export interface PdfFolioQrCodeSpec {
  payload: string;
  caption?: string;
  size_mm?: number;
}

export interface PdfFolioSpec {
  orientation?: PdfOrientation;
  margin_mm?: number;
  hotel_name: string;
  hotel_subtitle?: string;
  document_title: string;
  document_badge?: string;
  accent_color?: [number, number, number];
  meta_columns?: PdfFolioMetaColumn[];
  sections: PdfSectionSpec[];
  totals?: PdfFolioTotalsRow[];
  notes?: string[];
  footer_template?: string;
  qr_code?: PdfFolioQrCodeSpec;
}

export interface DocumentImageQualityMetrics {
  width: number;
  height: number;
  sharpness_score: number;
  mean_luma: number;
  p95_luma: number;
  glare_ratio: number;
  is_blurry: boolean;
  has_glare: boolean;
  is_too_dark: boolean;
}

type WorkerResponse =
  | { id: number; ok: true; buffer?: ArrayBuffer; text?: string }
  | { id: number; ok: false; error: string };

interface PendingRequest {
  resolve: (value: Uint8Array | string) => void;
  reject: (reason: Error) => void;
}

let pdfWorkerInstance: Worker | null = null;
let computeWorkerInstance: Worker | null = null;
let nextRequestId = 1;
const pendingRequests = new Map<number, PendingRequest>();

const attachWorkerHandlers = (worker: Worker, clearSlot: () => void): Worker => {
  worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
    const res = event.data;
    const entry = pendingRequests.get(res.id);
    if (!entry) return;
    pendingRequests.delete(res.id);
    if (res.ok) {
      if (typeof res.text === 'string') {
        entry.resolve(res.text);
      } else if (res.buffer) {
        entry.resolve(new Uint8Array(res.buffer));
      } else {
        entry.reject(new Error('Empty worker response'));
      }
    } else {
      entry.reject(new Error(res.error));
    }
  };
  worker.onerror = (event) => {
    const err = new Error(event.message || 'WASM worker error');
    for (const [id, entry] of pendingRequests) {
      pendingRequests.delete(id);
      entry.reject(err);
    }
    clearSlot();
  };
  return worker;
};

const getPdfWorker = (): Worker => {
  if (pdfWorkerInstance) return pdfWorkerInstance;
  if (typeof Worker === 'undefined') {
    throw new Error('Web Workers are unavailable in this environment');
  }
  pdfWorkerInstance = attachWorkerHandlers(
    new Worker(new URL('./pdf.worker.ts', import.meta.url), { type: 'module' }),
    () => {
      pdfWorkerInstance = null;
    },
  );
  return pdfWorkerInstance;
};

const getComputeWorker = (): Worker => {
  if (computeWorkerInstance) return computeWorkerInstance;
  if (typeof Worker === 'undefined') {
    throw new Error('Web Workers are unavailable in this environment');
  }
  computeWorkerInstance = attachWorkerHandlers(
    new Worker(new URL('./compute.worker.ts', import.meta.url), { type: 'module' }),
    () => {
      computeWorkerInstance = null;
    },
  );
  return computeWorkerInstance;
};

const toTransferSlice = (view: Uint8Array | Uint8ClampedArray): ArrayBuffer => {
  if (
    view.byteOffset === 0 &&
    view.byteLength === view.buffer.byteLength &&
    !(typeof SharedArrayBuffer !== 'undefined' && view.buffer instanceof SharedArrayBuffer)
  ) {
    return view.buffer as ArrayBuffer;
  }
  return view.buffer.slice(view.byteOffset, view.byteOffset + view.byteLength) as ArrayBuffer;
};

/** Test hook — terminates any live workers and clears pending requests. */
export const resetPdfClientForTests = (): void => {
  if (pdfWorkerInstance) {
    pdfWorkerInstance.terminate();
    pdfWorkerInstance = null;
  }
  if (computeWorkerInstance) {
    computeWorkerInstance.terminate();
    computeWorkerInstance = null;
  }
  pendingRequests.clear();
  nextRequestId = 1;
};

/**
 * Generates a subsetted multi-page PDF report off the main thread via krilla WASM.
 */
export const renderTableReportPdf = (
  spec: PdfTableReportSpec,
  locale: LocaleCode = getActiveLocale(),
): Promise<Uint8Array> => {
  const worker = getPdfWorker();
  const id = nextRequestId++;
  const specJson = JSON.stringify(spec);

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage({
      id,
      kind: 'table-report',
      specJson,
      locale,
    });
  });
};

/**
 * Generates an ERP folio, invoice, receipt, or customer ledger statement PDF off the main thread via krilla WASM.
 */
export const renderFolioPdf = (
  spec: PdfFolioSpec,
  locale: LocaleCode = getActiveLocale(),
): Promise<Uint8Array> => {
  const worker = getPdfWorker();
  const id = nextRequestId++;
  const specJson = JSON.stringify(spec);

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage({
      id,
      kind: 'folio-pdf',
      specJson,
      locale,
    });
  });
};

/**
 * Generates formula-safe RFC-4180 CSV bytes inside the lean core compute Web Worker.
 */
export const renderSafeCsvBytesInWorker = (
  rowsJson: string,
  includeBom: boolean,
): Promise<Uint8Array> => {
  const worker = getComputeWorker();
  const id = nextRequestId++;

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage({
      id,
      kind: 'csv-export',
      rowsJson,
      includeBom,
    });
  });
};

/**
 * Strips identifying EXIF/XMP/COM metadata segments from JPEG, PNG, or WebP buffers inside the lean compute Web Worker.
 */
export const stripImageMetadataInWorker = (imageBytes: Uint8Array): Promise<Uint8Array> => {
  const worker = getComputeWorker();
  const id = nextRequestId++;
  const transferable = toTransferSlice(imageBytes);

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage(
      {
        id,
        kind: 'strip-image-metadata',
        imageBytes: transferable,
      },
      [transferable],
    );
  });
};

/**
 * Strips EXIF/GPS/COM metadata segments from a JPEG buffer inside the lean compute Web Worker.
 */
export const stripJpegExifInWorker = (jpegBytes: Uint8Array): Promise<Uint8Array> =>
  stripImageMetadataInWorker(jpegBytes);

/**
 * Computes sharpness, flash-glare, and underexposure metrics from RGBA pixels inside the lean compute Worker.
 */
export const analyzeImageQualityInWorker = (
  rgba: Uint8ClampedArray | Uint8Array,
  width: number,
  height: number,
): Promise<DocumentImageQualityMetrics> => {
  const worker = getComputeWorker();
  const id = nextRequestId++;
  const transferable = toTransferSlice(rgba);

  return new Promise<DocumentImageQualityMetrics>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(JSON.parse(val as string) as DocumentImageQualityMetrics),
      reject,
    });
    worker.postMessage(
      {
        id,
        kind: 'analyze-image-quality',
        rgbaBuffer: transferable,
        width,
        height,
      },
      [transferable],
    );
  });
};

/**
 * Inspects an uploaded backup file header inside the lean compute Web Worker.
 */
export const inspectBackupHeaderInWorker = (fileBytes: Uint8Array): Promise<unknown> => {
  const worker = getComputeWorker();
  const id = nextRequestId++;
  const transferable = toTransferSlice(fileBytes);

  return new Promise<unknown>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(JSON.parse(val as string)),
      reject,
    });
    worker.postMessage(
      {
        id,
        kind: 'inspect-backup-header',
        fileBytes: transferable,
      },
      [transferable],
    );
  });
};

/**
 * Wraps an uploaded raster image (JPEG, PNG, WebP, GIF) in an A4 PDF off the main thread.
 */
export const renderImagePdf = (
  imageBuffer: ArrayBuffer,
  mimeType: string,
): Promise<Uint8Array> => {
  const worker = getPdfWorker();
  const id = nextRequestId++;
  const transferable = imageBuffer.slice(0);

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage(
      {
        id,
        kind: 'image-pdf',
        imageBytes: transferable,
        mimeType,
      },
      [transferable],
    );
  });
};

/**
 * Opens an ephemeral hidden iframe over a PDF Blob URL and triggers native print dialog,
 * cleaning up after printing. Returns `false` in headless/jsdom environments where iframe printing is unavailable.
 */
export const printPdfBytesViaIframe = (
  pdfBytes: Uint8Array,
  filename = 'document.pdf',
): Promise<boolean> => {
  if (
    typeof document === 'undefined' ||
    typeof URL === 'undefined' ||
    typeof URL.createObjectURL !== 'function'
  ) {
    return Promise.resolve(false);
  }
  const copy = new Uint8Array(pdfBytes.byteLength);
  copy.set(pdfBytes);
  const blob = new Blob([copy], { type: 'application/pdf' });
  const url = URL.createObjectURL(blob);
  const iframe = document.createElement('iframe');
  iframe.style.position = 'fixed';
  iframe.style.right = '0';
  iframe.style.bottom = '0';
  iframe.style.width = '0';
  iframe.style.height = '0';
  iframe.style.border = '0';
  iframe.setAttribute('aria-hidden', 'true');
  iframe.title = filename;

  return new Promise<boolean>((resolve) => {
    let cleaned = false;
    const cleanup = () => {
      if (cleaned) return;
      cleaned = true;
      iframe.remove();
      URL.revokeObjectURL(url);
    };
    const timer = setTimeout(() => {
      cleanup();
      resolve(false);
    }, 3000);

    iframe.onload = () => {
      clearTimeout(timer);
      try {
        const win = iframe.contentWindow;
        if (!win || typeof win.print !== 'function') {
          cleanup();
          resolve(false);
          return;
        }
        win.focus();
        win.print();
        setTimeout(cleanup, 1000);
        resolve(true);
      } catch {
        cleanup();
        resolve(false);
      }
    };
    iframe.src = url;
    document.body.appendChild(iframe);
  });
};

/**
 * Creates a PDF Blob from bytes and triggers a browser file download.
 */
export const downloadPdfBlob = (pdfBytes: Uint8Array, filename: string): Blob => {
  const copy = new Uint8Array(pdfBytes.byteLength);
  copy.set(pdfBytes);
  const blob = new Blob([copy], { type: 'application/pdf' });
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
