/* tslint:disable */
/* eslint-disable */

export function has_pdf_font(name: string): boolean;

export function register_pdf_font(name: string, bytes: Uint8Array | number[]): void;

export function render_folio_pdf(spec_json: string, regular_font: Uint8Array | number[], bold_font?: Uint8Array | number[] | null): Uint8Array;

export function render_folio_pdf_cached(spec_json: string, regular_key: string, bold_key?: string | null): Uint8Array;

export function render_image_pdf(image_bytes: Uint8Array | number[], mime_type: string): Uint8Array;

export function render_table_report_pdf(spec_json: string, regular_font: Uint8Array | number[], bold_font?: Uint8Array | number[] | null): Uint8Array;

export function render_table_report_pdf_cached(spec_json: string, regular_key: string, bold_key?: string | null): Uint8Array;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly has_pdf_font: (a: number, b: number) => number;
    readonly register_pdf_font: (a: number, b: number, c: number, d: number) => [number, number];
    readonly render_folio_pdf: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_folio_pdf_cached: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_image_pdf: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly render_table_report_pdf: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_table_report_pdf_cached: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
