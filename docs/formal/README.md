# Formal Verification & Invariant Enforcement

This directory collects the formal safety models, bounded verification proofs,
and CI invariant enforcement covering the core hotel ERP financial, inventory,
WASM linear-memory, and authorization invariants.

## 1. TLA+ Concurrency Models

| Model | Target Invariant | What It Proves |
|---|---|---|
| [PayPalSettlement.tla](PayPalSettlement.tla) ([cfg](PayPalSettlement.cfg)) | PayPal dual-confirmation & group retry safety | Advisory settlement locks prevent concurrent sync capture / webhook / refund / void races (`AtMostOnceCredit`, `NoDoubleRefund`, `NetPaidNonNegative`), while allowing retry from `'processing'` after upstream timeouts (`processed_at` 60s capture-lock expiry). |
| [InventorySerialization.tla](InventorySerialization.tla) ([cfg](InventorySerialization.cfg)) | Concurrent room-type & physical allocation ordering | Ascending `room_type_lock_order` prevents lock cycles across multi-room online group bookings while preserving the walk-in hold ceiling (`OnlineRespectsWalkInHold`). |

Run TLC with the standard TLA+ toolbox CLI:

```bash
java -cp tla2tools.jar tlc2.TLC -config docs/formal/PayPalSettlement.cfg docs/formal/PayPalSettlement.tla
java -cp tla2tools.jar tlc2.TLC -config docs/formal/InventorySerialization.cfg docs/formal/InventorySerialization.tla
```

## 2. Kani Bounded Model-Checking Harnesses (`#[cfg(kani)]`)

Bounded `#[kani::proof]` harnesses compile alongside normal crates (gated on
`cfg(kani)`, checked cleanly by `cargo clippy` via `check-cfg = ['cfg(kani)']`):

- `prove_prorate_fixed_discount_conservation` and `prove_room_type_lock_order_strictly_ascending` in [`allocation.rs`](../../hotel-app-be/src/modules/booking_groups/allocation.rs)
- `prove_resplit_capped_percentage_never_exceeds_cap` in [`voucher_resplit.rs`](../../hotel-app-be/src/modules/booking_groups/voucher_resplit.rs)
- `prove_vertex_and_instance_packers_never_overflow` in [`sscn.rs`](../../hotel-wasm/crates/salim-splat-wasm/src/sscn.rs)
- `prove_ktx2_level_cap_rejects_oversized_uncompressed_sum` in [`salim-ktx2-zstd-wasm`](../../hotel-wasm/crates/salim-ktx2-zstd-wasm/src/lib.rs)

## 3. WASM Linear-Memory Borrow Isolation (TypeScript + Runtime Guards)

All zero-copy WASM scratch views in `salim-inn` require synchronous borrow-scoped
callbacks constrained at compile time (`SyncOnly<T> = T extends PromiseLike<unknown> ? never : T`)
and guarded against nested re-entrant borrows and thenable escapes at runtime:

- [`spzWasm.ts`](../../hotel-web-fe/salim-inn/src/engine/splat/spzWasm.ts) (`withSpzV2Scratch`)
- [`ktx2ZstdWasm.ts`](../../hotel-web-fe/salim-inn/src/engine/webgpu/ktx2ZstdWasm.ts) (`withKtx2ScratchMips`)
- [`sscnWasm.ts`](../../hotel-web-fe/salim-inn/src/cooked/sscnWasm.ts) (`withWebGpuVerticesScratch`, `withWebGpuInstancesScratch`)

## 4. Automated CI Route & gRPC Authorization Matrix

[`route_auth_matrix.rs`](../../hotel-app-be/tests/route_auth_matrix.rs) runs without
a database in `cargo test --test route_auth_matrix` and verifies every merged REST
route in `src/modules/*/routes.rs` and all 96 Tonic RPC methods across 8 services in `src/grpc/*.rs`
either enforce an explicit auth/permission/webhook guard or appear in the
explicitly audited allowlist.
