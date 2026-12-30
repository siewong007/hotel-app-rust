//! `PaymentService` gRPC adapter.
//!
//! Covers staff booking payment calculations/records/voids, deposit actions,
//! and guest payment claim approvals. Binary receipt downloads, the narrow
//! PayPal conflict audit feed, invoices, and guest-portal webhooks stay REST.

use tonic::{Request, Response, Status};

use crate::core::db::DbPool;
use crate::core::middleware::check_permission;
use crate::models::{
    Payment, PaymentActionResponse, PaymentSummary, PaymentVoidPreview, PaymentWorkflowSummary,
    PendingPaymentEntry, PendingPaymentsQuery, RecordPaymentRequest, UpdatePaymentRequest,
};
use crate::modules::guest_booking::availability::{AvailabilityEvent, AvailabilityHub};
use crate::modules::payments::service as svc;
use crate::modules::realtime::hub::DataChangeHub;

use super::auth::authenticate;
use super::convert as c;
use super::error::to_status;
use super::idempotency::IdempotencyCache;
use super::pb::hotel::payments::v1 as pb;
use super::pb::hotel::payments::v1::payment_service_server::PaymentService;

const PAYMENTS_READ: &str = "payments:read";
const PAYMENTS_CREATE: &str = "payments:create";
const PAYMENTS_UPDATE: &str = "payments:update";
const PAYMENTS_DELETE: &str = "payments:delete";
const PAYMENTS_REFUND: &str = "payments:refund";
const PAYMENTS_MANAGE: &str = "payments:manage";
const PAYMENTS_APPROVE: &str = "payments:approve";

fn payment_pb(p: &Payment, cur: &str) -> pb::Payment {
    pb::Payment {
        name: c::payment_name(p.id),
        booking: c::booking_name(p.booking_id),
        user: p.user_id.map(c::user_name),
        payment_method: p.payment_method.clone(),
        payment_status: p.payment_status.clone(),
        subtotal: Some(c::money(&p.subtotal, cur)),
        service_charge: Some(c::money(&p.service_charge, cur)),
        tax_amount: Some(c::money(&p.tax_amount, cur)),
        keycard_deposit: Some(c::money(&p.keycard_deposit, cur)),
        total_amount: Some(c::money(&p.total_amount, cur)),
        transaction_reference: p.transaction_reference.clone(),
        payment_gateway: p.payment_gateway.clone(),
        card_last_four: p.card_last_four.clone(),
        card_brand: p.card_brand.clone(),
        bank_name: p.bank_name.clone(),
        account_reference: p.account_reference.clone(),
        notes: p.notes.clone(),
        created_at: Some(c::ts(&p.created_at)),
    }
}

fn payment_summary_pb(s: &PaymentSummary, cur: &str) -> pb::PaymentSummary {
    pb::PaymentSummary {
        subtotal: Some(c::money(&s.subtotal, cur)),
        service_charge: Some(c::money(&s.service_charge, cur)),
        service_charge_percentage: Some(c::decimal(&s.service_charge_percentage)),
        tax_amount: Some(c::money(&s.tax_amount, cur)),
        tax_percentage: Some(c::decimal(&s.tax_percentage)),
        keycard_deposit: Some(c::money(&s.keycard_deposit, cur)),
        total_amount: Some(c::money(&s.total_amount, cur)),
        payment_method: s.payment_method.clone(),
    }
}

fn workflow_summary_pb(s: &PaymentWorkflowSummary, cur: &str) -> pb::PaymentWorkflowSummary {
    pb::PaymentWorkflowSummary {
        booking: c::booking_name(s.booking_id),
        booking_status: s.booking_status.clone(),
        payment_status: s.payment_status.clone(),
        total_amount: Some(c::money(&s.total_amount, cur)),
        total_paid: Some(c::money(&s.total_paid, cur)),
        total_refunded: Some(c::money(&s.total_refunded, cur)),
        balance_due: Some(c::money(&s.balance_due, cur)),
        deposit_collected: Some(c::money(&s.deposit_collected, cur)),
        deposit_refunded: Some(c::money(&s.deposit_refunded, cur)),
        deposit_forfeited: Some(c::money(&s.deposit_forfeited, cur)),
        has_failed_payment: s.has_failed_payment,
        next_action: s.next_action.clone(),
        warnings: s.warnings.clone(),
    }
}

