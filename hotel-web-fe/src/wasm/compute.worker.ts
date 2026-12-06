/// <reference lib="webworker" />

type ErpCoreWasmModule = typeof import('./core-pkg/hotel_erp_core_wasm');

export type ComputeWorkerRequest =
  | {
      id: number;
      kind: 'csv-export';
      rowsJson: string;
      includeBom: boolean;
    }
  | {
      id: number;
      kind: 'strip-jpeg-exif';
      jpegBytes: ArrayBuffer;
    }
  | {
      id: number;
      kind: 'strip-image-metadata';
      imageBytes: ArrayBuffer;
    }
  | {
      id: number;
      kind: 'analyze-image-quality';
      rgbaBuffer: ArrayBuffer;
      width: number;
      height: number;
    }
  | {
      id: number;
      kind: 'inspect-backup-header';
      fileBytes: ArrayBuffer;
    };

let coreReadyPromise: Promise<ErpCoreWasmModule> | null = null;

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

/** Avoids redundant `.slice()` copies when wasm-bindgen already owns a standalone `ArrayBuffer`. */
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

self.onmessage = async (event: MessageEvent<ComputeWorkerRequest>) => {
  const req = event.data;
  try {
    const core = await ensureCoreWasm();

    if (req.kind === 'csv-export') {
      const csvBytes = core.build_safe_csv_bytes(req.rowsJson, req.includeBom);
      const buffer = toTransferableArrayBuffer(csvBytes);
      self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
      return;
    }

    if (req.kind === 'strip-jpeg-exif') {
      const stripped = core.strip_image_metadata(new Uint8Array(req.jpegBytes));
      const buffer = toTransferableArrayBuffer(stripped);
      self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
      return;
    }

    if (req.kind === 'strip-image-metadata') {
      const stripped = core.strip_image_metadata(new Uint8Array(req.imageBytes));
      const buffer = toTransferableArrayBuffer(stripped);
      self.postMessage({ id: req.id, ok: true, buffer }, [buffer]);
      return;
    }

    if (req.kind === 'inspect-backup-header') {
      const text = core.inspect_backup_header_json(new Uint8Array(req.fileBytes));
      self.postMessage({ id: req.id, ok: true, text });
      return;
    }

    const text = core.analyze_document_image_metrics_json(
      new Uint8Array(req.rgbaBuffer),
      req.width,
      req.height,
    );
    self.postMessage({ id: req.id, ok: true, text });
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({ id: req.id, ok: false, error: message });
  }
};
