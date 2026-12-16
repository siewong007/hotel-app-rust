use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::Row;

use super::models::{
    BeoAllotmentSummary, BeoCompanySummary, BeoGuestSummary, EventLineItem, EventListQuery,
    EventTask, EventVenue, EventsSummary, HotelEvent, PostEventToLedgerResponse, PublicGuestEvent,
    VenueListQuery,
};
use crate::core::db::{DbPool, DbRow, DbTransaction, decimal_to_db, opt_decimal_to_db};
use crate::core::error::ApiError;
use crate::core::sql_compat::{current_date, current_timestamp};
use crate::models::row_mappers::{get_bool, get_decimal, get_opt_decimal};
use crate::param;
use crate::utils::sanitization::Sanitizer;

const VENUE_SELECT: &str = r#"
    SELECT id, code, name, venue_type, floor, location, area_sqm,
           capacities_json, hourly_rate, half_day_rate, full_day_rate,
           amenities_json, status, notes, created_by, updated_by,
           created_at, updated_at
    FROM event_venues
"#;

const EVENT_SELECT: &str = r#"
    SELECT e.id, e.event_code, e.title, e.event_type, e.venue_id,
           v.code AS venue_code, v.name AS venue_name, v.location AS venue_location,
           e.start_at, e.end_at, e.setup_minutes, e.teardown_minutes,
           e.expected_attendees, e.guaranteed_attendees, e.setup_style, e.status,
           e.organizer_name, e.organizer_email, e.organizer_phone,
           e.company_id, c.company_name,
           e.guest_id,
           COALESCE(NULLIF(TRIM(CONCAT_WS(' ', g.first_name, g.last_name)), ''), g.nick_name) AS guest_name,
           e.allotment_id, a.allotment_code, a.name AS allotment_name,
           e.venue_fee, e.packages_total, e.tax_amount, e.total_amount,
           e.deposit_amount, e.paid_amount, e.currency, e.ledger_id,
           e.is_public_guest_event, e.public_description,
           e.av_notes, e.dietary_notes, e.internal_notes,
           e.created_by, e.updated_by, e.created_at, e.updated_at
    FROM hotel_events e
    JOIN event_venues v ON v.id = e.venue_id
    LEFT JOIN companies c ON c.id = e.company_id
    LEFT JOIN guests g ON g.id = e.guest_id
    LEFT JOIN room_allotments a ON a.id = e.allotment_id
"#;

const LINE_ITEM_SELECT: &str = r#"
    SELECT id, event_id, category, description, quantity, unit_price,
           tax_amount, total_price, notes, sort_order, created_at, updated_at
    FROM event_line_items
"#;

const TASK_SELECT: &str = r#"
    SELECT t.id, t.event_id, t.title, t.department, t.due_at, t.assigned_to,
           COALESCE(NULLIF(TRIM(u.full_name), ''), u.username) AS assigned_to_name,
           t.status, t.notes, t.completed_at, t.created_by,
           t.created_at, t.updated_at
    FROM event_tasks t
    LEFT JOIN users u ON u.id = t.assigned_to
"#;

fn req_ts(row: &DbRow, col: &str) -> DateTime<Utc> {
    row.try_get(col).unwrap_or_else(|_| Utc::now())
}

