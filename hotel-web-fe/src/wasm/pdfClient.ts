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

let workerInstance: Worker | null = null;
let nextRequestId = 1;
const pendingRequests = new Map<number, PendingRequest>();

const getWorker = (): Worker => {
  if (workerInstance) return workerInstance;
  if (typeof Worker === 'undefined') {
    throw new Error('Web Workers are unavailable in this environment');
  }
  const worker = new Worker(new URL('./pdf.worker.ts', import.meta.url), {
    type: 'module',
  });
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
    const err = new Error(event.message || 'PDF worker error');
    for (const [id, entry] of pendingRequests) {
      pendingRequests.delete(id);
      entry.reject(err);
    }
    workerInstance = null;
  };
  workerInstance = worker;
  return worker;
};

/** Test hook — terminates any live worker and clears pending requests. */
export const resetPdfClientForTests = (): void => {
  if (workerInstance) {
    workerInstance.terminate();
    workerInstance = null;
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
  const worker = getWorker();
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
  const worker = getWorker();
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
 * Generates formula-safe RFC-4180 CSV bytes inside the shared WASM Web Worker.
 */
export const renderSafeCsvBytesInWorker = (
  rowsJson: string,
  includeBom: boolean,
): Promise<Uint8Array> => {
  const worker = getWorker();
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
 * Strips EXIF/GPS/COM metadata segments from a JPEG buffer inside the WASM Web Worker.
 */
export const stripJpegExifInWorker = (jpegBytes: Uint8Array): Promise<Uint8Array> => {
  const worker = getWorker();
  const id = nextRequestId++;
  const transferable = jpegBytes.buffer.slice(
    jpegBytes.byteOffset,
    jpegBytes.byteOffset + jpegBytes.byteLength,
  );

  return new Promise<Uint8Array>((resolve, reject) => {
    pendingRequests.set(id, {
      resolve: (val) => resolve(val as Uint8Array),
      reject,
    });
    worker.postMessage(
      {
        id,
        kind: 'strip-jpeg-exif',
        jpegBytes: transferable,
      },
      [transferable],
    );
  });
};

/**
 * Computes sharpness, flash-glare, and underexposure metrics from RGBA pixels inside the WASM Worker.
 */
export const analyzeImageQualityInWorker = (
  rgba: Uint8ClampedArray | Uint8Array,
  width: number,
  height: number,
): Promise<DocumentImageQualityMetrics> => {
  const worker = getWorker();
  const id = nextRequestId++;
  const transferable = rgba.buffer.slice(rgba.byteOffset, rgba.byteOffset + rgba.byteLength);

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
 * Wraps an uploaded raster image (JPEG, PNG, WebP, GIF) in an A4 PDF off the main thread.
 */
export const renderImagePdf = (
  imageBuffer: ArrayBuffer,
  mimeType: string,
): Promise<Uint8Array> => {
  const worker = getWorker();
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
