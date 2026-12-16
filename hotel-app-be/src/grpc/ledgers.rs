//! `LedgerService` gRPC adapter.
//!
//! Every method translates protobuf requests into the exact domain models
//! that `modules::ledgers::routes` passes to `modules::ledgers::service`,
//! preserving permissions, audit logging, PostgreSQL idempotency keys, and
//! realtime `"ledgers"` fan-out.

use tonic::{Request, Response, Status};

use crate::core::db::DbPool;
use crate::core::middleware::check_permission;
use crate::models::{
    CompanyLedgerPaymentRequest, CustomerLedger, CustomerLedgerCreateRequest,
    CustomerLedgerPayment, CustomerLedgerPaymentRequest, CustomerLedgerUpdateRequest,
    LedgerListQuery, LedgerReversalRequest, LedgerVoidRequest, UpdateLedgerPaymentRequest,
};
use crate::modules::ledgers::service as svc;
use crate::modules::realtime::hub::DataChangeHub;

use super::auth::authenticate;
use super::convert as c;
use super::error::to_status;
use super::idempotency::IdempotencyCache;
use super::pb::hotel::ledgers::v1 as pb;
use super::pb::hotel::ledgers::v1::ledger_service_server::LedgerService;

const LEDGERS_READ: &str = "ledgers:read";
const LEDGERS_CREATE: &str = "ledgers:create";
const LEDGERS_UPDATE: &str = "ledgers:update";
const LEDGERS_VOID: &str = "ledgers:void";
const LEDGERS_MANAGE: &str = "ledgers:manage";

fn ledger_status_pb(s: &str) -> pb::LedgerStatus {
    match s {
        "pending" => pb::LedgerStatus::Pending,
        "partial" => pb::LedgerStatus::Partial,
        "paid" => pb::LedgerStatus::Paid,
        "overdue" => pb::LedgerStatus::Overdue,
        "void" => pb::LedgerStatus::Void,
        _ => pb::LedgerStatus::Unspecified,
    }
}

fn ledger_status_rest(s: pb::LedgerStatus) -> Option<String> {
    match s {
        pb::LedgerStatus::Pending => Some("pending".to_string()),
        pb::LedgerStatus::Partial => Some("partial".to_string()),
        pb::LedgerStatus::Paid => Some("paid".to_string()),
        pb::LedgerStatus::Overdue => Some("overdue".to_string()),
        pb::LedgerStatus::Void => Some("void".to_string()),
        pb::LedgerStatus::Unspecified => None,
    }
}

fn folio_type_pb(s: &str) -> pb::FolioType {
    match s {
        "guest_folio" => pb::FolioType::GuestFolio,
        "master_folio" => pb::FolioType::MasterFolio,
        "city_ledger" => pb::FolioType::CityLedger,
        "group_folio" => pb::FolioType::GroupFolio,
        "ar_ledger" => pb::FolioType::ArLedger,
        _ => pb::FolioType::Unspecified,
    }
}

fn folio_type_rest(s: pb::FolioType) -> Option<String> {
    match s {
        pb::FolioType::GuestFolio => Some("guest_folio".to_string()),
        pb::FolioType::MasterFolio => Some("master_folio".to_string()),
        pb::FolioType::CityLedger => Some("city_ledger".to_string()),
        pb::FolioType::GroupFolio => Some("group_folio".to_string()),
        pb::FolioType::ArLedger => Some("ar_ledger".to_string()),
        pb::FolioType::Unspecified => None,
    }
}

fn transaction_type_pb(s: &str) -> pb::TransactionType {
    match s {
        "debit" => pb::TransactionType::Debit,
        "credit" => pb::TransactionType::Credit,
        _ => pb::TransactionType::Unspecified,
    }
}

fn transaction_type_rest(s: pb::TransactionType) -> Option<String> {
    match s {
        pb::TransactionType::Debit => Some("debit".to_string()),
        pb::TransactionType::Credit => Some("credit".to_string()),
        pb::TransactionType::Unspecified => None,
    }
}

