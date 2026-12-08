# API Reference

The machine-readable route index is [`openapi.json`](openapi.json) —
generated from the router and kept honest by `tests/openapi_drift.rs` (a CI
gate: any route add/remove/update fails CI until regenerated).

Regenerate after changing routes:

```bash
cd hotel-app-be
HOTEL_APP_UPDATE_OPENAPI=1 cargo test --all-features --test openapi_drift
```

The OpenAPI document is a method+path index (507 operations across 424
paths). This page documents the cross-cutting contract every endpoint shares;
for per-endpoint request/response shapes read the handler and model files —
`src/modules/<domain>/handlers.rs` and `src/modules/<domain>/models.rs` are
the source of truth.

## Base URL

- Dev: `http://localhost:3030` (Vite proxies `/api`, `/uploads`, `/health`,
  `/ws`, and `/hotel.` to it)
- All REST application routes live under `/api/*` — including the webhook and
  WebSocket routes. Root-level paths are `/health`, `/ws/status` (a plain
  status probe, not a socket upgrade), public `/uploads`, and the gRPC/Connect
  service paths `/hotel.<package>.<Service>/<Method>` (plus gRPC health and
  reflection services).

## Authentication

| Surface | Mechanism |
|---|---|
| Staff API (`/api/**`) | `Authorization: Bearer <access_token>` — short-lived JWT minted by `POST /api/auth/login` or `POST /api/auth/refresh` |
| Refresh | HttpOnly cookie on `/api/auth/refresh`; atomic rotation with `refresh_token_history` reuse-detection revocation; `Origin` checked on `/api/auth/{refresh,logout,session-hint}` |
| Guest portal (`/api/guest-portal/**`) | Guest bearer session minted by `POST /api/guest-portal/session` (SHA-256 in DB; `Authorization: Bearer` / WS subprotocol); booking access tokens via `X-Booking-Access-Token` header (preferred; required on `claim-account`, SHA-256 at rest) and 48-hour pre-check-in tokens |
| Webhooks (`/api/webhooks/paypal`) | **No bearer** — PayPal signature verification + IP rate limit |
| Public endpoints | `/api/booking/{offers,room-types,quote,reservations,group-quote,group-reservations}` (anonymous single/group booking, IP rate-limited, PDPA consent-gated), `GET /api/settings/public`, `/api/communications/unsubscribe/{token}`, `/api/promotions`, `/api/promotions/{slug}`, auth/guest-portal public routes, `/health` |

Authorization: after auth, route wrappers call
`check_permission("<resource>:<action>")` — e.g. `bookings:read`,
`payments:refund`. `<resource>:manage` implies every action on that resource.
Missing permission → `403`.

TOTP enrollment (`POST /api/auth/2fa/setup` and `/enable`, including the
`/api/profile/2fa/*` aliases) requires the current account `password` in both
request bodies. Missing or incorrect passwords, including accounts without a
password, return `403` before creating or consuming enrollment state. This is
separate from the `401` response for an expired or missing login session. A live
session, setup challenge, or newly generated TOTP code is not sufficient proof
of identity. Passwordless accounts cannot enroll TOTP through these endpoints
until they establish a password through an independently verified recovery flow.

## Error format

Every `ApiError` serializes as `{"error": "<message>", "code": "<snake_case>"}`
plus `"request_id"` inside a request scope (also echoed in the `x-request-id`
response header; non-`ApiError` rejections normalize to `{"error", "request_id"}`):

| Status | Variant | Notes |
|---|---|---|
| 400 | BadRequest / AutoCheckinBlocked | `bad_request`; `auto_checkin_blocked` (carries `block_code`) |
| 401 | Unauthorized / TwoFactor* | `unauthorized` (client does one refresh-and-retry); `two_factor_required` (`mfa_token`, `available_methods`); `two_factor_invalid` (`attempts_remaining`); `two_factor_expired` |
| 403 | Forbidden / TwoFactorEnrollmentRequired | `forbidden`; `two_factor_enrollment_required` |
| 404 | NotFound | `not_found` |
| 409 | Conflict / Group* / StaleWrite | `conflict`, `guest_name_taken`, `group_room_checked_in`, `group_busy`, `group_paid`, `group_one_payment`, `stale_write` (`conflicts`) |
| 422 | ProfileIncomplete | `profile_incomplete`; carries `missing_profile_fields` list |
| 429 | TooManyRequests | `rate_limited`; carries `Retry-After` where applicable (client honors it) |
| 500 | Internal / Database | `server_error`; generic message; detail stays in server logs |
| 503 | ServiceUnavailable | `service_unavailable`; e.g. PayPal/Turnstile/SMTP unreachable — fails closed |

## Rate limiting

