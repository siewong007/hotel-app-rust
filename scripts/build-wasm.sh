#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM_ROOT="$REPO_ROOT/hotel-wasm"
ERP_CORE_OUT="$REPO_ROOT/hotel-web-fe/src/wasm/core-pkg"
ERP_PDF_OUT="$REPO_ROOT/hotel-web-fe/src/wasm/pkg"
SPLAT_OUT="$REPO_ROOT/hotel-web-fe/salim-inn/src/wasm/pkg"
KTX2_OUT="$REPO_ROOT/hotel-web-fe/salim-inn/src/wasm/ktx2-pkg"

rm -rf "$ERP_CORE_OUT" "$ERP_PDF_OUT" "$SPLAT_OUT" "$KTX2_OUT"
mkdir -p "$ERP_CORE_OUT" "$ERP_PDF_OUT" "$SPLAT_OUT" "$KTX2_OUT"

# Build lean interactive ERP core WASM bundle (pricing, ledger/FIFO, timeline, BM25 search, eKYC, CSV)
wasm-pack build "$WASM_ROOT/crates/hotel-erp-core-wasm" \
  --target web \
  --release \
  --out-dir "$ERP_CORE_OUT" \
  --out-name hotel_erp_core_wasm

# Build PDF-only ERP WASM bundle (krilla, skrifa, qrcodegen) loaded on-demand inside pdf.worker
wasm-pack build "$WASM_ROOT/crates/hotel-erp-wasm" \
  --target web \
  --release \
  --out-dir "$ERP_PDF_OUT" \
  --out-name hotel_erp_wasm

# Build Salim Inn 3DGS SIMD128 decoder bundle separately so landing never loads ERP code
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
wasm-pack build "$WASM_ROOT/crates/salim-splat-wasm" \
  --target web \
  --release \
  --out-dir "$SPLAT_OUT" \
  --out-name salim_splat_wasm

# Build lazy KTX2 Zstd mip decompressor separately so salim_splat_wasm stays < 15 KiB brotli
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
wasm-pack build "$WASM_ROOT/crates/salim-ktx2-zstd-wasm" \
  --target web \
  --release \
  --out-dir "$KTX2_OUT" \
  --out-name salim_ktx2_zstd_wasm

# Ensure generated packages can be committed cleanly (no inner .gitignore or npm package noise)
rm -f "$ERP_CORE_OUT/.gitignore" "$ERP_CORE_OUT/README.md" "$ERP_CORE_OUT/package.json"
rm -f "$ERP_PDF_OUT/.gitignore" "$ERP_PDF_OUT/README.md" "$ERP_PDF_OUT/package.json"
rm -f "$SPLAT_OUT/.gitignore" "$SPLAT_OUT/README.md" "$SPLAT_OUT/package.json"
rm -f "$KTX2_OUT/.gitignore" "$KTX2_OUT/README.md" "$KTX2_OUT/package.json"

ls -lh \
  "$ERP_CORE_OUT/hotel_erp_core_wasm_bg.wasm" \
  "$ERP_PDF_OUT/hotel_erp_wasm_bg.wasm" \
  "$SPLAT_OUT/salim_splat_wasm_bg.wasm" \
  "$KTX2_OUT/salim_ktx2_zstd_wasm_bg.wasm"
