/* tslint:disable */
/* eslint-disable */
export const memory: WebAssembly.Memory;
export const compute_instanced_world_sphere: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
export const decode_and_pack_spz_v2: (a: number, b: number) => [number, number, number, number];
export const decode_and_pack_spz_v2_into_scratch: (a: number, b: number) => [number, number, number];
export const dequantize_sscn_normals: (a: number, b: number) => [number, number];
export const dequantize_sscn_positions: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
export const dequantize_sscn_uvs: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
export const pack_sscn_webgpu_instances: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
export const pack_sscn_webgpu_instances_into_scratch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number];
export const pack_sscn_webgpu_vertices: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number, number];
export const pack_sscn_webgpu_vertices_into_scratch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number, number];
export const salim_scratch_f32_ptr: () => number;
export const salim_scratch_ptr: () => number;
export const split_sscn_color_ao_sun: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
export const spz_v2_point_count: (a: number, b: number) => [number, number, number];
export const __wbindgen_externrefs: WebAssembly.Table;
export const __wbindgen_malloc: (a: number, b: number) => number;
export const __wbindgen_free: (a: number, b: number, c: number) => void;
export const __externref_table_dealloc: (a: number) => void;
export const __wbindgen_start: () => void;
