# Ledger Workflow (reference)

Re-verified `2026-12-05` against `master` (consolidated V1 baseline + post-fold patch `0003`). Paths follow the
domain-module layout — every domain lives under `hotel-app-be/src/modules/<domain>/`.
Re-verify anchors with `grep -n "fn <name>"` before relying on one; line
anchors rot.

**Architecture** — unlike bookings, the service layer here holds no domain logic:

- `modules/ledgers/routes.rs` (190 lines) — RBAC gate
  (`require_permission_helper` with `LEDGERS_READ`/`CREATE`/`UPDATE`/`VOID`/`MANAGE`
  consts) + dispatch to `super::handlers::*`.
- `modules/ledgers/handlers.rs` (155 lines) — thin wrappers into `service.rs`.
- `modules/ledgers/service.rs` (410 lines) — sanitizes free text and threads
  `user_id` for audit logging, then delegates to `repository.rs`. Domain logic
  stays in the repository (contrast `modules/bookings/service.rs`, which does
  own permission/ownership logic — see `booking-workflow.md`).
- `modules/ledgers/repository.rs` (2387 lines).

**Routes** — `ledgers:read` for list/detail/summary/payment reads, `ledgers:create`
for ledger/payment creation, `ledgers:update` for edits and payment-date changes,
`ledgers:void` for both void AND reversal endpoints, `ledgers:manage` for
destructive deletes. `ledgers:manage` implies all ledger actions (repo-wide RBAC
convention).

**Data model** (`modules/ledgers/models.rs`):

- `customer_ledgers` — company info, `description`, `expense_type`, `amount`, `paid_amount`, `balance_due` (DB-derived), `status` ∈ {pending, partial, paid, overdue, void} (the `valid_status` CHECK allows `void`, **not** `cancelled`), `due_date`, `invoice_number`, optional `booking_id`/`guest_id` (FK to `public.guests(id) ON DELETE SET NULL`), accounting fields (`folio_type`, `transaction_type`, `post_type`, `is_reversal`, `original_transaction_id`, `void_at/by/reason`). Unique indexes `uq_customer_ledgers_booking_room_charge` and `uq_customer_ledgers_active_reversal` exclude voided rows, and `generate_invoice_number()` uses an advisory lock + `BIGINT` sequence parsing (V1 baseline).
- `customer_ledger_payments` — running payment history per ledger.

Key functions (`modules/ledgers/repository.rs`):

- **`list_customer_ledgers`** (:153), **`get_customer_ledger`** (:296), **`get_customer_ledger_with_payments`** (:313).
- **`create_customer_ledger`** (:353) — resolves `due_date`: caller's value → else the named company's `payment_terms_days` (looked up by `company_name`) → else `default_payment_terms_days` (:40 — `settings_cache::get_positive_i32(pool, "default_payment_terms_days", 30)`, so the final fallback is 30 days). Allocates `invoice_number` via `services::invoice_numbers::next_invoice_number`, inserts with hardcoded status `'pending'` and `paid_amount = 0`.
- **`update_customer_ledger`** (:550), **`delete_customer_ledger`** (:909).
- **`create_ledger_payment`** (:1563; `_with_outcome` :1534) — validates a positive amount against a non-voided ledger, inserts the payment row, syncs `invoices.paid_amount`/`status`/`paid_at`, and recomputes ledger `paid_amount` + status: `new_total_paid ≥ total_amount` → `paid`, `> 0` → `partial`, else `pending`.
- **`create_company_ledger_payment`** (:1819; `_with_outcome` :1665) — company-wide allocation across entries in one transaction.
- **`get_ledger_payments`** (:1832), **`get_ledger_payments_batch`** (:1860, backs `GET /api/ledgers/payments`), **`get_ledger_summary`** (:1885).
- **`void_ledger`** (:1933) — refuses if already voided; stamps void fields + status `void`.
- **`create_ledger_reversal`** (:2021) — refuses to reverse a reversal (`original.is_reversal` check); inserts a sibling row with opposite `transaction_type` (debit↔credit), an `original_transaction_id` back-pointer, description prefixed `"REVERSAL: "`, status hardcoded `'paid'`.
- **`update_ledger_payment`** (:2179) — always applies `payment_date`; `payment_amount`/`payment_method`/`payment_reference`/`notes` only when provided; re-syncs the ledger's `paid_amount`/`status`/`payment_date` from the resulting payment set.
- **`delete_ledger_payment`** (:2311).

**Booking → Ledger integration**: when a company-billed booking transitions to
`checked_out`/`completed`, `modules/bookings/lifecycle.rs`'s
**`auto_post_company_ledger`** (lifecycle.rs:673) inserts a `room_charge` row with
`folio_type='city_ledger'`, `transaction_type='debit'` — see `booking-workflow.md`
for the call chain and idempotency mechanism (pre-check `SELECT EXISTS` at
lifecycle.rs:693 plus a unique-index backstop — the loser of a race hits a 23505
unique-violation, not application-level locking). Later booking-total edits
propagate as a *delta* to that ledger row's `amount` (lifecycle.rs:2579),
restricted to `pending`/`partial` `room_charge` rows so user-added extras survive.
Voiding a booking voids its open **unpaid** ledger rows in the same transaction
(`void_booking_ledgers_tx`, lifecycle.rs:3364); rows with `paid_amount > 0` stay
open for reconciliation.

> `customer_ledgers.net_amount` is written by `public.generate_folio_number()`, wired
> as `trigger_generate_folio_number BEFORE INSERT ON public.customer_ledgers` (baseline
> :9334) and guarded on `IF NEW.net_amount IS NULL`. It does **not** recompute on
> UPDATE, so any amount edit must set `net_amount` explicitly or it silently desyncs.

**Frontend**: `src/api/ledger.service.ts` (`LedgerService`) wraps the endpoints;
`features/admin/hooks/useLedgers.ts` exports `useLedgers()` (non-paginated, used by
`CustomerLedgerPage.tsx`) and `useLedgersPage()` (paginated,
`placeholderData: keepPreviousData`). The page is
`features/admin/components/CustomerLedger/CustomerLedgerPage.tsx` (2142 lines).
There is no `features/customer-ledger/` directory — api/types/constants were
folded into the admin feature during the frontend consolidation.
