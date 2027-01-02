//! Room-related models

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::models::BookingWithDetails;

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Core room entity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Room {
    pub id: i64,
    pub room_number: String,
    pub room_type: String,
    pub price_per_night: Decimal,
    pub available: bool,
    pub status: Option<String>,
    pub description: Option<String>,
    pub max_occupancy: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub notes: Option<String>,

    pub is_smoking: Option<bool>,
    pub floor: Option<i32>,
    pub building: Option<String>,
    pub wing: Option<String>,
    pub bed_override: Option<String>,
    pub is_accessible: Option<bool>,
    pub has_view: Option<bool>,
    pub view_type: Option<String>,
    pub connecting_room_id: Option<i64>,
    pub last_cleaned_at: Option<DateTime<Utc>>,
    pub last_inspected_at: Option<DateTime<Utc>>,
    pub status_notes: Option<String>,
    pub custom_price: Option<Decimal>,
    pub is_active: Option<bool>,
}

/// Input for creating a room (full)
#[derive(Debug, Serialize, Deserialize)]
pub struct RoomCreateInput {
    pub room_number: String,
    pub room_type: String,
    pub room_type_id: Option<i64>,
    pub price_per_night: f64,
    pub custom_price: Option<f64>,
    pub description: Option<String>,
    pub max_occupancy: i32,
    pub floor: Option<i32>,
    pub building: Option<String>,
    #[serde(default)]
    pub wing: Option<String>,
    #[serde(default)]
    pub bed_override: Option<String>,
    pub is_accessible: Option<bool>,
    pub is_smoking: Option<bool>,
    #[serde(default)]
    pub has_view: Option<bool>,
    #[serde(default)]
    pub view_type: Option<String>,
    #[serde(default)]
    pub connecting_room_id: Option<i64>,
    #[serde(default)]
    pub notes: Option<String>,
    pub status: Option<String>,
}

/// Input for updating a room
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RoomUpdateInput {
    pub room_number: Option<String>,
    pub room_type: Option<String>,
    #[serde(default)]
    pub room_type_id: Option<i64>,
    pub price_per_night: Option<f64>,
    #[serde(default)]
    pub custom_price: Option<f64>,
    pub available: Option<bool>,
    pub description: Option<String>,
    pub max_occupancy: Option<i32>,
    pub notes: Option<String>,
    pub is_smoking: Option<bool>,
    #[serde(default)]
    pub floor: Option<i32>,
    #[serde(default)]
    pub building: Option<String>,
    #[serde(default)]
    pub wing: Option<String>,
    #[serde(default)]
    pub bed_override: Option<String>,
    #[serde(default)]
    pub is_accessible: Option<bool>,
    #[serde(default)]
    pub has_view: Option<bool>,
    #[serde(default)]
    pub view_type: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub connecting_room_id: Option<Option<i64>>,
    #[serde(default)]
    pub clear_connecting_room: Option<bool>,
    #[serde(default)]
    pub status_notes: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
}

/// Input for updating room status
#[derive(Debug, Serialize, Deserialize)]
pub struct RoomStatusUpdateInput {
    pub status: String,
    pub reason: Option<String>,
    pub notes: Option<String>,
    pub reserved_start_date: Option<String>,
    pub reserved_end_date: Option<String>,
    pub maintenance_start_date: Option<String>,
    pub maintenance_end_date: Option<String>,
    pub cleaning_start_date: Option<String>,
    pub cleaning_end_date: Option<String>,
    pub target_room_id: Option<i64>,
    pub booking_id: Option<i64>,
    pub guest_id: Option<i64>,
    pub reward_id: Option<i64>,
}

