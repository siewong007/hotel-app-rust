# Booking workflow — staff + guest portal

Booking CRUD + check-in/checkout + void + group bookings + guest-portal
self-service. Read `docs/architecture/overview.md` first. Code under
`hotel-app-be/src/modules/bookings/` and `modules/booking_groups/`; frontend
under `hotel-web-fe/src/features/bookings/` +
`hotel-web-fe/src/routes/_authenticated/bookings/`. Verified `2026-12-05` against
`master` (consolidated V1 baseline + post-fold patch `0003`).

## Layers

- `modules/bookings/routes.rs` (519 lines) — RBAC gate + dispatch, 36 `.route(` registrations.
- `modules/bookings/handlers.rs` — thin request → service wrappers:
  `delete_booking_handler` (:92) and `void_booking_handler` (:102, both delegate to `booking_service::void_booking`),
  `manual_checkin_handler` (:125), `reactivate_booking_handler` (:260).
- `modules/bookings/service.rs` (1476 lines) — service-layer permission and
  cross-domain helpers: `can_book_with_credits_for_guest`,
  `cancel_pending_booking_by_guest`, `release_pending_payment_booking`
  (:399), `release_stale_unpaid_holds` (:667 — driven by
  `modules/bookings/unpaid_hold_scheduler.rs`), `void_booking` (:753),
  `manual_checkin` (:955), `checkin_booking_flow` (:994),
  `reactivate_booking` (:1254).
- `modules/bookings/lifecycle.rs` (4669 lines) — most booking logic: create /
  list / get / update / checkout / reactivate / void tx helpers.
- Split-out siblings in the same directory: `repository.rs`,
  `checkin_advisory.rs`, `complimentary.rs`, `credits.rs`, `auto_checkin.rs`,
  `unpaid_hold_scheduler.rs`, `group_create.rs`, `group_actions.rs`,
  `new_reservations.rs`, `emails.rs`, `helpers.rs`, `list.rs`, `queries.rs`,
  `summary.rs`, plus `modules/booking_groups/` (group voucher split/resplit &
  persistence).

## Status vocabulary

`bookings.status` CHECK constraint (`bookings_status_check`, V1 baseline):
`pending`, `pending_payment`, `pending_confirmation`, `confirmed`,
`checked_in`, `auto_checked_in`, `late_checkout`, `checked_out`, `no_show`,
`completed`, `comp_void`, `partial_complimentary`, `fully_complimentary`, `voided`.
`cancelled`, `complimentary`, `unpaid`/`paid` (that's `payment_status`) are
**not** legal booking statuses.

`bookings_no_room_date_overlap` (V1 baseline) blocks room/date overlap
across `pending`, `pending_payment`, `pending_confirmation`, `confirmed`,
`checked_in`, `auto_checked_in`, `late_checkout`, `partial_complimentary`, and
`fully_complimentary`.

## Routes (staff)

`modules/bookings/routes.rs` gates the 36 route registrations by endpoint:
`bookings:read|create|update|delete` (`void_booking`, `release_booking`, and
`reactivate_booking` require `bookings:update`; `delete_booking` requires
`bookings:delete`; `group_pay` requires `payments:create`; `/guests/credits*`
require `guests:read|manage`; `/rate-codes` and `/market-codes` accept
`bookings:read` or `rooms:read` + `reject_guest_only`; `bookings:manage`
implies all `bookings:*` actions). Guest-portal self-service lives in
`modules/guest_portal/routes.rs` under `/api/guest-portal` and public
single/group booking in `modules/guest_booking/routes.rs` under `/api/booking`.

## Key logic

- `create_booking_handler` (`lifecycle.rs`:1165) — locks the room row with
  `FOR UPDATE OF r` before insert, so a first insert can't race a
  conflicting one; physical `rooms.status = 'reserved'` holds apply on arrival
  day only (`reconcile_room_holds`). Channel economics resolve here
  when `booking_channel_id` is set: quote lookup computes `commission_amount`,
  `channel_pricing_snapshot`, and `net_revenue` — but only for
  non-staff-priced bookings (staff `daily_rates`/`room_rate_override` wins).
  Room and extra-bed rates are Service Tax (SST) inclusive (`service_tax_rate`);
  `canonical_tourism_tax_for_guest` supplies additive Tourism Tax (`RM10/night`
  for foreign tourists). Online check-in on channel bookings posts only the
  channel-settled room amount (`settlement_payment_methods`),
  holding back desk charges (`tourism_tax_amount`, `extra_bed_charge`, upgrade
  differences) for reception collection.
- `update_booking_handler` (`lifecycle.rs`:1707) — rebuilding `daily_rates`
  when dates/nights change; `ensure_checkout_balance_resolved` (:974) blocks
  checkout while balance outstanding, except company-billed;
  `auto_post_company_ledger`; the ledger delta sync re-replaces room lines;
  `fetch_booking_detail` joins `booking_channels`.
- `manual_checkin_handler` (`handlers.rs`:125) → `service.rs:manual_checkin`
  (:955) → `checkin_booking_flow` (:994) →
  `checkin_booking_flow_for_booking`.
- `void_booking_handler` (`handlers.rs`:102) → `service.rs:void_booking`
  (:753) → `lifecycle.rs:void_booking_tx` (:3136) which calls
  `release_room_tx` (:3215), `void_booking_payments_tx` (:3235),
  `void_booking_ledgers_tx` (:3364), `restore_complimentary_credits_tx`
  (:3435). Soft-voids (keeps the row for history).
- `reactivate_booking` (`service.rs`:1254) → `lifecycle.rs`.

## Frontend

`features/bookings/components/Bookings/BookingsPage.tsx` — the staff bookings list;
checkout UI is driven by `features/invoices/hooks/useCheckoutFlow.ts` and
`CheckoutInvoiceModals` (mounted by `BookingActionDialogs.tsx` and
`RoomManagementPage.tsx`), where `handleConfirmCheckout`
(`CheckoutInvoiceModal.tsx`:618) delegates to `onConfirmCheckout` →
`BookingsService.updateBooking` (`PATCH /api/bookings/{id}` with
`status: 'checked_out'`; group checkout uses `POST /api/bookings/{id}/group/checkout`). State
lives in page hooks under `features/bookings/hooks/`; there is no
`useBookingsPageState` hook (removed 2026-09-09).