Fixed-window limits shared through the `rate_limit_buckets` PostgreSQL table
per category (`auth`, `register`, `sensitive`, `refresh`, `reauth_user`,
`resend_verification_email`, `admin_read`/`admin_write`, `channel_preview`,
`guest_portal_*`/`public_booking_*`, `webhook`, `grpc_ip`/`grpc_user`,
`ws_connect_ip`) — multi-replica safe and fail-open on database error (ADR 005 is superseded).
`Retry-After` is returned where applicable.

## Idempotency

Staff payment-creation endpoints accept a client-generated `Idempotency-Key`‑style
field in the body; the server stores the key + a SHA-256 fingerprint of the
material request. Exact replay returns the original payment; same key with
different fields → `409`.

## PDPA consent contract

Entry points that collect guest personal data, commit payment, or process
biometric identity images require `consents: Vec<ConsentAcceptance>` (`{document,
version, granted, locale}`) verified server-side by `modules/consent`:
- Account registration & online single/group booking: `terms_of_service` +
  `privacy_notice`
- Online payment (PayPal / bank-transfer claim): `payment_terms`
- Online eKYC submission: `ekyc_biometric` (explicit consent under PDPA s.40)

Submissions missing a required document, carrying `granted: false`, or pinning a
version older than `ConsentDocument::current_version()` (`2026-11-18`) fail with
`400 BadRequest` before any write occurs.

## Endpoint domains

Grouped by path prefix. Counts are operations in `openapi.json`, 507 in total across
424 paths, recounted 2026-12-07 by iterating `paths[*]` methods; each operation is
counted under the first matching row:

| Prefix | Ops | Domain |
|---|---|---|
| `/api/admin/*` | 71 | Back-office: communications, loyalty, promotions, payments, segments, vouchers, online-inventory |
| `/api/guest-portal/*` | 62 | Guest self-service: auth, single/group bookings, pre-check-in, eKYC, payments, vouchers, support, preferences |
| `/api/guests*` | 31 | Guest records + guest-relations interactions/preferences/reviews |
| `/api/bookings*`, `/api/booking/*` | 43 | Single & group booking lifecycle + public anonymous booking |
| `/api/rooms*`, `/api/room-types*`, `/api/room-rates*`, `/api/room-type-prices*` | 39 | Inventory and pricing |
| `/api/auth/*` | 23 | Login/refresh/logout, password, passkey, 2FA, Google |
| `/api/users*` | 17 | Staff user management |
| `/api/ekyc*` | 17 | eKYC submissions + review queue |
| `/api/rbac/*` | 15 | Role/permission management |
| `/api/ledgers*`, `/api/payments*`, `/api/invoices*` | 33 | Money, invoices, settlement locks |
| `/api/profile*` | 14 | Self-service profile/settings |
| `/api/teams*` | 8 | Team management |
| `/api/data-transfer/*` | 9 | `hotel-backup` JSON export + staged import pipeline — see below |
| `/api/night-audit*`, `/api/audit-logs*`, `/api/analytics*`, `/api/insights*`, `/api/reports*` | 21 | Ops intelligence |
| `/api/{booking-groups,code-setup,housekeeping,maintenance,support,communications,settings,booking-channels,companies,search,rate-plans,market-codes,rate-codes,rate-management,complimentary,revenue,promotions,loyalty,guest-relations,system,updates,channel-*,tax-schedules,number-sequences}*` | 101 | Assorted domains |
| `/api/webhooks/paypal` | 1 | PayPal signature-verified events |
| `/health`, `/ws/status` | 2 | Infrastructure probes (root level) |

### System integrity & self-healing reconciliation

Guarded by `settings:manage` (`src/modules/system/integrity.rs`):

- `GET /api/system/integrity-check` — runs 10 read-only checks inside `SET TRANSACTION READ ONLY` covering booking payment status algebra, materialized invoice settlements, ledger balance sync, orphaned/expired guest portal sessions, stuck PayPal `'processing'` locks (`> 15 min`), incomplete/unbalanced night audits, room-vs-booking occupancy mismatches, invalid active booking/room links, overlapping active tax schedules, and required `number_sequences`.
- `POST /api/system/integrity-check/reconcile` — `{check_ids?, dry_run?}` previews or reconciles eligible drift classes (`booking_payment_status_drift`, `invoice_settlement_drift`, `ledger_balance_drift`, `orphaned_guest_portal_sessions`) under `FOR UPDATE` locks, records `AuditLog`, and emits critical operational alerts if critical drift remains.

### Data transfer

Every endpoint runs on the grantable `data_transfer:*` permission set —
neither `settings:manage` nor the super-admin flag opens the surface on its
own. Conditional permissions (`export_sensitive`, `import_sensitive`,
`override`, `restore`) and a 120-second `X-Step-Up` token are enforced deeper,
where the file and request mode are known:

- `GET /api/data-transfer/export/preview` — `data_transfer:view`
  (`export_sensitive` when the scope is sensitive); super-admin for the
  protected `system` scope; `admin_write` rate limit + 2-permit concurrency semaphore.
