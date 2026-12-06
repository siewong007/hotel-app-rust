/* tslint:disable */
/* eslint-disable */

export function compute_instanced_world_sphere(local_sphere: Float32Array | number[], world_mat: Float32Array | number[], instance_matrices: Float32Array | number[], instance_count: number): Float32Array;

export function decode_and_pack_spz_v2(raw: Uint8Array | number[]): Float32Array;

export function decode_and_pack_spz_v2_into_scratch(raw: Uint8Array | number[]): number;

export function dequantize_sscn_normals(q: Int8Array | number[]): Float32Array;

export function dequantize_sscn_positions(q: Uint16Array | number[], min_xyz: Float32Array | number[], max_xyz: Float32Array | number[]): Float32Array;

export function dequantize_sscn_uvs(q: Uint16Array | number[], min_uv: Float32Array | number[], max_uv: Float32Array | number[]): Float32Array;

export function pack_sscn_webgpu_instances(matrices: Float32Array | number[], colors: Uint8Array | number[], ao_sun: Uint8Array | number[], instance_count: number): Uint8Array;

export function pack_sscn_webgpu_instances_into_scratch(matrices: Float32Array | number[], colors: Uint8Array | number[], ao_sun: Uint8Array | number[], instance_count: number): number;

export function pack_sscn_webgpu_vertices(positions: Uint16Array | number[], normals: Int8Array | number[], uvs: Uint16Array | number[], color_ao: Uint8Array | number[], sun_vis: Uint8Array | number[], car_kind: Uint8Array | number[], vertex_count: number): Uint8Array;

export function pack_sscn_webgpu_vertices_into_scratch(positions: Uint16Array | number[], normals: Int8Array | number[], uvs: Uint16Array | number[], color_ao: Uint8Array | number[], sun_vis: Uint8Array | number[], car_kind: Uint8Array | number[], vertex_count: number): number;

export function salim_scratch_f32_ptr(): number;

export function salim_scratch_ptr(): number;

export function split_sscn_color_ao_sun(color_ao: Uint8Array | number[], sun_vis: Uint8Array | number[], vertex_count: number, needs_vertex_colors: boolean): Uint8Array;

export function spz_v2_point_count(raw: Uint8Array | number[]): number;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly compute_instanced_world_sphere: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly decode_and_pack_spz_v2: (a: number, b: number) => [number, number, number, number];
    readonly decode_and_pack_spz_v2_into_scratch: (a: number, b: number) => [number, number, number];
    readonly dequantize_sscn_normals: (a: number, b: number) => [number, number];
    readonly dequantize_sscn_positions: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly dequantize_sscn_uvs: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly pack_sscn_webgpu_instances: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly pack_sscn_webgpu_instances_into_scratch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number];
    readonly pack_sscn_webgpu_vertices: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number, number];
    readonly pack_sscn_webgpu_vertices_into_scratch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number];
    readonly salim_scratch_f32_ptr: () => number;
    readonly salim_scratch_ptr: () => number;
    readonly split_sscn_color_ao_sun: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly spz_v2_point_count: (a: number, b: number) => [number, number, number];
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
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