fn ledger_pb(l: &CustomerLedger, default_cur: &str) -> pb::CustomerLedger {
    let cur = l.currency.as_deref().unwrap_or(default_cur);
    pb::CustomerLedger {
        name: c::ledger_name(l.id),
        company_name: l.company_name.clone(),
        company_registration_number: l.company_registration_number.clone(),
        contact_person: l.contact_person.clone(),
        contact_email: l.contact_email.clone(),
        contact_phone: l.contact_phone.clone(),
        billing_address_line1: l.billing_address_line1.clone(),
        billing_city: l.billing_city.clone(),
        billing_state: l.billing_state.clone(),
        billing_postal_code: l.billing_postal_code.clone(),
        billing_country: l.billing_country.clone(),
        description: l.description.clone(),
        expense_type: l.expense_type.clone(),
        amount: Some(c::money(&l.amount, cur)),
        currency: l.currency.clone(),
        status: ledger_status_pb(&l.status).into(),
        paid_amount: Some(c::money(&l.paid_amount, cur)),
        balance_due: Some(c::money(&l.balance_due, cur)),
        payment_method: l.payment_method.clone(),
        payment_reference: l.payment_reference.clone(),
        payment_date: c::opt_ts(&l.payment_date),
        booking: l.booking_id.map(c::booking_name),
        check_in_date: c::opt_date(&l.check_in_date),
        check_out_date: c::opt_date(&l.check_out_date),
        guest: l.guest_id.map(c::guest_name),
        invoice_number: l.invoice_number.clone(),
        invoice_date: c::opt_date(&l.invoice_date),
        due_date: c::opt_date(&l.due_date),
        notes: l.notes.clone(),
        internal_notes: l.internal_notes.clone(),
        created_by: l.created_by.map(c::user_name),
        updated_by: l.updated_by.map(c::user_name),
        created_at: Some(c::ts(&l.created_at)),
        updated_at: Some(c::ts(&l.updated_at)),
        folio_number: l.folio_number.clone(),
        folio_type: l.folio_type.as_deref().map(|s| folio_type_pb(s).into()),
        transaction_type: l
            .transaction_type
            .as_deref()
            .map(|s| transaction_type_pb(s).into()),
        post_type: l.post_type.clone(),
        department_code: l.department_code.clone(),
        transaction_code: l.transaction_code.clone(),
        room_number: l.room_number.clone(),
        posting_date: c::opt_date(&l.posting_date),
        transaction_date: c::opt_date(&l.transaction_date),
        reference_number: l.reference_number.clone(),
        cashier: l.cashier_id.map(c::user_name),
        is_reversal: l.is_reversal,
        original_transaction: l.original_transaction_id.map(c::ledger_name),
        reversal_reason: l.reversal_reason.clone(),
        tax_amount: c::opt_money(l.tax_amount.as_ref(), cur),
        service_charge: c::opt_money(l.service_charge.as_ref(), cur),
        net_amount: c::opt_money(l.net_amount.as_ref(), cur),
        is_posted: l.is_posted,
        posted_at: c::opt_ts(&l.posted_at),
        void_at: c::opt_ts(&l.void_at),
        void_by: l.void_by.map(c::user_name),
        void_reason: l.void_reason.clone(),
    }
}

fn ledger_payment_pb(p: &CustomerLedgerPayment, cur: &str) -> pb::CustomerLedgerPayment {
    pb::CustomerLedgerPayment {
        name: c::ledger_payment_name(p.id),
        ledger: c::ledger_name(p.ledger_id),
        payment_amount: Some(c::money(&p.payment_amount, cur)),
        payment_method: p.payment_method.clone(),
        payment_reference: p.payment_reference.clone(),
        payment_date: Some(c::ts(&p.payment_date)),
        receipt_number: p.receipt_number.clone(),
        receipt_file_url: p.receipt_file_url.clone(),
        notes: p.notes.clone(),
        processed_by: p.processed_by.map(c::user_name),
        created_at: Some(c::ts(&p.created_at)),
    }
}

pub struct LedgerGrpc {
    pool: DbPool,
    idem: IdempotencyCache,
    data_change_hub: Option<DataChangeHub>,
}