fn payment_entry_from_json(v: &serde_json::Value, cur: &str) -> pb::PaymentEntry {
    let opt_str = |key: &str| v.get(key).and_then(|x| x.as_str()).map(str::to_string);
    let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
    let booking_id = v.get("booking_id").and_then(|x| x.as_i64()).unwrap_or(0);
    pb::PaymentEntry {
        name: c::payment_name(id),
        booking: c::booking_name(booking_id),
        total_amount: c::json_money(v.get("total_amount"), cur),
        payment_method: opt_str("payment_method").unwrap_or_default(),
        payment_type: opt_str("payment_type"),
        payment_status: opt_str("payment_status"),
        transaction_reference: opt_str("transaction_reference"),
        notes: opt_str("notes"),
        payment_date: opt_str("payment_date"),
        created_at: c::parse_rfc3339_ts(opt_str("created_at").as_deref()),
        void_reason: opt_str("void_reason"),
        voided_at: c::parse_rfc3339_ts(opt_str("voided_at").as_deref()),
        voided_by_name: opt_str("voided_by_name"),
        void_reversal_date: c::parse_ymd_date(opt_str("void_reversal_date").as_deref()),
        approved_by_name: opt_str("approved_by_name"),
        approved_at: c::parse_rfc3339_ts(opt_str("approved_at").as_deref()),
    }
}

fn void_preview_pb(p: &PaymentVoidPreview) -> pb::PaymentVoidPreview {
    pb::PaymentVoidPreview {
        payment: c::payment_name(p.payment_id),
        original_business_date: Some(c::date(&p.original_business_date)),
        day_closed: p.day_closed,
        last_closed_audit_date: c::opt_date(&p.last_closed_audit_date),
        reversal_date: c::opt_date(&p.reversal_date),
    }
}

fn pending_entry_pb(e: &PendingPaymentEntry, cur: &str) -> pb::PendingPaymentEntry {
    pb::PendingPaymentEntry {
        name: c::payment_name(e.id),
        booking: c::booking_name(e.booking_id),
        booking_number: e.booking_number.clone(),
        guest: e.guest_id.map(c::guest_name),
        guest_name: e.guest_name.clone(),
        amount: Some(c::decimal_str_money(&e.amount, cur)),
        payment_method: e.payment_method.clone(),
        status: e.status.clone(),
        reference: e.reference.clone(),
        notes: e.notes.clone(),
        created_at: c::parse_rfc3339_ts(Some(&e.created_at)),
        receipt_requested: e.receipt_requested,
        receipt_uploaded: e.receipt_uploaded,
        receipt_file_available: e.receipt_file_available,
        processed_at: c::parse_rfc3339_ts(e.processed_at.as_deref()),
        processed_by_name: e.processed_by_name.clone(),
        decision_reason: e.decision_reason.clone(),
        check_in_date: c::parse_ymd_date(Some(&e.check_in_date)),
        check_out_date: c::parse_ymd_date(Some(&e.check_out_date)),
        room_number: e.room_number.clone(),
        booking_status: e.booking_status.clone(),
    }
}

fn action_result_pb(r: &PaymentActionResponse) -> pb::PaymentActionResult {
    pb::PaymentActionResult {
        payment: c::payment_name(r.payment_id),
        status: r.status.clone(),
        booking_status: r.booking_status.clone(),
    }
}

pub struct PaymentGrpc {
    pool: DbPool,
    idem: IdempotencyCache,
    data_change_hub: Option<DataChangeHub>,
    availability_hub: Option<AvailabilityHub>,
}

impl PaymentGrpc {
    pub fn new(pool: DbPool) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: None,
            availability_hub: None,
        }
    }

    pub fn with_hubs(
        pool: DbPool,
        data_change_hub: DataChangeHub,
        availability_hub: AvailabilityHub,
    ) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: Some(data_change_hub),
            availability_hub: Some(availability_hub),
        }
    }

    fn publish_change(&self) {
        if let Some(ref hub) = self.data_change_hub {
            hub.publish_data_changed("bookings");
        }
    }

    fn publish_availability(&self) {
        if let Some(ref hub) = self.availability_hub {
            hub.publish(AvailabilityEvent::room_inventory_changed());
        }
    }

    async fn currency(&self) -> Result<String, Status> {
        crate::modules::settings::service::get_setting_value(&self.pool, "currency")
            .await
            .map_err(to_status)
    }
}

