//! Global search workflow

use super::repository::SearchRepository;
use crate::core::auth::AuthService;
use crate::core::db::DbPool;
use crate::core::error::ApiError;
use crate::models::{GlobalSearchQuery, SearchGroup, SearchResponse};

pub async fn global_search(
    pool: &DbPool,
    user_id: i64,
    params: GlobalSearchQuery,
) -> Result<SearchResponse, ApiError> {
    crate::core::middleware::reject_guest_only(pool, user_id).await?;

    let query = params.q.unwrap_or_default().trim().to_string();
    if query.len() < 2 {
        return Ok(SearchResponse {
            query,
            groups: Vec::new(),
        });
    }

    let limit = params.limit.unwrap_or(6).clamp(1, 15);
    let wanted_types: Vec<String> = params
        .types
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            value
                .split(',')
                .map(|item| item.trim().to_lowercase())
                .collect()
        })
        .unwrap_or_default();

    let pattern = format!(
        "%{}%",
        crate::utils::sanitization::Sanitizer::escape_like_pattern(&query)
    );
    let want_bookings = wants_type(&wanted_types, "bookings");
    let want_guests = wants_type(&wanted_types, "guests");
    let want_ledgers = wants_type(&wanted_types, "ledgers");
    let want_rooms = wants_type(&wanted_types, "rooms");

    let (bookings_res, guests_res, ledgers_res, rooms_res) = tokio::try_join!(
        async {
            if want_bookings && can_read(pool, user_id, "bookings:read").await {
                SearchRepository::search_bookings(pool, &pattern, limit).await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if want_guests && can_read(pool, user_id, "guests:read").await {
                SearchRepository::search_guests(pool, &pattern, limit).await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if want_ledgers && can_read(pool, user_id, "ledgers:read").await {
                SearchRepository::search_ledgers(pool, &pattern, limit).await
            } else {
                Ok(Vec::new())
            }
        },
        async {
            if want_rooms && can_read(pool, user_id, "rooms:read").await {
                SearchRepository::search_rooms(pool, &pattern, limit).await
            } else {
                Ok(Vec::new())
            }
        },
    )?;

    let mut groups = Vec::new();
    if !bookings_res.is_empty() {
        groups.push(SearchGroup {
            r#type: "bookings".into(),
            label: "Bookings".into(),
            results: bookings_res,
        });
    }
    if !guests_res.is_empty() {
        groups.push(SearchGroup {
            r#type: "guests".into(),
            label: "Guests".into(),
            results: guests_res,
        });
    }
    if !ledgers_res.is_empty() {
        groups.push(SearchGroup {
            r#type: "ledgers".into(),
            label: "Ledger".into(),
            results: ledgers_res,
        });
    }
    if !rooms_res.is_empty() {
        groups.push(SearchGroup {
            r#type: "rooms".into(),
            label: "Rooms".into(),
            results: rooms_res,
        });
    }

    Ok(SearchResponse { query, groups })
}

fn wants_type(wanted_types: &[String], value: &str) -> bool {
    wanted_types.is_empty() || wanted_types.iter().any(|wanted| wanted == value)
}

async fn can_read(pool: &DbPool, user_id: i64, permission: &'static str) -> bool {
    AuthService::check_permission(pool, user_id, permission)
        .await
        .unwrap_or(false)
}