/// Room with detailed status information
#[derive(Debug, Serialize, Deserialize)]
pub struct RoomDetailedStatus {
    pub id: i64,
    pub room_number: String,
    pub room_type: String,
    pub status: String,
    pub available: bool,
    pub current_booking: Option<BookingWithDetails>,
    pub next_booking: Option<BookingWithDetails>,
    pub recent_events: Vec<RoomEvent>,
    pub maintenance_notes: Option<String>,
    pub last_maintenance_date: Option<DateTime<Utc>>,
    pub next_maintenance_date: Option<DateTime<Utc>>,
    pub reserved_start_date: Option<DateTime<Utc>>,
    pub reserved_end_date: Option<DateTime<Utc>>,
    pub maintenance_start_date: Option<DateTime<Utc>>,
    pub maintenance_end_date: Option<DateTime<Utc>>,
    pub cleaning_start_date: Option<DateTime<Utc>>,
    pub cleaning_end_date: Option<DateTime<Utc>>,
    pub target_room_id: Option<i64>,
    pub status_notes: Option<String>,
    pub floor: Option<i32>,
    pub building: Option<String>,
    pub wing: Option<String>,
    pub bed_override: Option<String>,
    pub is_accessible: Option<bool>,
    pub has_view: Option<bool>,
    pub view_type: Option<String>,
    pub connecting_room_id: Option<i64>,
    pub last_cleaned_at: Option<DateTime<Utc>>,
    pub last_inspected_at: Option<DateTime<Utc>>,
    pub custom_price: Option<Decimal>,
    pub is_active: Option<bool>,
    pub is_smoking: Option<bool>,
}

/// Room event (maintenance, cleaning, etc.)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RoomEvent {
    pub id: i64,
    pub room_id: i64,
    pub event_type: String,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub notes: Option<String>,
    pub scheduled_date: Option<DateTime<Utc>>,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

/// Input for creating a room event
#[derive(Debug, Serialize, Deserialize)]
pub struct RoomEventInput {
    pub event_type: String,
    pub notes: Option<String>,
    pub status: String,
    pub scheduled_date: Option<String>,
    pub priority: Option<String>,
}

/// Room with rating information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomWithRating {
    pub id: i64,
    pub room_number: String,
    pub room_type: String,
    pub room_type_code: Option<String>,
    pub price_per_night: Decimal,
    pub available: bool,
    pub status: Option<String>,
    pub description: Option<String>,
    pub max_occupancy: i32,
    pub maintenance_start_date: Option<DateTime<Utc>>,
    pub maintenance_end_date: Option<DateTime<Utc>>,
    pub cleaning_start_date: Option<DateTime<Utc>>,
    pub cleaning_end_date: Option<DateTime<Utc>>,
    pub reserved_start_date: Option<DateTime<Utc>>,
    pub reserved_end_date: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub average_rating: Option<f64>,
    pub review_count: Option<i64>,
    pub notes: Option<String>,

    pub is_smoking: Option<bool>,
    pub floor: Option<i32>,
    pub building: Option<String>,
    pub wing: Option<String>,
    pub bed_override: Option<String>,
    pub is_accessible: Option<bool>,
    pub has_view: Option<bool>,
    pub view_type: Option<String>,
    pub connecting_room_id: Option<i64>,
    pub last_cleaned_at: Option<DateTime<Utc>>,
    pub last_inspected_at: Option<DateTime<Utc>>,
    pub status_notes: Option<String>,
    pub custom_price: Option<Decimal>,
    pub is_active: Option<bool>,
}

/// Guest review for a room
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestReview {
    pub id: i64,
    pub guest_id: i64,
    pub guest_name: String,
    pub room_type_id: Option<i64>,
    pub overall_rating: Option<Decimal>,
    pub cleanliness_rating: Option<Decimal>,
    pub staff_rating: Option<Decimal>,
    pub facilities_rating: Option<Decimal>,
    pub value_rating: Option<Decimal>,
    pub location_rating: Option<Decimal>,
    pub title: Option<String>,
    pub review_text: Option<String>,
    pub pros: Option<String>,
    pub cons: Option<String>,
    pub recommend: Option<bool>,
    pub stay_type: Option<String>,
    pub is_verified: bool,
    pub helpful_count: i32,
    pub created_at: DateTime<Utc>,
}