#[tonic::async_trait]
impl PaymentService for PaymentGrpc {
    async fn get_payment_calculation(
        &self,
        request: Request<pb::GetPaymentCalculationRequest>,
    ) -> Result<Response<pb::GetPaymentCalculationResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().booking, "bookings")?;
        let summary = svc::calculate_payment_summary(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetPaymentCalculationResponse {
            summary: Some(payment_summary_pb(&summary, &cur)),
        }))
    }

    async fn get_booking_payment(
        &self,
        request: Request<pb::GetBookingPaymentRequest>,
    ) -> Result<Response<pb::GetBookingPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().booking, "bookings")?;
        let payment = svc::get_payment(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetBookingPaymentResponse {
            payment: payment.as_ref().map(|p| payment_pb(p, &cur)),
        }))
    }

    async fn list_booking_payments(
        &self,
        request: Request<pb::ListBookingPaymentsRequest>,
    ) -> Result<Response<pb::ListBookingPaymentsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().booking, "bookings")?;
        let rows = svc::get_all_payments(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListBookingPaymentsResponse {
            payments: rows
                .iter()
                .map(|r| payment_entry_from_json(r, &cur))
                .collect(),
        }))
    }

    async fn get_payment_workflow_summary(
        &self,
        request: Request<pb::GetPaymentWorkflowSummaryRequest>,
    ) -> Result<Response<pb::GetPaymentWorkflowSummaryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let booking_id = c::require_name(&request.into_inner().booking, "bookings")?;
        let summary = svc::get_payment_workflow_summary(&self.pool, booking_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetPaymentWorkflowSummaryResponse {
            summary: Some(workflow_summary_pb(&summary, &cur)),
        }))
    }

    async fn record_payment(
        &self,
        request: Request<pb::RecordPaymentRequest>,
    ) -> Result<Response<pb::RecordPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_CREATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let booking_id = c::require_name(&req.booking, "bookings")?;
        c::require_non_empty(&req.payment_method, "payment_method")?;
        let cur = self.currency().await?;
        let amount = c::money_to_f64_checked(req.amount.as_ref(), &cur)?
            .ok_or_else(|| Status::invalid_argument("amount is required"))?;
        let row = svc::record_payment(
            &self.pool,
            auth.user_id,
            RecordPaymentRequest {
                booking_id,
                amount,
                payment_method: req.payment_method,
                payment_type: req.payment_type,
                transaction_reference: req.transaction_reference,
                notes: req.notes,
                payment_date: req.payment_date,
                idempotency_key: req.idempotency_key,
            },
        )
        .await
        .map_err(to_status)?;
        self.publish_change();
        Ok(Response::new(pb::RecordPaymentResponse {
            payment: Some(payment_entry_from_json(&row, &cur)),
        }))
    }

    async fn update_payment(
        &self,
        request: Request<pb::UpdatePaymentRequest>,
    ) -> Result<Response<pb::UpdatePaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "UpdatePayment",
                &req.request_id,
                &req,
                || async {
                    let payment_id = c::require_name(&req.name, "payments")?;
                    let cur = self.currency().await?;
                    let amount = c::money_to_f64_checked(req.amount.as_ref(), &cur)?;
                    let row = svc::update_payment(
                        &self.pool,
                        auth.user_id,
                        payment_id,
                        UpdatePaymentRequest {
                            amount,
                            payment_method: req.payment_method.clone(),
                            transaction_reference: req.transaction_reference.clone(),
                            notes: req.notes.clone(),
                            payment_date: req.payment_date.clone(),
                            amount_change_reason: req.amount_change_reason.clone(),
                            method_change_reason: None,
                        },
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::UpdatePaymentResponse {
                        payment: Some(payment_entry_from_json(&row, &cur)),
                    }))
                },
            )
            .await
    }

    async fn get_payment_void_preview(
        &self,
        request: Request<pb::GetPaymentVoidPreviewRequest>,
    ) -> Result<Response<pb::GetPaymentVoidPreviewResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_DELETE)
            .await
            .map_err(to_status)?;
        let payment_id = c::require_name(&request.into_inner().name, "payments")?;
        let preview = svc::void_preview(&self.pool, payment_id)
            .await
            .map_err(to_status)?;
        Ok(Response::new(pb::GetPaymentVoidPreviewResponse {
            preview: Some(void_preview_pb(&preview)),
        }))
    }

    async fn void_payment(
        &self,
        request: Request<pb::VoidPaymentRequest>,
    ) -> Result<Response<pb::VoidPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_DELETE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "VoidPayment",
                &req.request_id,
                &req,
                || async {
                    let payment_id = c::require_name(&req.name, "payments")?;
                    let res = svc::delete_payment(
                        &self.pool,
                        auth.user_id,
                        payment_id,
                        Some(req.reason.as_str()),
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::VoidPaymentResponse {
                        success: res.get("success").and_then(|v| v.as_bool()).unwrap_or(true),
                        message: res
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Payment voided")
                            .to_string(),
                        payment: c::payment_name(payment_id),
                        void_reversal_date: c::parse_ymd_date(
                            res.get("void_reversal_date").and_then(|v| v.as_str()),
                        ),
                    }))
                },
            )
            .await
    }

    async fn refund_deposit(
        &self,
        request: Request<pb::RefundDepositRequest>,
    ) -> Result<Response<pb::RefundDepositResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_REFUND)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "RefundDeposit",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.booking, "bookings")?;
                    let cur = self.currency().await?;
                    let amount = c::money_to_f64_checked(req.amount.as_ref(), &cur)?.unwrap_or(0.0);
                    let mut body = serde_json::json!({
                        "amount": amount,
                        "note": req.note,
                    });
                    if !req.payment_method.trim().is_empty() {
                        body["payment_method"] = serde_json::json!(req.payment_method);
                    }
                    if let Some(ref tr) = req.transaction_reference {
                        body["transaction_reference"] = serde_json::json!(tr);
                    }
                    let res = svc::refund_deposit(&self.pool, auth.user_id, booking_id, body)
                        .await
                        .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::RefundDepositResponse {
                        payment: Some(payment_entry_from_json(&res, &cur)),
                    }))
                },
            )
            .await
    }

    async fn forfeit_deposit(
        &self,
        request: Request<pb::ForfeitDepositRequest>,
    ) -> Result<Response<pb::ForfeitDepositResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_REFUND)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "ForfeitDeposit",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.booking, "bookings")?;
                    let cur = self.currency().await?;
                    let amount = c::money_to_f64_checked(req.amount.as_ref(), &cur)?.unwrap_or(0.0);
                    let mut body = serde_json::json!({
                        "amount": amount,
                        "reason": req.reason,
                    });
                    if let Some(ref notes) = req.notes {
                        body["notes"] = serde_json::json!(notes);
                    }
                    let res = svc::forfeit_deposit(&self.pool, auth.user_id, booking_id, body)
                        .await
                        .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::ForfeitDepositResponse {
                        payment: Some(payment_entry_from_json(&res, &cur)),
                    }))
                },
            )
            .await
    }

    async fn revert_deposit_refund(
        &self,
        request: Request<pb::RevertDepositRefundRequest>,
    ) -> Result<Response<pb::RevertDepositRefundResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_MANAGE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "RevertDepositRefund",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.booking, "bookings")?;
                    let res = svc::revert_deposit_refund(
                        &self.pool,
                        auth.user_id,
                        booking_id,
                        Some(req.reason.as_str()),
                    )
                    .await
                    .map_err(to_status)?;
                    let reverted_id = res
                        .get("reverted_payment_id")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    self.publish_change();
                    Ok(Response::new(pb::RevertDepositRefundResponse {
                        booking: c::booking_name(booking_id),
                        reverted_payment: c::payment_name(reverted_id),
                        deposit_refunded: res
                            .get("deposit_refunded")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        void_reversal_date: c::parse_ymd_date(
                            res.get("void_reversal_date").and_then(|v| v.as_str()),
                        ),
                    }))
                },
            )
            .await
    }

    async fn revert_deposit_void(
        &self,
        request: Request<pb::RevertDepositVoidRequest>,
    ) -> Result<Response<pb::RevertDepositVoidResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_DELETE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "RevertDepositVoid",
                &req.request_id,
                &req,
                || async {
                    let booking_id = c::require_name(&req.booking, "bookings")?;
                    let res = svc::revert_deposit_void(
                        &self.pool,
                        auth.user_id,
                        booking_id,
                        Some(req.reason.as_str()),
                    )
                    .await
                    .map_err(to_status)?;
                    let reverted_id = res
                        .get("reverted_payment_id")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    self.publish_change();
                    Ok(Response::new(pb::RevertDepositVoidResponse {
                        booking: c::booking_name(booking_id),
                        reverted_payment: c::payment_name(reverted_id),
                        deposit_restored: res
                            .get("deposit_restored")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true),
                    }))
                },
            )
            .await
    }

    async fn list_pending_payments(
        &self,
        request: Request<pb::ListPendingPaymentsRequest>,
    ) -> Result<Response<pb::ListPendingPaymentsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let query = PendingPaymentsQuery {
            page: (req.page > 0).then_some(req.page),
            per_page: (req.per_page > 0).then_some(req.per_page),
        };
        let (limit, offset) = query.limit_offset();
        let res = svc::list_pending_payments(&self.pool, limit, offset)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListPendingPaymentsResponse {
            items: res
                .items
                .iter()
                .map(|e| pending_entry_pb(e, &cur))
                .collect(),
            total: res.total,
        }))
    }

    async fn list_urgent_bank_transfer_claims(
        &self,
        request: Request<pb::ListUrgentBankTransferClaimsRequest>,
    ) -> Result<Response<pb::ListUrgentBankTransferClaimsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_APPROVE)
            .await
            .map_err(to_status)?;
        let res = svc::list_urgent_bank_transfer_claims(&self.pool)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListUrgentBankTransferClaimsResponse {
            items: res
                .items
                .iter()
                .map(|e| pending_entry_pb(e, &cur))
                .collect(),
            total: res.total,
        }))
    }

    async fn list_payment_approval_history(
        &self,
        request: Request<pb::ListPaymentApprovalHistoryRequest>,
    ) -> Result<Response<pb::ListPaymentApprovalHistoryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_READ)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let query = PendingPaymentsQuery {
            page: (req.page > 0).then_some(req.page),
            per_page: (req.per_page > 0).then_some(req.per_page),
        };
        let (limit, offset) = query.limit_offset();
        let res = svc::list_payment_approval_history(&self.pool, limit, offset)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListPaymentApprovalHistoryResponse {
            items: res
                .items
                .iter()
                .map(|e| pending_entry_pb(e, &cur))
                .collect(),
            total: res.total,
        }))
    }

    async fn approve_payment(
        &self,
        request: Request<pb::ApprovePaymentRequest>,
    ) -> Result<Response<pb::ApprovePaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_APPROVE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "ApprovePayment",
                &req.request_id,
                &req,
                || async {
                    let payment_id = c::require_name(&req.name, "payments")?;
                    let res = svc::approve_payment(&self.pool, auth.user_id, payment_id)
                        .await
                        .map_err(to_status)?;
                    self.publish_change();
                    self.publish_availability();
                    Ok(Response::new(pb::ApprovePaymentResponse {
                        result: Some(action_result_pb(&res)),
                    }))
                },
            )
            .await
    }

    async fn reject_payment(
        &self,
        request: Request<pb::RejectPaymentRequest>,
    ) -> Result<Response<pb::RejectPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_APPROVE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "RejectPayment",
                &req.request_id,
                &req,
                || async {
                    let payment_id = c::require_name(&req.name, "payments")?;
                    let res =
                        svc::reject_payment(&self.pool, auth.user_id, payment_id, &req.reason)
                            .await
                            .map_err(to_status)?;
                    self.publish_change();
                    self.publish_availability();
                    Ok(Response::new(pb::RejectPaymentResponse {
                        result: Some(action_result_pb(&res)),
                    }))
                },
            )
            .await
    }

    async fn request_payment_receipt(
        &self,
        request: Request<pb::RequestPaymentReceiptRequest>,
    ) -> Result<Response<pb::RequestPaymentReceiptResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, PAYMENTS_APPROVE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "RequestPaymentReceipt",
                &req.request_id,
                &req,
                || async {
                    let payment_id = c::require_name(&req.name, "payments")?;
                    svc::request_payment_receipt(
                        &self.pool,
                        auth.user_id,
                        payment_id,
                        req.message.as_deref(),
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::RequestPaymentReceiptResponse {
                        requested: true,
                    }))
                },
            )
            .await
    }
}
