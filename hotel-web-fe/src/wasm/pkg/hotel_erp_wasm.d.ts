/* tslint:disable */
/* eslint-disable */

export class HelpSearchIndex {
    free(): void;
    [Symbol.dispose](): void;
    constructor(docs_json: string);
    search_json(query_json: string): string;
}

export function aggregate_customer_ledgers_json(input_json: string): string;

export function allocate_company_payment_json(input_json: string): string;

export function analyze_document_image_metrics_json(rgba: Uint8Array | number[], width: number, height: number): string;

export function assess_luma_sharpness(luma: Uint8Array | number[], width: number, height: number): number;

export function build_safe_csv_bytes(rows_json: string, include_bom: boolean): Uint8Array;

export function calculate_charges_json(input_json: string): string;

export function calculate_promotion_pricing_json(input_json: string): string;

export function calculate_stay_quote_json(input_json: string): string;

export function has_pdf_font(name: string): boolean;

export function layout_reservation_timeline_json(input_json: string): string;

export function project_bulk_inventory_json(input_json: string): string;

export function register_pdf_font(name: string, bytes: Uint8Array | number[]): void;

export function render_folio_pdf(spec_json: string, regular_font: Uint8Array | number[], bold_font?: Uint8Array | number[] | null): Uint8Array;

export function render_folio_pdf_cached(spec_json: string, regular_key: string, bold_key?: string | null): Uint8Array;

export function render_image_pdf(image_bytes: Uint8Array | number[], mime_type: string): Uint8Array;

export function render_table_report_pdf(spec_json: string, regular_font: Uint8Array | number[], bold_font?: Uint8Array | number[] | null): Uint8Array;

export function render_table_report_pdf_cached(spec_json: string, regular_key: string, bold_key?: string | null): Uint8Array;

export function search_help_documents_json(docs_json: string, query_json: string): string;

export function strip_jpeg_exif(bytes: Uint8Array | number[]): Uint8Array;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_helpsearchindex_free: (a: number, b: number) => void;
    readonly aggregate_customer_ledgers_json: (a: number, b: number) => [number, number, number, number];
    readonly allocate_company_payment_json: (a: number, b: number) => [number, number, number, number];
    readonly analyze_document_image_metrics_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly assess_luma_sharpness: (a: number, b: number, c: number, d: number) => number;
    readonly build_safe_csv_bytes: (a: number, b: number, c: number) => [number, number, number, number];
    readonly calculate_charges_json: (a: number, b: number) => [number, number, number, number];
    readonly calculate_promotion_pricing_json: (a: number, b: number) => [number, number, number, number];
    readonly calculate_stay_quote_json: (a: number, b: number) => [number, number, number, number];
    readonly has_pdf_font: (a: number, b: number) => number;
    readonly helpsearchindex_new: (a: number, b: number) => [number, number, number];
    readonly helpsearchindex_search_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly layout_reservation_timeline_json: (a: number, b: number) => [number, number, number, number];
    readonly project_bulk_inventory_json: (a: number, b: number) => [number, number, number, number];
    readonly register_pdf_font: (a: number, b: number, c: number, d: number) => [number, number];
    readonly render_folio_pdf: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_folio_pdf_cached: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_image_pdf: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly render_table_report_pdf: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly render_table_report_pdf_cached: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly search_help_documents_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly strip_jpeg_exif: (a: number, b: number) => [number, number];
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
