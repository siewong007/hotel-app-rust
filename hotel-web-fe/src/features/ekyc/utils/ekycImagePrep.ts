import {
  analyze_document_image_metrics_json,
  assess_luma_sharpness,
  strip_image_metadata,
  strip_jpeg_exif,
} from '../../../wasm/core-pkg/hotel_erp_core_wasm';
import {
  initErpWasmSync,
  isErpWasmReady,
  preloadErpWasm,
  resetErpWasmForTests,
} from '../../../wasm/erpWasmRuntime';
import {
  analyzeImageQualityInWorker,
  stripImageMetadataInWorker,
  type DocumentImageQualityMetrics,
} from '../../../wasm/pdfClient';
import { assessDocumentSobelFramingFast } from '../../../wasm/erpToolsClient';

export const MAX_EKYC_DIMENSION = 2048;
export const MAX_EKYC_UPLOAD_BYTES = 4.5 * 1024 * 1024;
export const BLUR_SHARPNESS_THRESHOLD = 60.0;
const QUALITY_PROBE_MAX_EDGE = 320;

export interface PreparedEkycImage {
  file: File;
  previewUrl: string;
  sharpnessScore: number | null;
  sobelFramingScore?: number | null;
  meanLuma: number | null;
  glareRatio: number | null;
  isBlurry: boolean;
  hasGlare: boolean;
  isTooDark: boolean;
  exifStripped: boolean;
  resized: boolean;
}

export function preloadEkycWasm(): Promise<boolean> {
  return preloadErpWasm();
}

export function initEkycWasmSync(bytes: BufferSource): void {
  initErpWasmSync(bytes);
}

export function resetEkycWasmForTests(): void {
  resetErpWasmForTests();
}

export function stripJpegExifBytes(bytes: Uint8Array): Uint8Array | null {
  if (!isErpWasmReady()) return null;
  try {
    return strip_jpeg_exif(bytes);
  } catch {
    return null;
  }
}

export function stripImageMetadataBytes(bytes: Uint8Array): Uint8Array | null {
  if (!isErpWasmReady()) return null;
  try {
    return strip_image_metadata(bytes);
  } catch {
    return null;
  }
}

export function assessLumaSharpnessScore(
  luma: Uint8Array,
  width: number,
  height: number,
): number | null {
  if (!isErpWasmReady()) return null;
  try {
    return assess_luma_sharpness(luma, width, height);
  } catch {
    return null;
  }
}

export function analyzeDocumentRgbaMetrics(
  rgba: Uint8ClampedArray | Uint8Array,
  width: number,
  height: number,
): DocumentImageQualityMetrics | null {
  if (!isErpWasmReady()) return null;
  try {
    const view =
      rgba instanceof Uint8Array
        ? rgba
        : new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength);
    return JSON.parse(
      analyze_document_image_metrics_json(view, width, height),
    ) as DocumentImageQualityMetrics;
  } catch {
    return null;
  }
}

function isMetadataStrippableImage(file: File, bytes?: Uint8Array): boolean {
  const mime = file.type.toLowerCase();
  if (
    mime === 'image/jpeg' ||
    mime === 'image/jpg' ||
    mime === 'image/png' ||
    mime === 'image/webp'
  ) {
    return true;
  }
  if (/\.(jpe?g|png|webp)$/i.test(file.name)) return true;
  if (!bytes || bytes.length < 12) {
    return Boolean(bytes && bytes.length >= 2 && bytes[0] === 0xff && bytes[1] === 0xd8);
  }
  const isJpeg = bytes[0] === 0xff && bytes[1] === 0xd8;
  const isPng =
    bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47;
  const isWebp =
    bytes[0] === 0x52 &&
    bytes[1] === 0x49 &&
    bytes[2] === 0x46 &&
    bytes[3] === 0x46 &&
    bytes[8] === 0x57 &&
    bytes[9] === 0x45 &&
    bytes[10] === 0x42 &&
    bytes[11] === 0x50;
  return isJpeg || isPng || isWebp;
}

