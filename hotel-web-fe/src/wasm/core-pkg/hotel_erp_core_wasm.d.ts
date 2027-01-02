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

export function assess_document_sobel_framing(rgba: Uint8Array | number[], width: number, height: number): number;

export function assess_luma_sharpness(luma: Uint8Array | number[], width: number, height: number): number;

export function build_safe_csv_bytes(rows_json: string, include_bom: boolean): Uint8Array;

export function calculate_charges_json(input_json: string): string;

export function calculate_effective_tax_json(input_json: string): string;

export function calculate_promotion_pricing_json(input_json: string): string;

export function calculate_stay_quote_json(input_json: string): string;

export function diff_lines_json(before: string, after: string): string;

export function extract_template_variables_json(input_json: string): string;

export function inspect_backup_header_json(bytes: Uint8Array | number[]): string;

export function layout_reservation_timeline_json(input_json: string): string;

export function project_bulk_inventory_json(input_json: string): string;

export function project_bulk_rates_json(input_json: string): string;

export function read_jpeg_exif_orientation(bytes: Uint8Array | number[]): number;

export function render_qr_svg_path(payload: string, ecl: string): string;

export function search_help_documents_json(docs_json: string, query_json: string): string;

export function simulate_channel_pricing_json(input_json: string): string;

export function strip_image_metadata(bytes: Uint8Array | number[]): Uint8Array;

export function strip_jpeg_exif(bytes: Uint8Array | number[]): Uint8Array;

export function sum_money_json(input_json: string): string;

export function validate_mrz_json(lines_json: string): string;

export function validate_mykad_json(nric: string, reference_year?: number | null): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_helpsearchindex_free: (a: number, b: number) => void;
    readonly aggregate_customer_ledgers_json: (a: number, b: number) => [number, number, number, number];
    readonly allocate_company_payment_json: (a: number, b: number) => [number, number, number, number];
    readonly analyze_document_image_metrics_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly assess_document_sobel_framing: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly assess_luma_sharpness: (a: number, b: number, c: number, d: number) => number;
    readonly build_safe_csv_bytes: (a: number, b: number, c: number) => [number, number, number, number];
    readonly calculate_charges_json: (a: number, b: number) => [number, number, number, number];
    readonly calculate_effective_tax_json: (a: number, b: number) => [number, number, number, number];
    readonly calculate_promotion_pricing_json: (a: number, b: number) => [number, number, number, number];
    readonly calculate_stay_quote_json: (a: number, b: number) => [number, number, number, number];
    readonly diff_lines_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly extract_template_variables_json: (a: number, b: number) => [number, number, number, number];
    readonly helpsearchindex_new: (a: number, b: number) => [number, number, number];
    readonly helpsearchindex_search_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly inspect_backup_header_json: (a: number, b: number) => [number, number, number, number];
    readonly layout_reservation_timeline_json: (a: number, b: number) => [number, number, number, number];
    readonly project_bulk_inventory_json: (a: number, b: number) => [number, number, number, number];
    readonly project_bulk_rates_json: (a: number, b: number) => [number, number, number, number];
    readonly read_jpeg_exif_orientation: (a: number, b: number) => number;
    readonly render_qr_svg_path: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly search_help_documents_json: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly simulate_channel_pricing_json: (a: number, b: number) => [number, number, number, number];
    readonly strip_image_metadata: (a: number, b: number) => [number, number];
    readonly strip_jpeg_exif: (a: number, b: number) => [number, number];
    readonly sum_money_json: (a: number, b: number) => [number, number, number, number];
    readonly validate_mrz_json: (a: number, b: number) => [number, number, number, number];
    readonly validate_mykad_json: (a: number, b: number, c: number) => [number, number, number, number];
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
