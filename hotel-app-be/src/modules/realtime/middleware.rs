use crate::modules::realtime::hub::DataChangeHub;
use axum::{
    extract::{Request, State},
    http::Method,
    middleware::Next,
    response::Response,
};

/// Maps a successful mutation's request path to the data domain it changed.
/// Mirrors `domainForApiPath` in the web client's `api/queryInvalidation.ts` —
/// the socket event carries the domain string verbatim, so both maps must
/// agree. Runs inside the `/api` nest, so the path arrives already stripped
/// of the `/api` prefix. Unmapped paths (auth, guest-portal, settings, ...)
/// return `None` and publish nothing.
fn domain_for_path(path: &str) -> Option<&'static str> {
    let first = path.split('/').find(|segment| !segment.is_empty())?;
    match first {
        "bookings" | "payments" | "invoices" | "services" | "complimentary" | "shifts"
        | "concierge" | "waitlist" => Some("bookings"),
        "guests" => Some("guests"),
        "rooms" | "room-types" | "room-type-prices" | "rates" | "allotments" | "ical" => {
            Some("rooms")
        }
        "ledgers" | "companies" => Some("ledgers"),
        "housekeeping" | "lost-and-found" => Some("housekeeping"),
        "maintenance" => Some("maintenance"),
        "utilities" => Some("utilities"),
        "events" => Some("events"),
        "night-audit" => Some("night-audit"),
        "settings" | "codes" | "number-sequences" | "tax-schedules" => Some("settings"),
        _ => None,
    }
}

/// After any successful mutating `/api/**` request, broadcast the changed
/// domain to every connected staff client so their TanStack Query caches
/// invalidate without polling. Read-only methods and failures publish
/// nothing — a failed mutation changed no data.
fn sanitize_origin_client_id(headers: &axum::http::HeaderMap) -> Option<String> {
    let raw = headers.get("x-client-tab-id")?.to_str().ok()?.trim();
    if raw.is_empty() || raw.len() > 64 || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(raw.to_string())
}

pub async fn publish_data_changes(
    State(hub): State<DataChangeHub>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let origin_client_id = sanitize_origin_client_id(request.headers());

    let response = next.run(request).await;

    if matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) && response.status().is_success()
        && let Some(domain) = domain_for_path(&path)
    {
        hub.publish_data_changed_with_origin(domain, origin_client_id);
    }

    response
}

#[cfg(test)]
mod tests {
    use super::domain_for_path;

    // The client treats the emitted string as a cache-invalidation domain; a
    // path slipping unmapped means that page never refreshes for other users.
    #[test]
    fn maps_mutation_paths_to_domains() {
        assert_eq!(domain_for_path("/bookings/5/check-in"), Some("bookings"));
        assert_eq!(
            domain_for_path("/payments/refund-deposit/3"),
            Some("bookings")
        );
        assert_eq!(domain_for_path("/invoices/9/send"), Some("bookings"));
        assert_eq!(domain_for_path("/guests/12"), Some("guests"));
        assert_eq!(domain_for_path("/rooms/4/status"), Some("rooms"));
        assert_eq!(domain_for_path("/room-types/2"), Some("rooms"));
        assert_eq!(domain_for_path("/room-type-prices/2"), Some("rooms"));
        assert_eq!(domain_for_path("/rates/1"), Some("rooms"));
        assert_eq!(domain_for_path("/ledgers/7/payments"), Some("ledgers"));
        assert_eq!(domain_for_path("/companies/3"), Some("ledgers"));
        assert_eq!(
            domain_for_path("/housekeeping/tasks/1"),
            Some("housekeeping")
        );
        assert_eq!(domain_for_path("/night-audit/run"), Some("night-audit"));
        assert_eq!(
            domain_for_path("/settings/seasonal_theme"),
            Some("settings")
        );
        assert_eq!(
            domain_for_path("/codes/groups/RATE_CODE/items"),
            Some("settings")
        );
        assert_eq!(
            domain_for_path("/number-sequences/INVOICE"),
            Some("settings")
        );
        assert_eq!(domain_for_path("/tax-schedules/1"), Some("settings"));
        assert_eq!(
            domain_for_path("/maintenance/tickets/1"),
            Some("maintenance")
        );
        assert_eq!(domain_for_path("/shifts/handovers"), Some("bookings"));
        assert_eq!(domain_for_path("/lost-and-found/1"), Some("housekeeping"));
        assert_eq!(domain_for_path("/concierge/requests"), Some("bookings"));
        assert_eq!(domain_for_path("/waitlist/4"), Some("bookings"));
        assert_eq!(domain_for_path("/allotments/2"), Some("rooms"));
        assert_eq!(domain_for_path("/ical/feeds"), Some("rooms"));
        assert_eq!(
            domain_for_path("/utilities/meters/1/readings"),
            Some("utilities")
        );
        assert_eq!(domain_for_path("/utilities/bills"), Some("utilities"));
        assert_eq!(domain_for_path("/events/4/line-items"), Some("events"));
        assert_eq!(domain_for_path("/events/venues"), Some("events"));
    }

    #[test]
    fn ignores_paths_without_a_data_domain() {
        assert_eq!(domain_for_path("/auth/login"), None);
        assert_eq!(domain_for_path("/guest-portal/bookings/1"), None);
        assert_eq!(domain_for_path("/updates/socket"), None);
        assert_eq!(domain_for_path("/"), None);
    }
}
