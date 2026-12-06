//! Code generation for the gRPC contract.
//!
//! The protobuf source of truth is the buf-managed module in ../proto (linted
//! and breaking-checked by CI). This crate compiles the mirrored copy under
//! ./proto — a plain duplicate kept in sync by `make proto-mirror-check` /
//! scripts/check-proto-mirror.sh — because the Docker build context is this
//! directory only and cannot reach ../proto. The google.api/google.type
//! imports resolve against the vendored subset in the same tree, and
//! google.protobuf.* well-known types map to prost-types.
//!
//! Requires `protoc` on PATH (CI installs protobuf-compiler).

use std::path::{Path, PathBuf};
use std::process::Command;

fn sanitize_commit(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(12)
        .collect()
}

fn resolve_build_commit() -> String {
    if let Ok(from_env) = std::env::var("APP_COMMIT") {
        let sanitized = sanitize_commit(&from_env);
        if !sanitized.is_empty() {
            return sanitized;
        }
    }

    if let Ok(output) = Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        && output.status.success()
        && let Ok(stdout) = String::from_utf8(output.stdout)
    {
        return sanitize_commit(&stdout);
    }

    String::new()
}

fn emit_build_metadata() {
    println!("cargo:rerun-if-env-changed=APP_COMMIT");
    println!("cargo:rerun-if-env-changed=APP_BUILT_AT");

    let git_head = Path::new("../.git/HEAD");
    if git_head.exists() {
        println!("cargo:rerun-if-changed=../.git/HEAD");
    }

    let commit = resolve_build_commit();
    let built_at = std::env::var("APP_BUILT_AT")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();

    println!("cargo:rustc-env=HOTEL_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=HOTEL_BUILD_TIMESTAMP={built_at}");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    emit_build_metadata();
    let proto_root = "proto";

    // Message types imported by the hotel.* services must be compiled too:
    // google.type.Date/Decimal appear as field types, and field_behavior.proto
    // must be present for the descriptor set used by tonic-reflection.
    let protos = [
        "hotel/common/v1/types.proto",
        "hotel/rooms/v1/room.proto",
        "hotel/rooms/v1/room_service.proto",
        "hotel/rooms/v1/room_type_service.proto",
        "hotel/housekeeping/v1/housekeeping.proto",
        "hotel/housekeeping/v1/housekeeping_service.proto",
        "hotel/housekeeping/v1/maintenance.proto",
        "hotel/housekeeping/v1/maintenance_service.proto",
        "hotel/guests/v1/guest.proto",
        "hotel/guests/v1/guest_service.proto",
        "hotel/ledgers/v1/ledger.proto",
        "hotel/ledgers/v1/ledger_service.proto",
        "hotel/payments/v1/payment.proto",
        "hotel/payments/v1/payment_service.proto",
        "hotel/bookings/v1/booking.proto",
        "hotel/bookings/v1/booking_service.proto",
        "google/type/date.proto",
        "google/type/decimal.proto",
        "google/api/field_behavior.proto",
    ];

    let out_dir = PathBuf::from(std::env::var("OUT_DIR")?);

    tonic_prost_build::configure()
        .build_client(false)
        .build_server(true)
        .build_transport(false)
        .file_descriptor_set_path(out_dir.join("hotel_descriptor.bin"))
        .compile_protos(&protos, &[proto_root])?;

    println!("cargo:rerun-if-changed={proto_root}");
    Ok(())
}