/// Room type configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomType {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub description: Option<String>,
    pub base_price: Decimal,
    pub weekday_rate: Option<Decimal>,
    pub weekend_rate: Option<Decimal>,
    pub max_occupancy: i32,
    pub bed_type: Option<String>,
    pub bed_count: Option<i32>,
    pub allows_extra_bed: bool,
    pub max_extra_beds: i32,
    pub extra_bed_charge: Decimal,
    pub keycard_deposit_amount: Decimal,
    pub service_charge_percentage: Decimal,
    pub size_sqm: Option<Decimal>,
    pub size_sqft: Option<Decimal>,
    pub floor_range: Option<String>,
    pub features: Option<serde_json::Value>,
    pub is_active: bool,
    pub sort_order: i32,
    /// Public image URLs (e.g. `/uploads/room-types/<file>`); first is the cover.
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub image_captions: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Input for creating a room type
#[derive(Debug, Serialize, Deserialize)]
pub struct RoomTypeCreateInput {
    pub name: String,
    pub code: String,
    pub description: Option<String>,
    pub base_price: f64,
    pub weekday_rate: Option<f64>,
    pub weekend_rate: Option<f64>,
    pub max_occupancy: Option<i32>,
    pub bed_type: Option<String>,
    pub bed_count: Option<i32>,
    pub allows_extra_bed: Option<bool>,
    pub max_extra_beds: Option<i32>,
    pub extra_bed_charge: Option<f64>,
    #[serde(default)]
    pub keycard_deposit_amount: Option<f64>,
    #[serde(default)]
    pub service_charge_percentage: Option<f64>,
    #[serde(default)]
    pub size_sqm: Option<f64>,
    #[serde(default)]
    pub size_sqft: Option<f64>,
    #[serde(default)]
    pub floor_range: Option<String>,
    #[serde(default)]
    pub features: Option<serde_json::Value>,
    #[serde(default)]
    pub image_captions: Option<serde_json::Value>,
    pub sort_order: Option<i32>,
}

/// Input for updating a room type
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct RoomTypeUpdateInput {
    pub name: Option<String>,
    pub code: Option<String>,
    pub description: Option<String>,
    pub base_price: Option<f64>,
    pub weekday_rate: Option<f64>,
    pub weekend_rate: Option<f64>,
    pub max_occupancy: Option<i32>,
    pub bed_type: Option<String>,
    pub bed_count: Option<i32>,
    pub allows_extra_bed: Option<bool>,
    pub max_extra_beds: Option<i32>,
    pub extra_bed_charge: Option<f64>,
    #[serde(default)]
    pub keycard_deposit_amount: Option<f64>,
    #[serde(default)]
    pub service_charge_percentage: Option<f64>,
    #[serde(default)]
    pub size_sqm: Option<f64>,
    #[serde(default)]
    pub size_sqft: Option<f64>,
    #[serde(default)]
    pub floor_range: Option<String>,
    #[serde(default)]
    pub features: Option<serde_json::Value>,
    pub is_active: Option<bool>,
    pub sort_order: Option<i32>,
    /// Replaces the whole images list when present; omit to leave it untouched.
    pub images: Option<Vec<String>>,
    #[serde(default)]
    pub image_captions: Option<serde_json::Value>,
}

/// Room current occupancy (derived from active bookings - no manual input)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomCurrentOccupancy {
    pub room_id: i64,
    pub room_number: String,
    pub room_type_id: Option<i64>,
    pub room_type_name: Option<String>,
    pub max_occupancy: Option<i32>,
    pub room_status: Option<String>,
    pub current_adults: i32,
    pub current_children: i32,
    pub current_infants: i32,
    pub current_total_guests: i32,
    pub occupancy_percentage: Option<Decimal>,
    pub current_booking_id: Option<i64>,
    pub current_booking_number: Option<String>,
    pub current_guest_id: Option<i64>,
    pub check_in_date: Option<NaiveDate>,
    pub check_out_date: Option<NaiveDate>,
    pub is_occupied: bool,
}