- `GET /api/data-transfer/export` — `data_transfer:export` (`standard`) or
  `export_sensitive` + step-up (`full`, `backup`); `system` adds the
  super-admin flag and a required `X-Backup-Passphrase` header; `admin_write`
  rate limit + 2-permit concurrency semaphore.
- `POST /api/data-transfer/step-up` — re-authentication (password + TOTP)
  minting the `X-Step-Up` token; auth + IP (`sensitive`) and user (`reauth_user`) rate limits.
- `GET /api/data-transfer/history` — `data_transfer:view`.
- `POST /api/data-transfer/import/uploads` — `data_transfer:import`, IP rate-limited
  (`sensitive`); streams the backup file (≤256 MB; capped at 3 staged uploads/user
  and 1 GiB total) bound to uploader `user_id`; returns `{uploadId, bytes, detectedFormat}`.
- `POST /api/data-transfer/import/preview` — `data_transfer:import` + uploader
  ownership (or super-admin); `{uploadId, passphrase?}` → pre-flight diff.
- `POST /api/data-transfer/import/execute` — `data_transfer:import` + uploader
  ownership + `admin_write` rate limit plus conditional `import_sensitive` /
  `override` / `restore` (+ step-up on restore) depending on the file and request;
  `{uploadId, mode, onConflict?, tables?, passphrase?, confirm: true}` → `202 {jobId}`.
- `GET /api/data-transfer/import/jobs/{jobId}` — `data_transfer:import` + job
  ownership (or super-admin); poll job status/result.
- `DELETE /api/data-transfer/import/uploads/{uploadId}` —
  `data_transfer:import` + uploader ownership (or super-admin); discard a staged file.

The file format, entity coverage, and semantics are documented in
[`../guides/data-transfer.md`](../guides/data-transfer.md).

## gRPC / Connect (partial rollout)

The same process serves tonic gRPC + gRPC-Web (Connect protocol) services at
root-level paths — a strangler migration, not a second API surface
(ADR 014):

| Service | Path prefix |
|---|---|
| `hotel.rooms.v1.RoomService` | `/hotel.rooms.v1.RoomService/<Method>` |
| `hotel.rooms.v1.RoomTypeService` | `/hotel.rooms.v1.RoomTypeService/<Method>` |
| `hotel.housekeeping.v1.HousekeepingService` | `/hotel.housekeeping.v1.HousekeepingService/<Method>` |
| `hotel.housekeeping.v1.MaintenanceService` | `/hotel.housekeeping.v1.MaintenanceService/<Method>` |
| `hotel.guests.v1.GuestService` | `/hotel.guests.v1.GuestService/<Method>` |
| `hotel.bookings.v1.BookingService` | `/hotel.bookings.v1.BookingService/<Method>` |
| `hotel.payments.v1.PaymentService` | `/hotel.payments.v1.PaymentService/<Method>` |
| `hotel.ledgers.v1.LedgerService` | `/hotel.ledgers.v1.LedgerService/<Method>` |

gRPC health is always mounted; reflection (v1 + v1alpha) is mounted only in
`development` by default (`GRPC_REFLECTION_ENABLED=true` opts in elsewhere).
Services enforce a `2 MiB` max decode size, per-IP (`grpc_ip`, 600/min) +
per-user (`grpc_user`, 300/min) rate limits, and mutating-RPC `request_id`
idempotency (1h TTL, 512 entries/user, 10k global cap).
Authorization mirrors the REST routes — the adapters in `src/grpc/` call the
same permission checks, session check, and service layer, so a method and its REST twin have
identical access rules. Protobuf contracts live in `proto/`; the browser
clients in `hotel-web-fe/src/gen/` are generated from them and enabled per
context (`rooms`, `housekeeping`, `maintenance`, `guests`) by
`src/api/grpc/flags.ts`. A disabled context calls REST — REST is the default
and the fallback for every domain. The OpenAPI index above covers REST only.
Contract rules, RPC map and rollout state: [`../architecture/overview.md#grpc-web-transport-partial-rollout`](../architecture/overview.md#grpc-web-transport-partial-rollout).

## Realtime

WebSocket upgrades live under `/api`: `/api/updates/socket` (staff data-change
hub, `modules/realtime` — token via `Sec-WebSocket-Protocol`, session checked
before upgrade, rejects guest-only accounts), `/api/admin/loyalty/socket` (staff loyalty),
`/api/guest-portal/me/{loyalty,support}/socket` (guest), and
`/api/guest-portal/me/availability` (availability push). Handshakes validate
`Origin` and enforce `ws_connect_ip` (120/min/IP) plus per-user rate/slot limits. Payloads are domain
names only — clients refetch through permission-checked REST queries. Clients
reconnect with capped exponential backoff and lagged-drop is logged
server-side. There is no SSE endpoint (ADR 015). `/ws/status` is a plain JSON
status probe, not an upgrade endpoint.
