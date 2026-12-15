//! Concierge service requests and wake-up call models.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestServiceRequest {
    pub id: i64,
    pub booking_id: i64,
    pub booking_number: Option<String>,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub guest_id: Option<i64>,
    pub guest_name: Option<String>,
    pub request_type: String,
    pub priority: String,
    pub subject: String,
    pub details: Option<String>,
    pub requested_for: Option<DateTime<Utc>>,
    pub status: String,
    pub assigned_to: Option<i64>,
    pub assigned_to_name: Option<String>,
    pub sla_due_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub staff_notes: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListServiceRequestsQuery {
    pub status: Option<String>,
    pub request_type: Option<String>,
    pub priority: Option<String>,
    pub booking_id: Option<i64>,
    pub room_id: Option<i64>,
    pub assigned_to: Option<i64>,
    pub source: Option<String>,
    pub overdue_only: Option<bool>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct GuestPortalServiceRequestsQuery {
    pub booking_id: Option<i64>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ServiceRequestListResponse {
    pub items: Vec<GuestServiceRequest>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceRequestInput {
    pub booking_id: i64,
    pub request_type: String,
    pub priority: Option<String>,
    pub subject: String,
    pub details: Option<String>,
    pub requested_for: Option<DateTime<Utc>>,
    pub assigned_to: Option<i64>,
    pub staff_notes: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct GuestCreateServiceRequestInput {
    pub booking_id: i64,
    pub request_type: String,
    pub priority: Option<String>,
    pub subject: String,
    pub details: Option<String>,
    pub requested_for: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateServiceRequestInput {
    pub priority: Option<String>,
    pub status: Option<String>,
    pub assigned_to: Option<i64>,
    pub clear_assignee: Option<bool>,
    pub staff_notes: Option<String>,
    pub requested_for: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
pub struct ServiceRequestPatch {
    pub priority: Option<String>,
    pub status: Option<String>,
    pub assigned_to: Option<i64>,
    pub clear_assignee: bool,
    pub staff_notes: Option<String>,
    pub requested_for: Option<DateTime<Utc>>,
    pub mark_completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeupCall {
    pub id: i64,
    pub booking_id: i64,
    pub booking_number: Option<String>,
    pub room_id: Option<i64>,
    pub room_number: Option<String>,
    pub guest_id: Option<i64>,
    pub guest_name: Option<String>,
    pub scheduled_for: DateTime<Utc>,
    pub status: String,
    pub notes: Option<String>,
    pub created_by: Option<i64>,
    pub completed_by: Option<i64>,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ListWakeupCallsQuery {
    pub status: Option<String>,
    pub booking_id: Option<i64>,
    pub room_id: Option<i64>,
    pub date: Option<NaiveDate>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct GuestPortalWakeupCallsQuery {
    pub booking_id: Option<i64>,
    pub include_cancelled: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct WakeupCallListResponse {
    pub items: Vec<WakeupCall>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateWakeupCallInput {
    pub booking_id: i64,
    pub scheduled_for: DateTime<Utc>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWakeupCallInput {
    pub scheduled_for: Option<DateTime<Utc>>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ConciergeSummary {
    pub requests_pending: i64,
    pub requests_acknowledged: i64,
    pub requests_in_progress: i64,
    pub requests_completed: i64,
    pub requests_cancelled: i64,
    pub requests_open: i64,
    pub requests_overdue: i64,
    pub wakeup_scheduled: i64,
    pub wakeup_triggered: i64,
    pub wakeup_snoozed: i64,
    pub wakeup_answered: i64,
    pub wakeup_missed: i64,
    pub wakeup_due_next_hour: i64,
}