/// Hotel-wide occupancy summary (calculated automatically)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotelOccupancySummary {
    pub total_rooms: i64,
    pub occupied_rooms: i64,
    pub available_rooms: i64,
    pub occupancy_rate: Option<Decimal>,
    pub total_adults: i64,
    pub total_children: i64,
    pub total_infants: i64,
    pub total_guests: i64,
    pub total_capacity: i64,
    pub guest_occupancy_rate: Option<Decimal>,
}

/// Occupancy by room type
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OccupancyByRoomType {
    pub room_type_id: Option<i64>,
    pub room_type_name: Option<String>,
    pub capacity_per_room: Option<i32>,
    pub total_rooms: i64,
    pub occupied_rooms: i64,
    pub room_occupancy_rate: Option<Decimal>,
    pub total_guests: i64,
    pub total_capacity: i64,
    pub guest_occupancy_rate: Option<Decimal>,
}

/// Room with occupancy (combined view)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomWithOccupancy {
    #[serde(flatten)]
    pub room: Room,
    pub current_adults: i32,
    pub current_children: i32,
    pub current_infants: i32,
    pub current_total_guests: i32,
    pub is_occupied: bool,
    pub current_booking_id: Option<i64>,
    pub current_guest_id: Option<i64>,
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for Room {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Room {
            id: row.try_get("id")?,
            room_number: row.try_get("room_number")?,
            room_type: row.try_get("room_type")?,
            price_per_night: { row.try_get("price_per_night")? },
            available: row.try_get("available")?,
            status: row.try_get("status")?,
            description: row.try_get("description")?,
            max_occupancy: row.try_get("max_occupancy")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            notes: row.try_get("notes")?,
            is_smoking: row.try_get("is_smoking")?,
            floor: row.try_get("floor").unwrap_or(None),
            building: row.try_get("building").unwrap_or(None),
            wing: row.try_get("wing").unwrap_or(None),
            bed_override: row.try_get("bed_override").unwrap_or(None),
            is_accessible: row.try_get("is_accessible").unwrap_or(None),
            has_view: row.try_get("has_view").unwrap_or(None),
            view_type: row.try_get("view_type").unwrap_or(None),
            connecting_room_id: row.try_get("connecting_room_id").unwrap_or(None),
            last_cleaned_at: row.try_get("last_cleaned_at").unwrap_or(None),
            last_inspected_at: row.try_get("last_inspected_at").unwrap_or(None),
            status_notes: row.try_get("status_notes").unwrap_or(None),
            custom_price: row.try_get("custom_price").unwrap_or(None),
            is_active: row.try_get("is_active").unwrap_or(None),
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for RoomWithRating {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(RoomWithRating {
            id: row.try_get("id")?,
            room_number: row.try_get("room_number")?,
            room_type: row.try_get("room_type")?,
            // Absent in queries that don't join room_types.code — treated as
            // unknown rather than an error (same contract as row_to_room_with_rating).
            room_type_code: row.try_get("room_type_code").unwrap_or(None),
            price_per_night: { row.try_get("price_per_night")? },
            available: row.try_get("available")?,
            status: row.try_get("status")?,
            description: row.try_get("description")?,
            max_occupancy: row.try_get("max_occupancy")?,
            maintenance_start_date: row.try_get("maintenance_start_date")?,
            maintenance_end_date: row.try_get("maintenance_end_date")?,
            cleaning_start_date: row.try_get("cleaning_start_date")?,
            cleaning_end_date: row.try_get("cleaning_end_date")?,
            reserved_start_date: row.try_get("reserved_start_date")?,
            reserved_end_date: row.try_get("reserved_end_date")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            average_rating: row.try_get("average_rating")?,
            review_count: row.try_get("review_count")?,
            notes: row.try_get("notes")?,
            is_smoking: row.try_get("is_smoking")?,
            floor: row.try_get("floor").unwrap_or(None),
            building: row.try_get("building").unwrap_or(None),
            wing: row.try_get("wing").unwrap_or(None),
            bed_override: row.try_get("bed_override").unwrap_or(None),
            is_accessible: row.try_get("is_accessible").unwrap_or(None),
            has_view: row.try_get("has_view").unwrap_or(None),
            view_type: row.try_get("view_type").unwrap_or(None),
            connecting_room_id: row.try_get("connecting_room_id").unwrap_or(None),
            last_cleaned_at: row.try_get("last_cleaned_at").unwrap_or(None),
            last_inspected_at: row.try_get("last_inspected_at").unwrap_or(None),
            status_notes: row.try_get("status_notes").unwrap_or(None),
            custom_price: row.try_get("custom_price").unwrap_or(None),
            is_active: row.try_get("is_active").unwrap_or(None),
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for GuestReview {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(GuestReview {
            id: row.try_get("id")?,
            guest_id: row.try_get("guest_id")?,
            guest_name: row.try_get("guest_name")?,
            room_type_id: row.try_get("room_type_id")?,
            overall_rating: { row.try_get("overall_rating")? },
            cleanliness_rating: { row.try_get("cleanliness_rating")? },
            staff_rating: { row.try_get("staff_rating")? },
            facilities_rating: { row.try_get("facilities_rating")? },
            value_rating: { row.try_get("value_rating")? },
            location_rating: { row.try_get("location_rating")? },
            title: row.try_get("title")?,
            review_text: row.try_get("review_text")?,
            pros: row.try_get("pros")?,
            cons: row.try_get("cons")?,
            recommend: row.try_get("recommend")?,
            stay_type: row.try_get("stay_type")?,
            is_verified: row.try_get("is_verified")?,
            helpful_count: row.try_get("helpful_count")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for RoomType {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(RoomType {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            code: row.try_get("code")?,
            description: row.try_get("description")?,
            base_price: { row.try_get("base_price")? },
            weekday_rate: { row.try_get("weekday_rate")? },
            weekend_rate: { row.try_get("weekend_rate")? },
            max_occupancy: row.try_get("max_occupancy")?,
            bed_type: row.try_get("bed_type")?,
            bed_count: row.try_get("bed_count")?,
            allows_extra_bed: row.try_get("allows_extra_bed")?,
            max_extra_beds: row.try_get("max_extra_beds")?,
            extra_bed_charge: { row.try_get("extra_bed_charge")? },
            keycard_deposit_amount: row
                .try_get::<Option<Decimal>, _>("keycard_deposit_amount")
                .ok()
                .flatten()
                .unwrap_or_default(),
            service_charge_percentage: row
                .try_get::<Option<Decimal>, _>("service_charge_percentage")
                .ok()
                .flatten()
                .unwrap_or_default(),
            size_sqm: row.try_get("size_sqm").unwrap_or(None),
            size_sqft: row.try_get("size_sqft").unwrap_or(None),
            floor_range: row.try_get("floor_range").unwrap_or(None),
            features: row.try_get("features").unwrap_or(None),
            is_active: row.try_get("is_active")?,
            sort_order: row.try_get("sort_order")?,
            // Lenient: queries that don't select `images` still map fine.
            images: row
                .try_get::<serde_json::Value, _>("images")
                .ok()
                .and_then(|v| serde_json::from_value::<Vec<String>>(v).ok())
                .unwrap_or_default(),
            image_captions: row
                .try_get::<serde_json::Value, _>("image_captions")
                .unwrap_or_else(|_| serde_json::json!({})),
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for RoomCurrentOccupancy {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(RoomCurrentOccupancy {
            room_id: row.try_get("room_id")?,
            room_number: row.try_get("room_number")?,
            room_type_id: row.try_get("room_type_id")?,
            room_type_name: row.try_get("room_type_name")?,
            max_occupancy: row.try_get("max_occupancy")?,
            room_status: row.try_get("room_status")?,
            current_adults: row.try_get("current_adults")?,
            current_children: row.try_get("current_children")?,
            current_infants: row.try_get("current_infants")?,
            current_total_guests: row.try_get("current_total_guests")?,
            occupancy_percentage: { row.try_get("occupancy_percentage")? },
            current_booking_id: row.try_get("current_booking_id")?,
            current_booking_number: row.try_get("current_booking_number")?,
            current_guest_id: row.try_get("current_guest_id")?,
            check_in_date: row.try_get("check_in_date")?,
            check_out_date: row.try_get("check_out_date")?,
            is_occupied: row.try_get("is_occupied")?,
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for HotelOccupancySummary {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(HotelOccupancySummary {
            total_rooms: row.try_get("total_rooms")?,
            occupied_rooms: row.try_get("occupied_rooms")?,
            available_rooms: row.try_get("available_rooms")?,
            occupancy_rate: { row.try_get("occupancy_rate")? },
            total_adults: row.try_get("total_adults")?,
            total_children: row.try_get("total_children")?,
            total_infants: row.try_get("total_infants")?,
            total_guests: row.try_get("total_guests")?,
            total_capacity: row.try_get("total_capacity")?,
            guest_occupancy_rate: { row.try_get("guest_occupancy_rate")? },
        })
    }
}

impl<'r> sqlx::FromRow<'r, crate::core::db::DbRow> for OccupancyByRoomType {
    fn from_row(row: &'r crate::core::db::DbRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(OccupancyByRoomType {
            room_type_id: row.try_get("room_type_id")?,
            room_type_name: row.try_get("room_type_name")?,
            capacity_per_room: row.try_get("capacity_per_room")?,
            total_rooms: row.try_get("total_rooms")?,
            occupied_rooms: row.try_get("occupied_rooms")?,
            room_occupancy_rate: { row.try_get("room_occupancy_rate")? },
            total_guests: row.try_get("total_guests")?,
            total_capacity: row.try_get("total_capacity")?,
            guest_occupancy_rate: { row.try_get("guest_occupancy_rate")? },
        })
    }
}

/// Date-bounded room block (OOO / OOS / renovation / management hold).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomBlock {
    pub id: i64,
    pub room_id: i64,
    pub block_type: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub reason: String,
    pub maintenance_ticket_id: Option<i64>,
    pub status: String,
    pub created_by: Option<i64>,
    pub released_by: Option<i64>,
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Room block enriched with room metadata and actor display names.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomBlockWithDetails {
    pub id: i64,
    pub room_id: i64,
    pub room_number: String,
    pub room_type: String,
    pub block_type: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub reason: String,
    pub maintenance_ticket_id: Option<i64>,
    pub status: String,
    pub created_by: Option<i64>,
    pub created_by_name: Option<String>,
    pub released_by: Option<i64>,
    pub released_by_name: Option<String>,
    pub released_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Request payload for creating a date-bounded room block.
#[derive(Debug, Deserialize)]
pub struct CreateRoomBlockInput {
    pub room_id: i64,
    pub block_type: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub reason: String,
    pub maintenance_ticket_id: Option<i64>,
}

/// Query filters for `GET /api/rooms/blocks`.
#[derive(Debug, Deserialize, Default)]
pub struct ListRoomBlocksQuery {
    pub room_id: Option<i64>,
    pub status: Option<String>,
    pub block_type: Option<String>,
    pub from_date: Option<NaiveDate>,
    pub to_date: Option<NaiveDate>,
}

/// Amenity catalog entry
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Amenity {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub is_paid: bool,
    pub price: Option<Decimal>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, Default)]
pub struct AmenityListQuery {
    #[serde(default)]
    pub include_inactive: Option<bool>,
    pub category: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AmenityCreateInput {
    pub name: String,
    pub category: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub is_paid: Option<bool>,
    pub price: Option<f64>,
    #[serde(default)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub struct AmenityUpdateInput {
    pub name: Option<String>,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub is_paid: Option<bool>,
    pub price: Option<f64>,
    pub is_active: Option<bool>,
}

/// Amenity linked to a room type
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RoomTypeAmenity {
    pub amenity_id: i64,
    pub name: String,
    pub category: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub is_paid: bool,
    pub price: Option<Decimal>,
    pub is_active: bool,
    pub is_complimentary: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct RoomTypeAmenityItemInput {
    pub amenity_id: i64,
    #[serde(default = "default_true")]
    pub is_complimentary: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ReplaceRoomTypeAmenitiesInput {
    Wrapped {
        amenities: Vec<RoomTypeAmenityItemInput>,
    },
    Ids {
        amenity_ids: Vec<i64>,
    },
    List(Vec<RoomTypeAmenityItemInput>),
}

impl ReplaceRoomTypeAmenitiesInput {
    pub fn into_items(self) -> Vec<RoomTypeAmenityItemInput> {
        match self {
            Self::Wrapped { amenities } => amenities,
            Self::Ids { amenity_ids } => amenity_ids
                .into_iter()
                .map(|amenity_id| RoomTypeAmenityItemInput {
                    amenity_id,
                    is_complimentary: true,
                })
                .collect(),
            Self::List(items) => items,
        }
    }
}

/// Direct room-level amenity override row (`room_amenities`)
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RoomAmenityOverride {
    pub amenity_id: i64,
    pub name: String,
    pub category: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub is_paid: bool,
    pub price: Option<Decimal>,
    pub is_active: bool,
    pub is_complimentary: bool,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Merged effective amenity for a room (room-type base + room-level override)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectiveRoomAmenity {
    pub amenity_id: i64,
    pub name: String,
    pub category: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub is_paid: bool,
    pub price: Option<Decimal>,
    pub is_active: bool,
    pub is_complimentary: bool,
    pub notes: Option<String>,
    pub source: String,
    pub inherited_from_room_type: bool,
    pub has_room_override: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomAmenitiesResponse {
    pub room_id: i64,
    pub room_type_id: i64,
    pub base_amenities: Vec<RoomTypeAmenity>,
    pub room_overrides: Vec<RoomAmenityOverride>,
    pub effective_amenities: Vec<EffectiveRoomAmenity>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RoomAmenityItemInput {
    pub amenity_id: i64,
    #[serde(default = "default_true")]
    pub is_complimentary: bool,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ReplaceRoomAmenitiesInput {
    Wrapped {
        amenities: Vec<RoomAmenityItemInput>,
    },
    Ids {
        amenity_ids: Vec<i64>,
    },
    List(Vec<RoomAmenityItemInput>),
}

impl ReplaceRoomAmenitiesInput {
    pub fn into_items(self) -> Vec<RoomAmenityItemInput> {
        match self {
            Self::Wrapped { amenities } => amenities,
            Self::Ids { amenity_ids } => amenity_ids
                .into_iter()
                .map(|amenity_id| RoomAmenityItemInput {
                    amenity_id,
                    is_complimentary: true,
                    notes: None,
                })
                .collect(),
            Self::List(items) => items,
        }
    }
}

/// Input for `POST /api/rooms/bulk-status`
#[derive(Debug, Deserialize)]
pub struct BulkRoomStatusInput {
    pub room_ids: Vec<i64>,
    pub status: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BulkRoomStatusFailure {
    pub room_id: i64,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BulkRoomStatusResult {
    pub status: String,
    pub succeeded: Vec<i64>,
    pub failed: Vec<BulkRoomStatusFailure>,
}