impl LedgerGrpc {
    pub fn new(pool: DbPool) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: None,
        }
    }

    pub fn with_hub(pool: DbPool, data_change_hub: DataChangeHub) -> Self {
        let idem = IdempotencyCache::with_pool(pool.clone());
        Self {
            pool,
            idem,
            data_change_hub: Some(data_change_hub),
        }
    }

    fn publish_change(&self) {
        if let Some(ref hub) = self.data_change_hub {
            hub.publish_data_changed("ledgers");
        }
    }

    async fn currency(&self) -> Result<String, Status> {
        crate::modules::settings::service::get_setting_value(&self.pool, "currency")
            .await
            .map_err(to_status)
    }
}

#[tonic::async_trait]
impl LedgerService for LedgerGrpc {
    async fn list_ledgers(
        &self,
        request: Request<pb::ListLedgersRequest>,
    ) -> Result<Response<pb::ListLedgersResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let status = req
            .status
            .map(|raw| {
                let s = pb::LedgerStatus::try_from(raw).map_err(|_| {
                    Status::invalid_argument(format!("Invalid ledger status {raw}"))
                })?;
                Ok::<_, Status>(ledger_status_rest(s))
            })
            .transpose()?
            .flatten();
        let folio_type = req
            .folio_type
            .map(|raw| {
                let f = pb::FolioType::try_from(raw)
                    .map_err(|_| Status::invalid_argument(format!("Invalid folio type {raw}")))?;
                Ok::<_, Status>(folio_type_rest(f))
            })
            .transpose()?
            .flatten();
        let query = LedgerListQuery {
            status,
            company_name: req.company_name,
            expense_type: req.expense_type,
            folio_type,
            post_type: req.post_type,
            department_code: req.department_code,
            room_number: req.room_number,
            invoice_state: req.invoice_state,
            balance_state: req.balance_state,
            ui_status: req.ui_status,
            limit: req.limit,
            offset: req.offset,
            page: req.page,
            page_size: req.page_size,
            search: req.search,
            sort_by: req.sort_by,
            sort_order: req.sort_order,
            sort: None,
        };
        let res = svc::list_customer_ledgers(&self.pool, query)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListLedgersResponse {
            ledgers: res.data.iter().map(|l| ledger_pb(l, &cur)).collect(),
            total: res.total,
            page: res.page,
            page_size: res.page_size,
        }))
    }

    async fn get_ledger(
        &self,
        request: Request<pb::GetLedgerRequest>,
    ) -> Result<Response<pb::GetLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let ledger_id = c::require_name(&request.into_inner().name, "ledgers")?;
        let ledger = svc::get_customer_ledger(&self.pool, ledger_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetLedgerResponse {
            ledger: Some(ledger_pb(&ledger, &cur)),
        }))
    }

    async fn get_ledger_with_payments(
        &self,
        request: Request<pb::GetLedgerWithPaymentsRequest>,
    ) -> Result<Response<pb::GetLedgerWithPaymentsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let ledger_id = c::require_name(&request.into_inner().name, "ledgers")?;
        let res = svc::get_customer_ledger_with_payments(&self.pool, ledger_id)
            .await
            .map_err(to_status)?;
        let default_cur = self.currency().await?;
        let cur = res.ledger.currency.as_deref().unwrap_or(&default_cur);
        Ok(Response::new(pb::GetLedgerWithPaymentsResponse {
            ledger: Some(ledger_pb(&res.ledger, &default_cur)),
            payments: res
                .payments
                .iter()
                .map(|p| ledger_payment_pb(p, cur))
                .collect(),
        }))
    }

    async fn get_ledger_summary(
        &self,
        request: Request<pb::GetLedgerSummaryRequest>,
    ) -> Result<Response<pb::GetLedgerSummaryResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let val = svc::get_ledger_summary(&self.pool)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::GetLedgerSummaryResponse {
            summary: Some(pb::CustomerLedgerSummary {
                total_entries: val
                    .get("total_entries")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                total_amount: c::json_money(val.get("total_amount"), &cur),
                total_paid: c::json_money(val.get("total_paid"), &cur),
                total_outstanding: c::json_money(val.get("total_outstanding"), &cur),
                pending_count: val
                    .get("pending_count")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                partial_count: val
                    .get("partial_count")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                overdue_count: val
                    .get("overdue_count")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
            }),
        }))
    }

    async fn create_ledger(
        &self,
        request: Request<pb::CreateLedgerRequest>,
    ) -> Result<Response<pb::CreateLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_CREATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "CreateLedger",
                &req.request_id,
                &req,
                || async {
                    let l = req.ledger.clone().unwrap_or_default();
                    c::require_non_empty(&l.company_name, "ledger.company_name")?;
                    c::require_non_empty(&l.description, "ledger.description")?;
                    c::require_non_empty(&l.expense_type, "ledger.expense_type")?;
                    let cur = self.currency().await?;
                    let booking_id = l
                        .booking
                        .as_deref()
                        .map(|n| c::parse_name(n, "bookings"))
                        .transpose()?
                        .flatten();
                    let guest_id = l
                        .guest
                        .as_deref()
                        .map(|n| c::parse_name(n, "guests"))
                        .transpose()?
                        .flatten();
                    let folio_type = l
                        .folio_type
                        .map(|raw| {
                            let f = pb::FolioType::try_from(raw).map_err(|_| {
                                Status::invalid_argument(format!("Invalid folio type {raw}"))
                            })?;
                            folio_type_rest(f).ok_or_else(|| {
                                Status::invalid_argument("ledger.folio_type must be specified")
                            })
                        })
                        .transpose()?;
                    let transaction_type = l
                        .transaction_type
                        .map(|raw| {
                            let t = pb::TransactionType::try_from(raw).map_err(|_| {
                                Status::invalid_argument(format!("Invalid transaction type {raw}"))
                            })?;
                            transaction_type_rest(t).ok_or_else(|| {
                                Status::invalid_argument(
                                    "ledger.transaction_type must be specified",
                                )
                            })
                        })
                        .transpose()?;
                    let input = CustomerLedgerCreateRequest {
                        company_name: l.company_name,
                        company_registration_number: l.company_registration_number,
                        contact_person: l.contact_person,
                        contact_email: l.contact_email,
                        contact_phone: l.contact_phone,
                        billing_address_line1: l.billing_address_line1,
                        billing_city: l.billing_city,
                        billing_state: l.billing_state,
                        billing_postal_code: l.billing_postal_code,
                        billing_country: l.billing_country,
                        description: l.description,
                        expense_type: l.expense_type,
                        amount: c::money_to_f64_checked(l.amount.as_ref(), &cur)?.unwrap_or(0.0),
                        currency: l.currency,
                        booking_id,
                        guest_id,
                        invoice_date: c::date_to_ymd(l.invoice_date.as_ref())?,
                        due_date: c::date_to_ymd(l.due_date.as_ref())?,
                        notes: l.notes,
                        internal_notes: l.internal_notes,
                        folio_type,
                        transaction_type,
                        post_type: l.post_type,
                        department_code: l.department_code,
                        transaction_code: l.transaction_code,
                        room_number: l.room_number,
                        posting_date: c::date_to_ymd(l.posting_date.as_ref())?,
                        transaction_date: c::date_to_ymd(l.transaction_date.as_ref())?,
                        reference_number: l.reference_number,
                        tax_amount: c::money_to_f64_checked(l.tax_amount.as_ref(), &cur)?,
                        service_charge: c::money_to_f64_checked(l.service_charge.as_ref(), &cur)?,
                    };
                    let created = svc::create_customer_ledger(&self.pool, auth.user_id, input)
                        .await
                        .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::CreateLedgerResponse {
                        ledger: Some(ledger_pb(&created, &cur)),
                    }))
                },
            )
            .await
    }

    async fn update_ledger(
        &self,
        request: Request<pb::UpdateLedgerRequest>,
    ) -> Result<Response<pb::UpdateLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "UpdateLedger",
                &req.request_id,
                &req,
                || async {
                    let l = req.ledger.clone().unwrap_or_default();
                    let ledger_id = c::require_name(&l.name, "ledgers")?;
                    let cur = self.currency().await?;
                    let paths = c::require_update_mask(req.update_mask.as_ref(), "update_mask")?;
                    let mut input = CustomerLedgerUpdateRequest {
                        company_name: None,
                        company_registration_number: None,
                        contact_person: None,
                        contact_email: None,
                        contact_phone: None,
                        billing_address_line1: None,
                        billing_city: None,
                        billing_state: None,
                        billing_postal_code: None,
                        billing_country: None,
                        description: None,
                        expense_type: None,
                        amount: None,
                        currency: None,
                        status: None,
                        invoice_date: None,
                        due_date: None,
                        notes: None,
                        internal_notes: None,
                        post_type: None,
                        department_code: None,
                        transaction_code: None,
                        room_number: None,
                        reference_number: None,
                        tax_amount: None,
                        service_charge: None,
                    };
                    for path in paths {
                        match path.as_str() {
                            "company_name" => {
                                c::require_non_empty(&l.company_name, "ledger.company_name")?;
                                input.company_name = Some(l.company_name.clone());
                            }
                            "company_registration_number" => {
                                input.company_registration_number =
                                    l.company_registration_number.clone()
                            }
                            "contact_person" => input.contact_person = l.contact_person.clone(),
                            "contact_email" => input.contact_email = l.contact_email.clone(),
                            "contact_phone" => input.contact_phone = l.contact_phone.clone(),
                            "billing_address_line1" => {
                                input.billing_address_line1 = l.billing_address_line1.clone()
                            }
                            "billing_city" => input.billing_city = l.billing_city.clone(),
                            "billing_state" => input.billing_state = l.billing_state.clone(),
                            "billing_postal_code" => {
                                input.billing_postal_code = l.billing_postal_code.clone()
                            }
                            "billing_country" => input.billing_country = l.billing_country.clone(),
                            "description" => {
                                c::require_non_empty(&l.description, "ledger.description")?;
                                input.description = Some(l.description.clone());
                            }
                            "expense_type" => {
                                c::require_non_empty(&l.expense_type, "ledger.expense_type")?;
                                input.expense_type = Some(l.expense_type.clone());
                            }
                            "amount" => {
                                input.amount = c::money_to_f64_checked(l.amount.as_ref(), &cur)?
                            }
                            "currency" => input.currency = l.currency.clone(),
                            "status" => {
                                let s = pb::LedgerStatus::try_from(l.status).map_err(|_| {
                                    Status::invalid_argument(format!(
                                        "Invalid ledger status {}",
                                        l.status
                                    ))
                                })?;
                                input.status = Some(ledger_status_rest(s).ok_or_else(|| {
                                    Status::invalid_argument("ledger.status must be specified")
                                })?);
                            }
                            "invoice_date" => {
                                input.invoice_date = c::date_to_ymd(l.invoice_date.as_ref())?
                            }
                            "due_date" => input.due_date = c::date_to_ymd(l.due_date.as_ref())?,
                            "notes" => input.notes = l.notes.clone(),
                            "internal_notes" => input.internal_notes = l.internal_notes.clone(),
                            "post_type" => input.post_type = l.post_type.clone(),
                            "department_code" => input.department_code = l.department_code.clone(),
                            "transaction_code" => {
                                input.transaction_code = l.transaction_code.clone()
                            }
                            "room_number" => input.room_number = l.room_number.clone(),
                            "reference_number" => {
                                input.reference_number = l.reference_number.clone()
                            }
                            "tax_amount" => {
                                input.tax_amount =
                                    c::money_to_f64_checked(l.tax_amount.as_ref(), &cur)?
                            }
                            "service_charge" => {
                                input.service_charge =
                                    c::money_to_f64_checked(l.service_charge.as_ref(), &cur)?
                            }
                            other => {
                                return Err(Status::invalid_argument(format!(
                                    "update_mask contains unsupported field '{other}'"
                                )));
                            }
                        }
                    }
                    let updated =
                        svc::update_customer_ledger(&self.pool, ledger_id, auth.user_id, input)
                            .await
                            .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::UpdateLedgerResponse {
                        ledger: Some(ledger_pb(&updated, &cur)),
                    }))
                },
            )
            .await
    }

    async fn delete_ledger(
        &self,
        request: Request<pb::DeleteLedgerRequest>,
    ) -> Result<Response<pb::DeleteLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_MANAGE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "DeleteLedger",
                &req.request_id,
                &req,
                || async {
                    let ledger_id = c::require_name(&req.name, "ledgers")?;
                    let val = svc::delete_customer_ledger(&self.pool, ledger_id, auth.user_id)
                        .await
                        .map_err(to_status)?;
                    let message = val
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Ledger deleted")
                        .to_string();
                    self.publish_change();
                    Ok(Response::new(pb::DeleteLedgerResponse {
                        message,
                        ledger: c::ledger_name(ledger_id),
                    }))
                },
            )
            .await
    }

    async fn void_ledger(
        &self,
        request: Request<pb::VoidLedgerRequest>,
    ) -> Result<Response<pb::VoidLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_VOID)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "VoidLedger",
                &req.request_id,
                &req,
                || async {
                    let ledger_id = c::require_name(&req.name, "ledgers")?;
                    c::require_non_empty(&req.reason, "reason")?;
                    let ledger = svc::void_ledger(
                        &self.pool,
                        ledger_id,
                        auth.user_id,
                        LedgerVoidRequest {
                            reason: req.reason.clone(),
                        },
                    )
                    .await
                    .map_err(to_status)?;
                    let cur = self.currency().await?;
                    self.publish_change();
                    Ok(Response::new(pb::VoidLedgerResponse {
                        ledger: Some(ledger_pb(&ledger, &cur)),
                    }))
                },
            )
            .await
    }

    async fn reverse_ledger(
        &self,
        request: Request<pb::ReverseLedgerRequest>,
    ) -> Result<Response<pb::ReverseLedgerResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_VOID)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "ReverseLedger",
                &req.request_id,
                &req,
                || async {
                    let ledger_id = c::require_name(&req.name, "ledgers")?;
                    c::require_non_empty(&req.reason, "reason")?;
                    let ledger = svc::create_ledger_reversal(
                        &self.pool,
                        ledger_id,
                        auth.user_id,
                        LedgerReversalRequest {
                            reason: req.reason.clone(),
                            notes: req.notes.clone(),
                        },
                    )
                    .await
                    .map_err(to_status)?;
                    let cur = self.currency().await?;
                    self.publish_change();
                    Ok(Response::new(pb::ReverseLedgerResponse {
                        ledger: Some(ledger_pb(&ledger, &cur)),
                    }))
                },
            )
            .await
    }

    async fn list_ledger_payments(
        &self,
        request: Request<pb::ListLedgerPaymentsRequest>,
    ) -> Result<Response<pb::ListLedgerPaymentsResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let ledger_id = c::require_name(&request.into_inner().name, "ledgers")?;
        let payments = svc::get_ledger_payments(&self.pool, ledger_id)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        Ok(Response::new(pb::ListLedgerPaymentsResponse {
            payments: payments
                .iter()
                .map(|p| ledger_payment_pb(p, &cur))
                .collect(),
        }))
    }

    async fn get_ledger_payments_batch(
        &self,
        request: Request<pb::GetLedgerPaymentsBatchRequest>,
    ) -> Result<Response<pb::GetLedgerPaymentsBatchResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_READ)
            .await
            .map_err(to_status)?;
        let names = request.into_inner().ledgers;
        let mut ids = Vec::with_capacity(names.len());
        for name in &names {
            ids.push(c::require_name(name, "ledgers")?.to_string());
        }
        let raw_ids = ids.join(",");
        let grouped = svc::get_ledger_payments_batch(&self.pool, &raw_ids)
            .await
            .map_err(to_status)?;
        let cur = self.currency().await?;
        let mut groups: Vec<pb::LedgerPaymentsGroup> = grouped
            .into_iter()
            .map(|(ledger_id, payments)| pb::LedgerPaymentsGroup {
                ledger: c::ledger_name(ledger_id),
                payments: payments
                    .iter()
                    .map(|p| ledger_payment_pb(p, &cur))
                    .collect(),
            })
            .collect();
        groups.sort_by(|a, b| a.ledger.cmp(&b.ledger));
        Ok(Response::new(pb::GetLedgerPaymentsBatchResponse { groups }))
    }

    async fn create_ledger_payment(
        &self,
        request: Request<pb::CreateLedgerPaymentRequest>,
    ) -> Result<Response<pb::CreateLedgerPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_CREATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let ledger_id = c::require_name(&req.ledger, "ledgers")?;
        c::require_non_empty(&req.payment_method, "payment_method")?;
        let cur = self.currency().await?;
        let amount = c::money_to_f64_checked(req.payment_amount.as_ref(), &cur)?
            .ok_or_else(|| Status::invalid_argument("payment_amount is required"))?;
        let payment = svc::create_ledger_payment(
            &self.pool,
            ledger_id,
            auth.user_id,
            CustomerLedgerPaymentRequest {
                payment_amount: amount,
                payment_method: req.payment_method,
                payment_reference: req.payment_reference,
                receipt_number: req.receipt_number,
                receipt_file_url: req.receipt_file_url,
                notes: req.notes,
                payment_date: req.payment_date,
                idempotency_key: req.idempotency_key,
            },
        )
        .await
        .map_err(to_status)?;
        self.publish_change();
        Ok(Response::new(pb::CreateLedgerPaymentResponse {
            payment: Some(ledger_payment_pb(&payment, &cur)),
        }))
    }

    async fn create_company_ledger_payment(
        &self,
        request: Request<pb::CreateCompanyLedgerPaymentRequest>,
    ) -> Result<Response<pb::CreateCompanyLedgerPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_CREATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        let cur = self.currency().await?;
        c::require_non_empty(&req.payment_method, "payment_method")?;
        let mut ledger_ids = Vec::with_capacity(req.ledgers.len());
        for name in &req.ledgers {
            ledger_ids.push(c::require_name(name, "ledgers")?);
        }
        let amount = c::money_to_f64_checked(req.payment_amount.as_ref(), &cur)?
            .ok_or_else(|| Status::invalid_argument("payment_amount is required"))?;
        let res = svc::create_company_ledger_payment(
            &self.pool,
            auth.user_id,
            CompanyLedgerPaymentRequest {
                ledger_ids,
                payment_amount: amount,
                payment_method: req.payment_method,
                payment_reference: req.payment_reference,
                receipt_number: req.receipt_number,
                notes: req.notes,
                payment_date: req.payment_date,
                idempotency_key: req.idempotency_key,
            },
        )
        .await
        .map_err(to_status)?;
        self.publish_change();
        Ok(Response::new(pb::CreateCompanyLedgerPaymentResponse {
            payments: res
                .payments
                .iter()
                .map(|p| ledger_payment_pb(p, &cur))
                .collect(),
            payment_amount: Some(c::money(&res.payment_amount, &cur)),
        }))
    }

    async fn update_ledger_payment(
        &self,
        request: Request<pb::UpdateLedgerPaymentRequest>,
    ) -> Result<Response<pb::UpdateLedgerPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_UPDATE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "UpdateLedgerPayment",
                &req.request_id,
                &req,
                || async {
                    let ledger_id = c::require_name(&req.ledger, "ledgers")?;
                    let payment_id = c::require_name(&req.name, "ledgerPayments")?;
                    let cur = self.currency().await?;
                    let payment_amount =
                        c::money_to_f64_checked(req.payment_amount.as_ref(), &cur)?;
                    let payment = svc::update_ledger_payment(
                        &self.pool,
                        ledger_id,
                        payment_id,
                        auth.user_id,
                        UpdateLedgerPaymentRequest {
                            payment_date: req.payment_date.clone(),
                            payment_amount,
                            payment_method: req.payment_method.clone(),
                            payment_reference: req.payment_reference.clone(),
                            notes: req.notes.clone(),
                        },
                    )
                    .await
                    .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::UpdateLedgerPaymentResponse {
                        payment: Some(ledger_payment_pb(&payment, &cur)),
                    }))
                },
            )
            .await
    }

    async fn delete_ledger_payment(
        &self,
        request: Request<pb::DeleteLedgerPaymentRequest>,
    ) -> Result<Response<pb::DeleteLedgerPaymentResponse>, Status> {
        let auth = authenticate(&self.pool, request.metadata()).await?;
        check_permission(&self.pool, auth.user_id, LEDGERS_MANAGE)
            .await
            .map_err(to_status)?;
        let req = request.into_inner();
        self.idem
            .run(
                auth.user_id,
                "DeleteLedgerPayment",
                &req.request_id,
                &req,
                || async {
                    let ledger_id = c::require_name(&req.ledger, "ledgers")?;
                    let payment_id = c::require_name(&req.name, "ledgerPayments")?;
                    svc::delete_ledger_payment(&self.pool, ledger_id, payment_id, auth.user_id)
                        .await
                        .map_err(to_status)?;
                    self.publish_change();
                    Ok(Response::new(pb::DeleteLedgerPaymentResponse {}))
                },
            )
            .await
    }
}
