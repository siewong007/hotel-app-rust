#!/usr/bin/env bash
#
# Assert the committed wasm-pack JS/WASM bindings under hotel-web-fe match
# expected build artifacts and exported symbols, and that jspdf remains removed.
#
# Usage: scripts/check-wasm-mirror.sh   (exit 1 on any problem)

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ERP_CORE_DIR="$ROOT/hotel-web-fe/src/wasm/core-pkg"
ERP_DIR="$ROOT/hotel-web-fe/src/wasm/pkg"
SPLAT_DIR="$ROOT/hotel-web-fe/salim-inn/src/wasm/pkg"
KTX2_DIR="$ROOT/hotel-web-fe/salim-inn/src/wasm/ktx2-pkg"
FE_PKG="$ROOT/hotel-web-fe/package.json"

failures=0
fail() {
  printf 'WASM-MIRROR: %s\n' "$1" >&2
  failures=$((failures + 1))
}

required_files=(
  "$ERP_CORE_DIR/hotel_erp_core_wasm_bg.wasm"
  "$ERP_CORE_DIR/hotel_erp_core_wasm.js"
  "$ERP_CORE_DIR/hotel_erp_core_wasm.d.ts"
  "$ERP_DIR/hotel_erp_wasm_bg.wasm"
  "$ERP_DIR/hotel_erp_wasm.js"
  "$ERP_DIR/hotel_erp_wasm.d.ts"
  "$SPLAT_DIR/salim_splat_wasm_bg.wasm"
  "$SPLAT_DIR/salim_splat_wasm.js"
  "$SPLAT_DIR/salim_splat_wasm.d.ts"
  "$KTX2_DIR/salim_ktx2_zstd_wasm_bg.wasm"
  "$KTX2_DIR/salim_ktx2_zstd_wasm.js"
  "$KTX2_DIR/salim_ktx2_zstd_wasm.d.ts"
)

for f in "${required_files[@]}"; do
  if [ ! -s "$f" ]; then
    fail "missing or empty generated artifact: ${f#"$ROOT/"}"
  fi
done

erp_core_dts="$ERP_CORE_DIR/hotel_erp_core_wasm.d.ts"
if [ -f "$erp_core_dts" ]; then
  for sym in \
    calculate_charges_json \
    calculate_promotion_pricing_json \
    calculate_stay_quote_json \
    project_bulk_inventory_json \
    aggregate_customer_ledgers_json \
    allocate_company_payment_json \
    layout_reservation_timeline_json \
    build_safe_csv_bytes \
    strip_jpeg_exif \
    assess_luma_sharpness \
    analyze_document_image_metrics_json \
    search_help_documents_json; do
    if ! grep -q "export function ${sym}(" "$erp_core_dts"; then
      fail "hotel_erp_core_wasm.d.ts missing export: $sym"
    fi
  done
  if ! grep -q "export class HelpSearchIndex" "$erp_core_dts"; then
    fail "hotel_erp_core_wasm.d.ts missing export class: HelpSearchIndex"
  fi
fi

erp_dts="$ERP_DIR/hotel_erp_wasm.d.ts"
if [ -f "$erp_dts" ]; then
  for sym in \
    register_pdf_font \
    has_pdf_font \
    render_table_report_pdf_cached \
    render_table_report_pdf \
    render_folio_pdf_cached \
    render_folio_pdf \
    render_image_pdf; do
    if ! grep -q "export function ${sym}(" "$erp_dts"; then
      fail "hotel_erp_wasm.d.ts missing export: $sym"
    fi
  done
fi

splat_dts="$SPLAT_DIR/salim_splat_wasm.d.ts"
if [ -f "$splat_dts" ]; then
  for sym in \
    salim_scratch_ptr \
    decode_and_pack_spz_v2 \
    spz_v2_point_count \
    pack_sscn_webgpu_vertices \
    pack_sscn_webgpu_vertices_into_scratch \
    pack_sscn_webgpu_instances \
    pack_sscn_webgpu_instances_into_scratch \
    compute_instanced_world_sphere \
    dequantize_sscn_positions \
    dequantize_sscn_normals \
    dequantize_sscn_uvs \
    split_sscn_color_ao_sun; do
    if ! grep -q "export function ${sym}(" "$splat_dts"; then
      fail "salim_splat_wasm.d.ts missing export: $sym"
    fi
  done
fi

ktx2_dts="$KTX2_DIR/salim_ktx2_zstd_wasm.d.ts"
if [ -f "$ktx2_dts" ]; then
  if ! grep -q "export function decompress_zstd_mip(" "$ktx2_dts"; then
    fail "salim_ktx2_zstd_wasm.d.ts missing export: decompress_zstd_mip"
  fi
fi

if grep -Eq '"jspdf(-autotable)?"[[:space:]]*:' "$FE_PKG"; then
  fail "hotel-web-fe/package.json must not depend on jspdf / jspdf-autotable"
fi

if [ "$failures" -ne 0 ]; then
  cat >&2 <<'REMEDY'

WASM bindings are missing, stale, or jspdf was reintroduced.
Fix: run `./scripts/build-wasm.sh` (or `make wasm-build`) and commit the
updated bindings under hotel-web-fe/src/wasm/{core-pkg,pkg}/ and
hotel-web-fe/salim-inn/src/wasm/{pkg,ktx2-pkg}/.
REMEDY
  exit 1
fi

printf 'wasm mirror OK (12 artifacts present across 4 crates, all exported symbols verified, jspdf absent)\n'