fn venue_from_row(row: &DbRow) -> EventVenue {
    EventVenue {
        id: row.try_get("id").unwrap_or_default(),
        code: row.try_get("code").unwrap_or_default(),
        name: row.try_get("name").unwrap_or_default(),
        venue_type: row.try_get("venue_type").unwrap_or_default(),
        floor: row.try_get("floor").ok().flatten(),
        location: row.try_get("location").ok().flatten(),
        area_sqm: get_opt_decimal(row, "area_sqm"),
        capacities_json: row
            .try_get("capacities_json")
            .unwrap_or_else(|_| serde_json::json!({})),
        hourly_rate: get_decimal(row, "hourly_rate"),
        half_day_rate: get_decimal(row, "half_day_rate"),
        full_day_rate: get_decimal(row, "full_day_rate"),
        amenities_json: row
            .try_get("amenities_json")
            .unwrap_or_else(|_| serde_json::json!([])),
        status: row.try_get("status").unwrap_or_default(),
        notes: row.try_get("notes").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        updated_by: row.try_get("updated_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

fn event_from_row(row: &DbRow) -> HotelEvent {
    HotelEvent {
        id: row.try_get("id").unwrap_or_default(),
        event_code: row.try_get("event_code").unwrap_or_default(),
        title: row.try_get("title").unwrap_or_default(),
        event_type: row.try_get("event_type").unwrap_or_default(),
        venue_id: row.try_get("venue_id").unwrap_or_default(),
        venue_code: row.try_get("venue_code").ok().flatten(),
        venue_name: row.try_get("venue_name").ok().flatten(),
        venue_location: row.try_get("venue_location").ok().flatten(),
        start_at: req_ts(row, "start_at"),
        end_at: req_ts(row, "end_at"),
        setup_minutes: row.try_get("setup_minutes").unwrap_or(0),
        teardown_minutes: row.try_get("teardown_minutes").unwrap_or(0),
        expected_attendees: row.try_get("expected_attendees").unwrap_or(1),
        guaranteed_attendees: row.try_get("guaranteed_attendees").ok().flatten(),
        setup_style: row.try_get("setup_style").unwrap_or_default(),
        status: row.try_get("status").unwrap_or_default(),
        organizer_name: row.try_get("organizer_name").ok().flatten(),
        organizer_email: row.try_get("organizer_email").ok().flatten(),
        organizer_phone: row.try_get("organizer_phone").ok().flatten(),
        company_id: row.try_get("company_id").ok().flatten(),
        company_name: row.try_get("company_name").ok().flatten(),
        guest_id: row.try_get("guest_id").ok().flatten(),
        guest_name: row.try_get("guest_name").ok().flatten(),
        allotment_id: row.try_get("allotment_id").ok().flatten(),
        allotment_code: row.try_get("allotment_code").ok().flatten(),
        allotment_name: row.try_get("allotment_name").ok().flatten(),
        venue_fee: get_decimal(row, "venue_fee"),
        packages_total: get_decimal(row, "packages_total"),
        tax_amount: get_decimal(row, "tax_amount"),
        total_amount: get_decimal(row, "total_amount"),
        deposit_amount: get_decimal(row, "deposit_amount"),
        paid_amount: get_decimal(row, "paid_amount"),
        currency: row
            .try_get("currency")
            .unwrap_or_else(|_| "MYR".to_string()),
        ledger_id: row.try_get("ledger_id").ok().flatten(),
        is_public_guest_event: get_bool(row, "is_public_guest_event"),
        public_description: row.try_get("public_description").ok().flatten(),
        av_notes: row.try_get("av_notes").ok().flatten(),
        dietary_notes: row.try_get("dietary_notes").ok().flatten(),
        internal_notes: row.try_get("internal_notes").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        updated_by: row.try_get("updated_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

fn line_item_from_row(row: &DbRow) -> EventLineItem {
    EventLineItem {
        id: row.try_get("id").unwrap_or_default(),
        event_id: row.try_get("event_id").unwrap_or_default(),
        category: row.try_get("category").unwrap_or_default(),
        description: row.try_get("description").unwrap_or_default(),
        quantity: get_decimal(row, "quantity"),
        unit_price: get_decimal(row, "unit_price"),
        tax_amount: get_decimal(row, "tax_amount"),
        total_price: get_decimal(row, "total_price"),
        notes: row.try_get("notes").ok().flatten(),
        sort_order: row.try_get("sort_order").unwrap_or(0),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

fn task_from_row(row: &DbRow) -> EventTask {
    EventTask {
        id: row.try_get("id").unwrap_or_default(),
        event_id: row.try_get("event_id").unwrap_or_default(),
        title: row.try_get("title").unwrap_or_default(),
        department: row.try_get("department").unwrap_or_default(),
        due_at: row.try_get("due_at").ok().flatten(),
        assigned_to: row.try_get("assigned_to").ok().flatten(),
        assigned_to_name: row.try_get("assigned_to_name").ok().flatten(),
        status: row.try_get("status").unwrap_or_default(),
        notes: row.try_get("notes").ok().flatten(),
        completed_at: row.try_get("completed_at").ok().flatten(),
        created_by: row.try_get("created_by").ok().flatten(),
        created_at: req_ts(row, "created_at"),
        updated_at: req_ts(row, "updated_at"),
    }
}

pub struct VenueParams<'a> {
    pub code: &'a str,
    pub name: &'a str,
    pub venue_type: &'a str,
    pub floor: Option<&'a str>,
    pub location: Option<&'a str>,
    pub area_sqm: Option<Decimal>,
    pub capacities_json: &'a Value,
    pub hourly_rate: Decimal,
    pub half_day_rate: Decimal,
    pub full_day_rate: Decimal,
    pub amenities_json: &'a Value,
    pub status: &'a str,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct InsertEventParams<'a> {
    pub event_code: &'a str,
    pub title: &'a str,
    pub event_type: &'a str,
    pub venue_id: i64,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub setup_minutes: i32,
    pub teardown_minutes: i32,
    pub expected_attendees: i32,
    pub guaranteed_attendees: Option<i32>,
    pub setup_style: &'a str,
    pub status: &'a str,
    pub organizer_name: Option<&'a str>,
    pub organizer_email: Option<&'a str>,
    pub organizer_phone: Option<&'a str>,
    pub company_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub allotment_id: Option<i64>,
    pub venue_fee: Decimal,
    pub deposit_amount: Decimal,
    pub paid_amount: Decimal,
    pub currency: Option<&'a str>,
    pub is_public_guest_event: bool,
    pub public_description: Option<&'a str>,
    pub av_notes: Option<&'a str>,
    pub dietary_notes: Option<&'a str>,
    pub internal_notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct UpdateEventParams<'a> {
    pub title: &'a str,
    pub event_type: &'a str,
    pub venue_id: i64,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub setup_minutes: i32,
    pub teardown_minutes: i32,
    pub expected_attendees: i32,
    pub guaranteed_attendees: Option<i32>,
    pub setup_style: &'a str,
    pub status: &'a str,
    pub organizer_name: Option<&'a str>,
    pub organizer_email: Option<&'a str>,
    pub organizer_phone: Option<&'a str>,
    pub company_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub allotment_id: Option<i64>,
    pub venue_fee: Decimal,
    pub deposit_amount: Decimal,
    pub paid_amount: Decimal,
    pub currency: &'a str,
    pub is_public_guest_event: bool,
    pub public_description: Option<&'a str>,
    pub av_notes: Option<&'a str>,
    pub dietary_notes: Option<&'a str>,
    pub internal_notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct LineItemParams<'a> {
    pub category: &'a str,
    pub description: &'a str,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub tax_amount: Decimal,
    pub total_price: Decimal,
    pub notes: Option<&'a str>,
    pub sort_order: i32,
}

pub struct TaskParams<'a> {
    pub title: &'a str,
    pub department: &'a str,
    pub due_at: Option<DateTime<Utc>>,
    pub assigned_to: Option<i64>,
    pub status: &'a str,
    pub notes: Option<&'a str>,
    pub actor_id: i64,
}

pub struct CompanyBillingRow {
    pub company_name: String,
    pub registration_number: Option<String>,
    pub contact_person: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub billing_address: Option<String>,
    pub billing_city: Option<String>,
    pub billing_state: Option<String>,
    pub billing_postal_code: Option<String>,
    pub billing_country: Option<String>,
    pub payment_terms_days: Option<i32>,
}

pub struct EventsRepository;

impl EventsRepository {
    // -------------------------------------------------------------------------
    // Existence / reference checks
    // -------------------------------------------------------------------------

    pub async fn venue_code_exists(
        pool: &DbPool,
        code: &str,
        exclude_id: Option<i64>,
    ) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM event_venues WHERE code = {p1} AND ({p2}::bigint IS NULL OR id <> {p2}))",
            p1 = param!(1),
            p2 = param!(2),
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .bind(exclude_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn venue_has_events(pool: &DbPool, venue_id: i64) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM hotel_events WHERE venue_id = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(venue_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn event_code_exists_tx(
        tx: &mut DbTransaction<'_>,
        code: &str,
    ) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM hotel_events WHERE event_code = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(code)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn company_exists(pool: &DbPool, company_id: i64) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM companies WHERE id = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(company_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn guest_exists(pool: &DbPool, guest_id: i64) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM guests WHERE id = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(guest_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn allotment_exists(pool: &DbPool, allotment_id: i64) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM room_allotments WHERE id = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(allotment_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    pub async fn user_exists(pool: &DbPool, user_id: i64) -> Result<bool, ApiError> {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id = {})",
            param!(1)
        );
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(&*sql))
            .bind(user_id)
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)
    }

    // -------------------------------------------------------------------------
    // Venues
    // -------------------------------------------------------------------------

    pub async fn list_venues(
        pool: &DbPool,
        query: &VenueListQuery,
    ) -> Result<Vec<EventVenue>, ApiError> {
        let search_like = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let sql = format!(
            "{VENUE_SELECT}
             WHERE ({p1}::text IS NULL OR status = {p1})
               AND ({p2}::text IS NULL OR venue_type = {p2})
               AND ({p3}::text IS NULL OR code ILIKE {p3} ESCAPE '\\' OR name ILIKE {p3} ESCAPE '\\' OR COALESCE(location, '') ILIKE {p3} ESCAPE '\\')
             ORDER BY name ASC, id ASC",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.status.as_deref())
            .bind(query.venue_type.as_deref())
            .bind(search_like.as_deref())
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(venue_from_row).collect())
    }

    pub async fn find_venue_by_id(pool: &DbPool, id: i64) -> Result<Option<EventVenue>, ApiError> {
        let sql = format!("{VENUE_SELECT} WHERE id = {}", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(venue_from_row))
    }

    pub async fn insert_venue_tx(
        tx: &mut DbTransaction<'_>,
        p: VenueParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO event_venues
                (code, name, venue_type, floor, location, area_sqm,
                 capacities_json, hourly_rate, half_day_rate, full_day_rate,
                 amenities_json, status, notes, created_by, updated_by)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {})
             RETURNING id",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            param!(9),
            param!(10),
            param!(11),
            param!(12),
            param!(13),
            param!(14),
            param!(15),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(p.code)
            .bind(p.name)
            .bind(p.venue_type)
            .bind(p.floor)
            .bind(p.location)
            .bind(opt_decimal_to_db(p.area_sqm))
            .bind(p.capacities_json)
            .bind(decimal_to_db(p.hourly_rate))
            .bind(decimal_to_db(p.half_day_rate))
            .bind(decimal_to_db(p.full_day_rate))
            .bind(p.amenities_json)
            .bind(p.status)
            .bind(p.notes)
            .bind(p.actor_id)
            .bind(p.actor_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_venue_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        p: VenueParams<'_>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE event_venues
             SET code = {}, name = {}, venue_type = {}, floor = {}, location = {},
                 area_sqm = {}, capacities_json = {}, hourly_rate = {}, half_day_rate = {},
                 full_day_rate = {}, amenities_json = {}, status = {}, notes = {},
                 updated_by = {}, updated_at = {}
             WHERE id = {}",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            param!(9),
            param!(10),
            param!(11),
            param!(12),
            param!(13),
            param!(14),
            current_timestamp(),
            param!(15),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(p.code)
            .bind(p.name)
            .bind(p.venue_type)
            .bind(p.floor)
            .bind(p.location)
            .bind(opt_decimal_to_db(p.area_sqm))
            .bind(p.capacities_json)
            .bind(decimal_to_db(p.hourly_rate))
            .bind(decimal_to_db(p.half_day_rate))
            .bind(decimal_to_db(p.full_day_rate))
            .bind(p.amenities_json)
            .bind(p.status)
            .bind(p.notes)
            .bind(p.actor_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_venue_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let sql = format!("DELETE FROM event_venues WHERE id = {}", param!(1));
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -------------------------------------------------------------------------
    // Events & Overlap Guard
    // -------------------------------------------------------------------------

    pub async fn list_events(
        pool: &DbPool,
        query: &EventListQuery,
    ) -> Result<Vec<HotelEvent>, ApiError> {
        let search_like = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", Sanitizer::escape_like_pattern(s)));

        let sql = format!(
            "{EVENT_SELECT}
             WHERE ({p1}::text IS NULL OR e.status = {p1})
               AND ({p2}::text IS NULL OR e.event_type = {p2})
               AND ({p3}::bigint IS NULL OR e.venue_id = {p3})
               AND ({p4}::bigint IS NULL OR e.company_id = {p4})
               AND ({p5}::bigint IS NULL OR e.guest_id = {p5})
               AND ({p6}::bigint IS NULL OR e.allotment_id = {p6})
               AND ({p7}::timestamptz IS NULL OR e.end_at >= {p7})
               AND ({p8}::timestamptz IS NULL OR e.start_at <= {p8})
               AND ({p9}::boolean IS NULL OR e.is_public_guest_event = {p9})
               AND ({p10}::text IS NULL OR e.event_code ILIKE {p10} ESCAPE '\\' OR e.title ILIKE {p10} ESCAPE '\\' OR COALESCE(e.organizer_name, '') ILIKE {p10} ESCAPE '\\')
             ORDER BY e.start_at ASC, e.id DESC",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
            p7 = param!(7),
            p8 = param!(8),
            p9 = param!(9),
            p10 = param!(10),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(query.status.as_deref())
            .bind(query.event_type.as_deref())
            .bind(query.venue_id)
            .bind(query.company_id)
            .bind(query.guest_id)
            .bind(query.allotment_id)
            .bind(query.from)
            .bind(query.to)
            .bind(query.is_public_guest_event)
            .bind(search_like.as_deref())
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(event_from_row).collect())
    }

    pub async fn summary(pool: &DbPool) -> Result<EventsSummary, ApiError> {
        let sql = format!(
            "SELECT
                (SELECT COUNT(*)::bigint FROM hotel_events) AS total_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'inquiry')::bigint FROM hotel_events) AS inquiry_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'tentative')::bigint FROM hotel_events) AS tentative_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'confirmed')::bigint FROM hotel_events) AS confirmed_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'in_progress')::bigint FROM hotel_events) AS in_progress_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'completed')::bigint FROM hotel_events) AS completed_events,
                (SELECT COUNT(*) FILTER (WHERE status = 'cancelled')::bigint FROM hotel_events) AS cancelled_events,
                (SELECT COUNT(*) FILTER (WHERE status <> 'cancelled' AND end_at >= {ts})::bigint FROM hotel_events) AS upcoming_events,
                (SELECT COALESCE(SUM(total_amount), 0)::numeric(12,2) FROM hotel_events WHERE status <> 'cancelled') AS total_revenue,
                (SELECT COALESCE(SUM(paid_amount), 0)::numeric(12,2) FROM hotel_events WHERE status <> 'cancelled') AS total_paid,
                (SELECT COUNT(*)::bigint FROM event_venues) AS total_venues,
                (SELECT COUNT(*) FILTER (WHERE status = 'active')::bigint FROM event_venues) AS active_venues",
            ts = current_timestamp(),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(EventsSummary {
            total_events: row.try_get("total_events").unwrap_or(0),
            inquiry_events: row.try_get("inquiry_events").unwrap_or(0),
            tentative_events: row.try_get("tentative_events").unwrap_or(0),
            confirmed_events: row.try_get("confirmed_events").unwrap_or(0),
            in_progress_events: row.try_get("in_progress_events").unwrap_or(0),
            completed_events: row.try_get("completed_events").unwrap_or(0),
            cancelled_events: row.try_get("cancelled_events").unwrap_or(0),
            upcoming_events: row.try_get("upcoming_events").unwrap_or(0),
            total_revenue: get_decimal(&row, "total_revenue"),
            total_paid: get_decimal(&row, "total_paid"),
            total_venues: row.try_get("total_venues").unwrap_or(0),
            active_venues: row.try_get("active_venues").unwrap_or(0),
        })
    }

    pub async fn find_event_by_id(pool: &DbPool, id: i64) -> Result<Option<HotelEvent>, ApiError> {
        let sql = format!("{EVENT_SELECT} WHERE e.id = {}", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(event_from_row))
    }

    pub async fn lock_event_for_update_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
    ) -> Result<Option<HotelEvent>, ApiError> {
        let sql = format!("{EVENT_SELECT} WHERE e.id = {} FOR UPDATE OF e", param!(1));
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(event_from_row))
    }

    pub async fn acquire_venue_lock_tx(
        tx: &mut DbTransaction<'_>,
        venue_id: i64,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "SELECT pg_advisory_xact_lock(9_301_000_000 + {})",
            param!(1)
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(venue_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn find_overlapping_event_tx(
        tx: &mut DbTransaction<'_>,
        venue_id: i64,
        start_at: DateTime<Utc>,
        end_at: DateTime<Utc>,
        setup_minutes: i32,
        teardown_minutes: i32,
        exclude_event_id: Option<i64>,
    ) -> Result<Option<(i64, String, String)>, ApiError> {
        let sql = format!(
            "SELECT id, event_code, title
             FROM hotel_events
             WHERE venue_id = {p1}
               AND status IN ('tentative', 'confirmed', 'in_progress')
               AND ({p6}::bigint IS NULL OR id <> {p6})
               AND tstzrange(
                     start_at - make_interval(mins => setup_minutes),
                     end_at + make_interval(mins => teardown_minutes),
                     '[)'
                   ) && tstzrange(
                     {p2} - make_interval(mins => {p4}),
                     {p3} + make_interval(mins => {p5}),
                     '[)'
                   )
             LIMIT 1",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(venue_id)
            .bind(start_at)
            .bind(end_at)
            .bind(setup_minutes)
            .bind(teardown_minutes)
            .bind(exclude_event_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;

        Ok(row.map(|r| {
            (
                r.try_get("id").unwrap_or_default(),
                r.try_get("event_code").unwrap_or_default(),
                r.try_get("title").unwrap_or_default(),
            )
        }))
    }

    pub async fn insert_event_tx(
        tx: &mut DbTransaction<'_>,
        p: InsertEventParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO hotel_events
                (event_code, title, event_type, venue_id, start_at, end_at,
                 setup_minutes, teardown_minutes, expected_attendees, guaranteed_attendees,
                 setup_style, status, organizer_name, organizer_email, organizer_phone,
                 company_id, guest_id, allotment_id,
                 venue_fee, packages_total, tax_amount, total_amount,
                 deposit_amount, paid_amount, currency,
                 is_public_guest_event, public_description, av_notes, dietary_notes, internal_notes,
                 created_by, updated_by)
             VALUES ({p1}, {p2}, {p3}, {p4}, {p5}, {p6},
                     {p7}, {p8}, {p9}, {p10},
                     {p11}, {p12}, {p13}, {p14}, {p15},
                     {p16}, {p17}, {p18},
                     {p19}, 0, 0, {p19},
                     {p20}, {p21}, COALESCE({p22}, public.hotel_currency()),
                     {p23}, {p24}, {p25}, {p26}, {p27},
                     {p28}, {p28})
             RETURNING id",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
            p7 = param!(7),
            p8 = param!(8),
            p9 = param!(9),
            p10 = param!(10),
            p11 = param!(11),
            p12 = param!(12),
            p13 = param!(13),
            p14 = param!(14),
            p15 = param!(15),
            p16 = param!(16),
            p17 = param!(17),
            p18 = param!(18),
            p19 = param!(19),
            p20 = param!(20),
            p21 = param!(21),
            p22 = param!(22),
            p23 = param!(23),
            p24 = param!(24),
            p25 = param!(25),
            p26 = param!(26),
            p27 = param!(27),
            p28 = param!(28),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(p.event_code)
            .bind(p.title)
            .bind(p.event_type)
            .bind(p.venue_id)
            .bind(p.start_at)
            .bind(p.end_at)
            .bind(p.setup_minutes)
            .bind(p.teardown_minutes)
            .bind(p.expected_attendees)
            .bind(p.guaranteed_attendees)
            .bind(p.setup_style)
            .bind(p.status)
            .bind(p.organizer_name)
            .bind(p.organizer_email)
            .bind(p.organizer_phone)
            .bind(p.company_id)
            .bind(p.guest_id)
            .bind(p.allotment_id)
            .bind(decimal_to_db(p.venue_fee))
            .bind(decimal_to_db(p.deposit_amount))
            .bind(decimal_to_db(p.paid_amount))
            .bind(p.currency)
            .bind(p.is_public_guest_event)
            .bind(p.public_description)
            .bind(p.av_notes)
            .bind(p.dietary_notes)
            .bind(p.internal_notes)
            .bind(p.actor_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_event_tx(
        tx: &mut DbTransaction<'_>,
        id: i64,
        p: UpdateEventParams<'_>,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE hotel_events
             SET title = {p1}, event_type = {p2}, venue_id = {p3},
                 start_at = {p4}, end_at = {p5},
                 setup_minutes = {p6}, teardown_minutes = {p7},
                 expected_attendees = {p8}, guaranteed_attendees = {p9},
                 setup_style = {p10}, status = {p11},
                 organizer_name = {p12}, organizer_email = {p13}, organizer_phone = {p14},
                 company_id = {p15}, guest_id = {p16}, allotment_id = {p17},
                 venue_fee = {p18}, deposit_amount = {p19}, paid_amount = {p20},
                 currency = {p21}, is_public_guest_event = {p22},
                 public_description = {p23}, av_notes = {p24},
                 dietary_notes = {p25}, internal_notes = {p26},
                 updated_by = {p27}, updated_at = {ts}
             WHERE id = {p28}",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
            p7 = param!(7),
            p8 = param!(8),
            p9 = param!(9),
            p10 = param!(10),
            p11 = param!(11),
            p12 = param!(12),
            p13 = param!(13),
            p14 = param!(14),
            p15 = param!(15),
            p16 = param!(16),
            p17 = param!(17),
            p18 = param!(18),
            p19 = param!(19),
            p20 = param!(20),
            p21 = param!(21),
            p22 = param!(22),
            p23 = param!(23),
            p24 = param!(24),
            p25 = param!(25),
            p26 = param!(26),
            p27 = param!(27),
            ts = current_timestamp(),
            p28 = param!(28),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(p.title)
            .bind(p.event_type)
            .bind(p.venue_id)
            .bind(p.start_at)
            .bind(p.end_at)
            .bind(p.setup_minutes)
            .bind(p.teardown_minutes)
            .bind(p.expected_attendees)
            .bind(p.guaranteed_attendees)
            .bind(p.setup_style)
            .bind(p.status)
            .bind(p.organizer_name)
            .bind(p.organizer_email)
            .bind(p.organizer_phone)
            .bind(p.company_id)
            .bind(p.guest_id)
            .bind(p.allotment_id)
            .bind(decimal_to_db(p.venue_fee))
            .bind(decimal_to_db(p.deposit_amount))
            .bind(decimal_to_db(p.paid_amount))
            .bind(p.currency)
            .bind(p.is_public_guest_event)
            .bind(p.public_description)
            .bind(p.av_notes)
            .bind(p.dietary_notes)
            .bind(p.internal_notes)
            .bind(p.actor_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn recalculate_event_totals_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        actor_id: i64,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE hotel_events e
             SET packages_total = agg.packages_total,
                 tax_amount = agg.tax_amount,
                 total_amount = e.venue_fee + agg.packages_total + agg.tax_amount,
                 updated_by = {p2},
                 updated_at = {ts}
             FROM (
                 SELECT COALESCE(SUM(total_price), 0)::numeric(12,2) AS packages_total,
                        COALESCE(SUM(tax_amount), 0)::numeric(12,2) AS tax_amount
                 FROM event_line_items
                 WHERE event_id = {p1}
             ) agg
             WHERE e.id = {p1}",
            p1 = param!(1),
            p2 = param!(2),
            ts = current_timestamp(),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(event_id)
            .bind(actor_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    pub async fn delete_event_tx(tx: &mut DbTransaction<'_>, id: i64) -> Result<bool, ApiError> {
        let sql = format!("DELETE FROM hotel_events WHERE id = {}", param!(1));
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -------------------------------------------------------------------------
    // Line Items
    // -------------------------------------------------------------------------

    pub async fn list_line_items(
        pool: &DbPool,
        event_id: i64,
    ) -> Result<Vec<EventLineItem>, ApiError> {
        let sql = format!(
            "{LINE_ITEM_SELECT} WHERE event_id = {} ORDER BY sort_order ASC, id ASC",
            param!(1)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(event_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(line_item_from_row).collect())
    }

    pub async fn find_line_item_by_id(
        pool: &DbPool,
        event_id: i64,
        item_id: i64,
    ) -> Result<Option<EventLineItem>, ApiError> {
        let sql = format!(
            "{LINE_ITEM_SELECT} WHERE id = {} AND event_id = {}",
            param!(1),
            param!(2),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(item_id)
            .bind(event_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(line_item_from_row))
    }

    pub async fn insert_line_item_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        p: LineItemParams<'_>,
    ) -> Result<i64, ApiError> {
        let sql = format!(
            "INSERT INTO event_line_items
                (event_id, category, description, quantity, unit_price, tax_amount, total_price, notes, sort_order)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {})
             RETURNING id",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            param!(9),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(event_id)
            .bind(p.category)
            .bind(p.description)
            .bind(decimal_to_db(p.quantity))
            .bind(decimal_to_db(p.unit_price))
            .bind(decimal_to_db(p.tax_amount))
            .bind(decimal_to_db(p.total_price))
            .bind(p.notes)
            .bind(p.sort_order)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_line_item_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        item_id: i64,
        p: LineItemParams<'_>,
    ) -> Result<bool, ApiError> {
        let sql = format!(
            "UPDATE event_line_items
             SET category = {}, description = {}, quantity = {}, unit_price = {},
                 tax_amount = {}, total_price = {}, notes = {}, sort_order = {},
                 updated_at = {}
             WHERE id = {} AND event_id = {}",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
            current_timestamp(),
            param!(9),
            param!(10),
        );
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(p.category)
            .bind(p.description)
            .bind(decimal_to_db(p.quantity))
            .bind(decimal_to_db(p.unit_price))
            .bind(decimal_to_db(p.tax_amount))
            .bind(decimal_to_db(p.total_price))
            .bind(p.notes)
            .bind(p.sort_order)
            .bind(item_id)
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn delete_line_item_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        item_id: i64,
    ) -> Result<bool, ApiError> {
        let sql = format!(
            "DELETE FROM event_line_items WHERE id = {} AND event_id = {}",
            param!(1),
            param!(2),
        );
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(item_id)
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -------------------------------------------------------------------------
    // Tasks
    // -------------------------------------------------------------------------

    pub async fn list_tasks(pool: &DbPool, event_id: i64) -> Result<Vec<EventTask>, ApiError> {
        let sql = format!(
            "{TASK_SELECT} WHERE t.event_id = {} ORDER BY t.due_at ASC NULLS LAST, t.id ASC",
            param!(1)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(event_id)
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(rows.iter().map(task_from_row).collect())
    }

    pub async fn find_task_by_id(
        pool: &DbPool,
        event_id: i64,
        task_id: i64,
    ) -> Result<Option<EventTask>, ApiError> {
        let sql = format!(
            "{TASK_SELECT} WHERE t.id = {} AND t.event_id = {}",
            param!(1),
            param!(2),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(task_id)
            .bind(event_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.as_ref().map(task_from_row))
    }

    pub async fn insert_task_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        p: TaskParams<'_>,
    ) -> Result<i64, ApiError> {
        let completed_expr = if p.status == "completed" {
            current_timestamp()
        } else {
            "NULL"
        };
        let sql = format!(
            "INSERT INTO event_tasks
                (event_id, title, department, due_at, assigned_to, status, notes, completed_at, created_by)
             VALUES ({}, {}, {}, {}, {}, {}, {}, {completed_expr}, {})
             RETURNING id",
            param!(1),
            param!(2),
            param!(3),
            param!(4),
            param!(5),
            param!(6),
            param!(7),
            param!(8),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(event_id)
            .bind(p.title)
            .bind(p.department)
            .bind(p.due_at)
            .bind(p.assigned_to)
            .bind(p.status)
            .bind(p.notes)
            .bind(p.actor_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn update_task_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        task_id: i64,
        p: TaskParams<'_>,
    ) -> Result<bool, ApiError> {
        let ts = current_timestamp();
        let sql = format!(
            "UPDATE event_tasks
             SET title = {p1},
                 department = {p2},
                 due_at = {p3},
                 assigned_to = {p4},
                 status = {p5},
                 notes = {p6},
                 completed_at = CASE
                     WHEN {p5} = 'completed' THEN COALESCE(completed_at, {ts})
                     ELSE NULL
                 END,
                 updated_at = {ts}
             WHERE id = {p7} AND event_id = {p8}",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
            p7 = param!(7),
            p8 = param!(8),
        );
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(p.title)
            .bind(p.department)
            .bind(p.due_at)
            .bind(p.assigned_to)
            .bind(p.status)
            .bind(p.notes)
            .bind(task_id)
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn delete_task_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        task_id: i64,
    ) -> Result<bool, ApiError> {
        let sql = format!(
            "DELETE FROM event_tasks WHERE id = {} AND event_id = {}",
            param!(1),
            param!(2),
        );
        let res = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(task_id)
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(res.rows_affected() > 0)
    }

    // -------------------------------------------------------------------------
    // BEO lookups & Ledger posting
    // -------------------------------------------------------------------------

    pub async fn find_beo_company(
        pool: &DbPool,
        company_id: i64,
    ) -> Result<Option<BeoCompanySummary>, ApiError> {
        let sql = format!(
            "SELECT id, company_name, registration_number, contact_person, contact_email, contact_phone
             FROM companies WHERE id = {}",
            param!(1),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(company_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| BeoCompanySummary {
            id: r.try_get("id").unwrap_or_default(),
            company_name: r.try_get("company_name").unwrap_or_default(),
            registration_number: r.try_get("registration_number").ok().flatten(),
            contact_person: r.try_get("contact_person").ok().flatten(),
            contact_email: r.try_get("contact_email").ok().flatten(),
            contact_phone: r.try_get("contact_phone").ok().flatten(),
        }))
    }

    pub async fn find_beo_guest(
        pool: &DbPool,
        guest_id: i64,
    ) -> Result<Option<BeoGuestSummary>, ApiError> {
        let sql = format!(
            "SELECT id, nick_name, first_name, last_name, email, phone, vip_status
             FROM guests WHERE id = {}",
            param!(1),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(guest_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| BeoGuestSummary {
            id: r.try_get("id").unwrap_or_default(),
            nick_name: r.try_get("nick_name").unwrap_or_default(),
            first_name: r.try_get("first_name").ok().flatten(),
            last_name: r.try_get("last_name").ok().flatten(),
            email: r.try_get("email").ok().flatten(),
            phone: r.try_get("phone").ok().flatten(),
            vip_status: r.try_get("vip_status").ok().flatten(),
        }))
    }

    pub async fn find_beo_allotment(
        pool: &DbPool,
        allotment_id: i64,
    ) -> Result<Option<BeoAllotmentSummary>, ApiError> {
        let sql = format!(
            "SELECT id, allotment_code, name, start_date, end_date,
                    rooms_blocked, rooms_picked_up,
                    GREATEST(rooms_blocked - rooms_picked_up, 0) AS rooms_remaining,
                    cutoff_date, status
             FROM room_allotments WHERE id = {}",
            param!(1),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(allotment_id)
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| BeoAllotmentSummary {
            id: r.try_get("id").unwrap_or_default(),
            allotment_code: r.try_get("allotment_code").unwrap_or_default(),
            name: r.try_get("name").unwrap_or_default(),
            start_date: r
                .try_get("start_date")
                .unwrap_or_else(|_| Utc::now().date_naive()),
            end_date: r
                .try_get("end_date")
                .unwrap_or_else(|_| Utc::now().date_naive()),
            rooms_blocked: r.try_get("rooms_blocked").unwrap_or(0),
            rooms_picked_up: r.try_get("rooms_picked_up").unwrap_or(0),
            rooms_remaining: r.try_get("rooms_remaining").unwrap_or(0),
            cutoff_date: r
                .try_get("cutoff_date")
                .unwrap_or_else(|_| Utc::now().date_naive()),
            status: r.try_get("status").unwrap_or_default(),
        }))
    }

    pub async fn find_company_billing_tx(
        tx: &mut DbTransaction<'_>,
        company_id: i64,
    ) -> Result<Option<CompanyBillingRow>, ApiError> {
        let sql = format!(
            "SELECT company_name, registration_number, contact_person, contact_email, contact_phone,
                    billing_address, billing_city, billing_state, billing_postal_code, billing_country,
                    payment_terms_days
             FROM companies WHERE id = {}",
            param!(1),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(company_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| CompanyBillingRow {
            company_name: r.try_get("company_name").unwrap_or_default(),
            registration_number: r.try_get("registration_number").ok().flatten(),
            contact_person: r.try_get("contact_person").ok().flatten(),
            contact_email: r.try_get("contact_email").ok().flatten(),
            contact_phone: r.try_get("contact_phone").ok().flatten(),
            billing_address: r.try_get("billing_address").ok().flatten(),
            billing_city: r.try_get("billing_city").ok().flatten(),
            billing_state: r.try_get("billing_state").ok().flatten(),
            billing_postal_code: r.try_get("billing_postal_code").ok().flatten(),
            billing_country: r.try_get("billing_country").ok().flatten(),
            payment_terms_days: r.try_get("payment_terms_days").ok().flatten(),
        }))
    }

    pub async fn find_ledger_posting_tx(
        tx: &mut DbTransaction<'_>,
        event: &HotelEvent,
        ledger_id: i64,
    ) -> Result<Option<PostEventToLedgerResponse>, ApiError> {
        let sql = format!(
            "SELECT id, invoice_number, amount, currency, folio_type, post_type,
                    expense_type, department_code, reference_number
             FROM customer_ledgers
             WHERE id = {}",
            param!(1),
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(ledger_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(row.map(|r| PostEventToLedgerResponse {
            event_id: event.id,
            event_code: event.event_code.clone(),
            ledger_id: r.try_get("id").unwrap_or(ledger_id),
            invoice_number: r.try_get("invoice_number").ok().flatten(),
            amount: get_decimal(&r, "amount"),
            currency: r
                .try_get("currency")
                .unwrap_or_else(|_| event.currency.clone()),
            folio_type: r
                .try_get("folio_type")
                .unwrap_or_else(|_| "city_ledger".to_string()),
            post_type: r
                .try_get("post_type")
                .unwrap_or_else(|_| "fnb_banquet".to_string()),
            expense_type: r
                .try_get("expense_type")
                .unwrap_or_else(|_| "conference".to_string()),
            department_code: r
                .try_get("department_code")
                .unwrap_or_else(|_| "FNB".to_string()),
            reference_number: r.try_get("reference_number").ok().flatten(),
            already_posted: true,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn insert_event_ledger_tx(
        tx: &mut DbTransaction<'_>,
        event: &HotelEvent,
        company_name: &str,
        company_reg: Option<&str>,
        contact_person: Option<&str>,
        contact_email: Option<&str>,
        contact_phone: Option<&str>,
        billing_address_line1: Option<&str>,
        billing_city: Option<&str>,
        billing_state: Option<&str>,
        billing_postal_code: Option<&str>,
        billing_country: Option<&str>,
        description: &str,
        invoice_number: &str,
        posting_date: NaiveDate,
        due_date: NaiveDate,
        folio_type: &str,
        notes: Option<&str>,
        actor_id: i64,
    ) -> Result<i64, ApiError> {
        let cd = current_date();
        let sql = format!(
            "INSERT INTO customer_ledgers (
                company_name, company_registration_number, contact_person,
                contact_email, contact_phone, billing_address_line1, billing_city,
                billing_state, billing_postal_code, billing_country, description,
                expense_type, amount, currency, status, paid_amount,
                booking_id, guest_id, invoice_number, invoice_date, due_date,
                notes, internal_notes, created_by, updated_by, cashier_id,
                folio_type, transaction_type, post_type, department_code,
                posting_date, transaction_date, reference_number,
                tax_amount, service_charge
             )
             VALUES (
                {p1}, {p2}, {p3},
                {p4}, {p5}, {p6}, {p7},
                {p8}, {p9}, COALESCE({p10}, 'Malaysia'), {p11},
                'conference', {p12}, {p13}, 'pending', 0,
                NULL, {p14}, {p15}, {p16}, {p17},
                {p18}, {p19}, {p20}, {p20}, {p20},
                {p21}, 'debit', 'fnb_banquet', 'FNB',
                COALESCE({p16}, {cd}), COALESCE({p16}, {cd}), {p22},
                {p23}, 0
             )
             RETURNING id",
            p1 = param!(1),
            p2 = param!(2),
            p3 = param!(3),
            p4 = param!(4),
            p5 = param!(5),
            p6 = param!(6),
            p7 = param!(7),
            p8 = param!(8),
            p9 = param!(9),
            p10 = param!(10),
            p11 = param!(11),
            p12 = param!(12),
            p13 = param!(13),
            p14 = param!(14),
            p15 = param!(15),
            p16 = param!(16),
            p17 = param!(17),
            p18 = param!(18),
            p19 = param!(19),
            p20 = param!(20),
            p21 = param!(21),
            p22 = param!(22),
            p23 = param!(23),
        );
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*sql))
            .bind(company_name)
            .bind(company_reg)
            .bind(contact_person)
            .bind(contact_email)
            .bind(contact_phone)
            .bind(billing_address_line1)
            .bind(billing_city)
            .bind(billing_state)
            .bind(billing_postal_code)
            .bind(billing_country)
            .bind(description)
            .bind(decimal_to_db(event.total_amount))
            .bind(&event.currency)
            .bind(event.guest_id)
            .bind(invoice_number)
            .bind(posting_date)
            .bind(due_date)
            .bind(notes)
            .bind(&event.internal_notes)
            .bind(actor_id)
            .bind(folio_type)
            .bind(&event.event_code)
            .bind(decimal_to_db(event.tax_amount))
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)
    }

    pub async fn link_event_ledger_tx(
        tx: &mut DbTransaction<'_>,
        event_id: i64,
        ledger_id: i64,
        actor_id: i64,
    ) -> Result<(), ApiError> {
        let sql = format!(
            "UPDATE hotel_events
             SET ledger_id = {p1}, updated_by = {p2}, updated_at = {ts}
             WHERE id = {p3}",
            p1 = param!(1),
            p2 = param!(2),
            ts = current_timestamp(),
            p3 = param!(3),
        );
        sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .bind(ledger_id)
            .bind(actor_id)
            .bind(event_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Public Guest Portal Events Feed
    // -------------------------------------------------------------------------

    pub async fn list_public_guest_events(
        pool: &DbPool,
    ) -> Result<Vec<PublicGuestEvent>, ApiError> {
        let sql = format!(
            "SELECT e.event_code, e.title, e.event_type,
                    v.name AS venue_name, v.location AS venue_location,
                    e.start_at, e.end_at, e.public_description
             FROM hotel_events e
             JOIN event_venues v ON v.id = e.venue_id
             WHERE e.is_public_guest_event = true
               AND e.status IN ('confirmed', 'in_progress')
               AND e.end_at >= {ts}
             ORDER BY e.start_at ASC, e.id ASC",
            ts = current_timestamp(),
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(&*sql))
            .fetch_all(pool)
            .await
            .map_err(ApiError::from)?;

        Ok(rows
            .into_iter()
            .map(|r| PublicGuestEvent {
                event_code: r.try_get("event_code").unwrap_or_default(),
                title: r.try_get("title").unwrap_or_default(),
                event_type: r.try_get("event_type").unwrap_or_default(),
                venue_name: r.try_get("venue_name").unwrap_or_default(),
                venue_location: r.try_get("venue_location").ok().flatten(),
                start_at: req_ts(&r, "start_at"),
                end_at: req_ts(&r, "end_at"),
                public_description: r.try_get("public_description").ok().flatten(),
            })
            .collect())
    }
}