type RenderCanvas = OffscreenCanvas | HTMLCanvasElement;

function createScratchCanvas(width: number, height: number): RenderCanvas | null {
  if (typeof OffscreenCanvas !== 'undefined') {
    return new OffscreenCanvas(width, height);
  }
  if (typeof document !== 'undefined') {
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    return canvas;
  }
  return null;
}

async function encodeCanvasAsJpeg(canvas: RenderCanvas, quality: number): Promise<Blob | null> {
  if ('convertToBlob' in canvas && typeof canvas.convertToBlob === 'function') {
    return canvas.convertToBlob({ type: 'image/jpeg', quality });
  }
  if (typeof HTMLCanvasElement !== 'undefined' && canvas instanceof HTMLCanvasElement) {
    return new Promise<Blob | null>((resolve) => {
      canvas.toBlob((blob) => resolve(blob), 'image/jpeg', quality);
    });
  }
  return null;
}

async function measureImageMetrics(
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
): Promise<DocumentImageQualityMetrics | null> {
  if (typeof Worker !== 'undefined') {
    try {
      return await analyzeImageQualityInWorker(rgba, width, height);
    } catch {
      // Fallback to main-thread WASM below when workers fail in constrained contexts.
    }
  }
  await preloadEkycWasm();
  return analyzeDocumentRgbaMetrics(rgba, width, height);
}

async function stripImageMetadataAsync(rawBytes: Uint8Array): Promise<Uint8Array | null> {
  if (typeof Worker !== 'undefined') {
    try {
      return await stripImageMetadataInWorker(rawBytes);
    } catch {
      // Fallback to main-thread WASM below.
    }
  }
  await preloadEkycWasm();
  return stripImageMetadataBytes(rawBytes);
}

async function analyzeAndMaybeResizeBitmap(
  file: File,
  maxDimension: number,
  maxUploadBytes: number,
  measureQuality: boolean,
): Promise<{
  file: File;
  metrics: DocumentImageQualityMetrics | null;
  sobelFramingScore: number | null;
  resized: boolean;
}> {
  if (typeof createImageBitmap !== 'function') {
    return { file, metrics: null, sobelFramingScore: null, resized: false };
  }

  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    return { file, metrics: null, sobelFramingScore: null, resized: false };
  }

  try {
    const srcW = bitmap.width;
    const srcH = bitmap.height;
    if (srcW < 3 || srcH < 3) {
      return { file, metrics: null, sobelFramingScore: null, resized: false };
    }

    let metrics: DocumentImageQualityMetrics | null = null;
    let sobelFramingScore: number | null = null;
    if (measureQuality) {
      const probeScale = Math.min(1, QUALITY_PROBE_MAX_EDGE / Math.max(srcW, srcH));
      const probeW = Math.max(3, Math.round(srcW * probeScale));
      const probeH = Math.max(3, Math.round(srcH * probeScale));
      const probeCanvas = createScratchCanvas(probeW, probeH);
      const probeCtx = probeCanvas?.getContext('2d') as
        | OffscreenCanvasRenderingContext2D
        | CanvasRenderingContext2D
        | null;
      if (probeCtx) {
        probeCtx.drawImage(bitmap, 0, 0, probeW, probeH);
        const { data } = probeCtx.getImageData(0, 0, probeW, probeH);
        metrics = await measureImageMetrics(data, probeW, probeH);
        sobelFramingScore = assessDocumentSobelFramingFast(data, probeW, probeH);
      }
    }

    const needsResize =
      srcW > maxDimension || srcH > maxDimension || file.size > maxUploadBytes;
    if (!needsResize) {
      return { file, metrics, sobelFramingScore, resized: false };
    }

    const scale = Math.min(1, maxDimension / Math.max(srcW, srcH));
    const targetW = Math.max(1, Math.round(srcW * scale));
    const targetH = Math.max(1, Math.round(srcH * scale));
    const outCanvas = createScratchCanvas(targetW, targetH);
    const outCtx = outCanvas?.getContext('2d') as
      | OffscreenCanvasRenderingContext2D
      | CanvasRenderingContext2D
      | null;
    if (!outCanvas || !outCtx) {
      return { file, metrics, sobelFramingScore, resized: false };
    }

    outCtx.drawImage(bitmap, 0, 0, targetW, targetH);
    const blob = await encodeCanvasAsJpeg(outCanvas, 0.88);
    if (!blob) {
      return { file, metrics, sobelFramingScore, resized: false };
    }

    const baseName = file.name.replace(/\.[^/.]+$/, '') || 'document';
    const resizedFile = new File([blob], `${baseName}.jpg`, {
      type: 'image/jpeg',
      lastModified: file.lastModified,
    });
    return { file: resizedFile, metrics, sobelFramingScore, resized: true };
  } finally {
    bitmap.close();
  }
}

