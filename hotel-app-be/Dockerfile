# Multi-stage Dockerfile for Rust Backend
# Stage 1: Build the application
FROM rust:1.95.0-bookworm AS builder

# Install build dependencies
# protobuf-compiler: build.rs compiles the gRPC contract in ./proto via protoc
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    libpq-dev \
    protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

# Create app directory
WORKDIR /app

# Copy Cargo files first for better layer caching
# build.rs + proto/: the build script runs protoc codegen on first build
COPY Cargo.toml Cargo.lock build.rs ./
COPY proto ./proto

# Create a dummy main.rs and lib.rs to build dependencies
RUN mkdir src && \
    echo "fn main() {}" > src/main.rs && \
    touch src/lib.rs && \
    cargo build --release && \
    rm -rf src

# Copy the actual source code
COPY src ./src
# modules::payments::receipt_pdf loads assets/fonts/ at runtime.
COPY assets ./assets
# core::schema_catalog compiles the patch manifest into the binary with
# include_str!("../../database/postgres/patches/manifest.tsv"), so it must sit
# at the same path relative to src/ — without it the build fails to compile.
COPY database/postgres/patches/manifest.tsv ./database/postgres/patches/manifest.tsv

# Build metadata is injected after the dependency stub layer so release builds
# preserve Cargo dependency caching across commits.
ARG APP_COMMIT=""
ARG APP_BUILT_AT=""
ENV APP_COMMIT=$APP_COMMIT
ENV APP_BUILT_AT=$APP_BUILT_AT

# Opt-in seed binary for staging images ONLY (`--build-arg INCLUDE_SEED_BIN=true`).
# Production keeps this false so demo-seeding binaries never ship to production.
ARG INCLUDE_SEED_BIN=false

# Build the application
# Refresh every source mtime: cargo may otherwise treat copied files as fresh
# and keep the dependency-layer stubs — with the bin linking hotel_app_be, a
# stale stub lib.rs fails with unresolved imports (broke deploy 2026-09-19).
RUN mkdir -p /app/out && \
    find src -type f -exec touch {} + && \
    cargo build --release --bin hotel-app-be && \
    strip target/release/hotel-app-be && \
    cp target/release/hotel-app-be /app/out/hotel-app-be && \
    if [ "$INCLUDE_SEED_BIN" = "true" ]; then \
        cargo build --release --bin seed && \
        strip target/release/seed && \
        cp target/release/seed /app/out/seed; \
    fi

# Stage 2: Create the runtime image
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libpq5 \
    libssl3 \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -m -u 1000 -s /usr/sbin/nologin appuser

# Create app directory
WORKDIR /app

# Copy the binary (and optional staging-only seed binary) and runtime CJK font from builder
COPY --from=builder /app/out/ /app/
COPY --from=builder /app/assets/fonts /app/assets/fonts
RUN chmod 0755 /app/hotel-app-be && \
    if [ -f /app/seed ]; then chmod 0755 /app/seed; fi

# Create writable logs directory owned by appuser
RUN mkdir -p /app/logs && chown appuser:appuser /app/logs

# Switch to non-root user
USER appuser

# Expose the port
EXPOSE 3030

# Health check
HEALTHCHECK --interval=30s --timeout=10s --start-period=40s --retries=3 \
    CMD curl -fsS --max-time 5 http://localhost:3030/health || exit 1

# Run the application
CMD ["/app/hotel-app-be"]