export async function prepareEkycImageUpload(file: File): Promise<PreparedEkycImage> {
  const { file: sizedFile, metrics, sobelFramingScore, resized } = await analyzeAndMaybeResizeBitmap(
    file,
    MAX_EKYC_DIMENSION,
    MAX_EKYC_UPLOAD_BYTES,
    true,
  );
  let workingFile = sizedFile;
  let exifStripped = false;

  if (typeof workingFile.arrayBuffer === 'function') {
    const rawBytes = new Uint8Array(await workingFile.arrayBuffer());
    const rawLength = rawBytes.byteLength;
    if (isMetadataStrippableImage(workingFile, rawBytes)) {
      const cleaned = await stripImageMetadataAsync(rawBytes);
      if (cleaned && cleaned.length > 0 && cleaned.length < rawLength) {
        const cleanedCopy = cleaned.slice();
        workingFile = new File([cleanedCopy], workingFile.name, {
          type: workingFile.type || 'image/jpeg',
          lastModified: workingFile.lastModified,
        });
        exifStripped = true;
      }
    }
  }

  const previewUrl =
    typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function'
      ? URL.createObjectURL(workingFile)
      : '';

  const sharpnessScore = metrics ? metrics.sharpness_score : null;

  return {
    file: workingFile,
    previewUrl,
    sharpnessScore,
    sobelFramingScore,
    meanLuma: metrics ? metrics.mean_luma : null,
    glareRatio: metrics ? metrics.glare_ratio : null,
    isBlurry: metrics
      ? metrics.is_blurry
      : sharpnessScore !== null && sharpnessScore < BLUR_SHARPNESS_THRESHOLD,
    hasGlare: metrics?.has_glare ?? false,
    isTooDark: metrics?.is_too_dark ?? false,
    exifStripped,
    resized,
  };
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

/**
 * Prepares a compact EXIF-stripped base64 data URL (e.g. for staff/guest profile avatars)
 * without using main-thread FileReader blocking or retaining camera GPS/EXIF segments.
 */
export async function prepareCompactDataUrlImage(
  file: File,
  maxDimension = 512,
): Promise<string> {
  const { file: sizedFile } = await analyzeAndMaybeResizeBitmap(
    file,
    maxDimension,
    512 * 1024,
    false,
  );
  let rawBytes = new Uint8Array(await sizedFile.arrayBuffer());
  if (isMetadataStrippableImage(sizedFile, rawBytes)) {
    const cleaned = await stripImageMetadataAsync(rawBytes);
    if (cleaned && cleaned.length > 0) {
      rawBytes = cleaned.slice();
    }
  }
  const mime =
    sizedFile.type ||
    (rawBytes.length >= 2 && rawBytes[0] === 0xff && rawBytes[1] === 0xd8
      ? 'image/jpeg'
      : 'image/png');
  return `data:${mime};base64,${bytesToBase64(rawBytes)}`;
}
