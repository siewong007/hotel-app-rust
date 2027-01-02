//! `ApiError` → `tonic::Status` rendering with google.rpc error details.
//!
//! The REST side of the codebase renders [`ApiError`] into HTTP status codes;
//! this is the gRPC renderer for the same enum. Variant→code mapping is
//! fixed here so both transports express identical error semantics. Detail
//! payloads use `google.rpc` types via tonic-types so structured clients
//! (Connect-ES, grpcurl) can read `ErrorInfo`/`BadRequest`/`RetryInfo`
//! without parsing message strings.

use std::collections::HashMap;
use std::time::Duration;

use tonic::{Code, Status};
use tonic_types::{ErrorDetails, StatusExt};

use crate::core::error::ApiError;

/// Domain reported in `google.rpc.ErrorInfo`. `hotel.local` is a private
/// identifier, not a resolvable hostname — it names the service boundary for
/// clients aggregating errors from multiple backends.
const DOMAIN: &str = "hotel.local";

fn info(reason: &str) -> ErrorDetails {
    ErrorDetails::with_error_info(reason, DOMAIN, HashMap::new())
}

fn polish_message(raw: &str, fallback: &str) -> String {
    let mut msg = raw.trim();
    for prefix in [
        "Error: ",
        "Bad request: ",
        "Bad Request: ",
        "Internal error: ",
        "Database error: ",
        "Conflict: ",
        "Not found: ",
        "Unauthorized: ",
        "Forbidden: ",
    ] {
        if let Some(stripped) = msg.strip_prefix(prefix) {
            msg = stripped.trim();
        }
    }
    if msg.is_empty() {
        return fallback.to_string();
    }
    let mut out = String::with_capacity(msg.len() + 1);
    let mut chars = msg.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
        out.push_str(chars.as_str());
    }
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

pub fn to_status(err: ApiError) -> Status {
    match err {
        ApiError::Unauthorized(msg) => {
            Status::unauthenticated(polish_message(&msg, "You need to sign in to continue."))
        }
        ApiError::Forbidden(msg) => Status::permission_denied(polish_message(
            &msg,
            "You don't have permission to do that.",
        )),
        ApiError::NotFound(msg) => Status::not_found(polish_message(
            &msg,
            "We couldn't find what you were looking for.",
        )),
        ApiError::BadRequest(msg) => {
            let polished = polish_message(&msg, "That request couldn't be processed.");
            Status::with_error_details(
                Code::InvalidArgument,
                polished.clone(),
                ErrorDetails::with_bad_request_violation("", polished),
            )
        }
        ApiError::Conflict(msg) => Status::with_error_details(
            Code::AlreadyExists,
            polish_message(&msg, "That action conflicts with the current state."),
            info("CONFLICT"),
        ),
        ApiError::TooManyRequests(msg) => Status::with_error_details(
            Code::ResourceExhausted,
            polish_message(&msg, "Too many requests. Please slow down and try again."),
            ErrorDetails::with_retry_info(None),
        ),
        ApiError::TooManyRequestsRetryAfter(msg, secs) => Status::with_error_details(
            Code::ResourceExhausted,
            polish_message(&msg, "Too many requests. Please slow down and try again."),
            ErrorDetails::with_retry_info(Some(Duration::from_secs(secs))),
        ),
        ApiError::ServiceUnavailable(msg) => Status::unavailable(polish_message(
            &msg,
            "This service is temporarily unavailable.",
        )),
        ApiError::ProfileIncomplete(fields) => Status::with_error_details(
            Code::FailedPrecondition,
            "Profile is incomplete.",
            ErrorDetails::with_error_info(
                "PROFILE_INCOMPLETE",
                DOMAIN,
                fields
                    .into_iter()
                    .enumerate()
                    .map(|(i, f)| (format!("missing_field_{i}"), f))
                    .collect::<HashMap<String, String>>(),
            ),
        ),
        ApiError::TwoFactorEnrollmentRequired => Status::with_error_details(
            Code::FailedPrecondition,
            "Two-factor enrolment is required.",
            info("TWO_FACTOR_ENROLLMENT_REQUIRED"),
        ),
        // Sign-in only happens over REST; these exist so the mapping stays
        // total. The MFA token is never copied into a gRPC status.
        ApiError::TwoFactorRequired { .. } => Status::with_error_details(
            Code::Unauthenticated,
            "Two-factor authentication is required.",
            info("TWO_FACTOR_REQUIRED"),
        ),
        ApiError::TwoFactorInvalid { .. } => Status::with_error_details(
            Code::Unauthenticated,
            "Invalid two-factor code.",
            info("TWO_FACTOR_INVALID"),
        ),
        ApiError::TwoFactorExpired => Status::with_error_details(
            Code::Unauthenticated,
            "Two-factor challenge expired.",
            info("TWO_FACTOR_EXPIRED"),
        ),
        ApiError::GuestNameTaken => Status::with_error_details(
            Code::AlreadyExists,
            "Guest name is already taken.",
            info("GUEST_NAME_TAKEN"),
        ),
        ApiError::GroupRoomCheckedIn => Status::with_error_details(
            Code::FailedPrecondition,
            crate::core::error::GROUP_ROOM_CHECKED_IN_MESSAGE,
            info("GROUP_ROOM_CHECKED_IN"),
        ),
        ApiError::GroupBusy => Status::with_error_details(
            Code::Aborted,
            crate::core::error::GROUP_BUSY_MESSAGE,
            info("GROUP_BUSY"),
        ),
        ApiError::GroupPaid => Status::with_error_details(
            Code::FailedPrecondition,
            crate::core::error::GROUP_PAID_MESSAGE,
            info("GROUP_PAID"),
        ),
        ApiError::GroupOnePayment => Status::with_error_details(
            Code::FailedPrecondition,
            crate::core::error::GROUP_ONE_PAYMENT_MESSAGE,
            info("GROUP_ONE_PAYMENT"),
        ),
        ApiError::AutoCheckinBlocked {
            block_code,
            message,
        } => Status::with_error_details(
            Code::FailedPrecondition,
            polish_message(&message, "That request couldn't be processed."),
            info(&block_code),
        ),
        // A failed optimistic-concurrency precondition is gRPC's ABORTED:
        // the client should re-read and retry, and receives `conflicts` in ErrorInfo metadata.
        ApiError::StaleWrite { message, conflicts } => {
            let mut metadata = HashMap::new();
            if let Ok(serialized) = serde_json::to_string(&conflicts) {
                metadata.insert("conflicts".to_string(), serialized);
            }
            Status::with_error_details(
                Code::Aborted,
                polish_message(&message, "Someone else changed this since you loaded it."),
                ErrorDetails::with_error_info("STALE_WRITE", DOMAIN, metadata),
            )
        }
        // Internal failures keep REST's rule verbatim: a generic client-facing
        // message, never the underlying detail (which is logged server-side).
        ApiError::Database(msg) | ApiError::Internal(msg) => {
            log::error!("gRPC internal error: {msg}");
            Status::internal("An internal error occurred")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_status_polishes_messages_and_preserves_stale_write_conflicts() {
        let bad = to_status(ApiError::BadRequest("Bad request: missing field".into()));
        assert_eq!(bad.code(), Code::InvalidArgument);
        assert_eq!(bad.message(), "Missing field.");

        let stale = to_status(ApiError::StaleWrite {
            message: "Conflict: row changed".into(),
            conflicts: serde_json::json!([{"id": 42, "version": 3}]),
        });
        assert_eq!(stale.code(), Code::Aborted);
        assert_eq!(stale.message(), "Row changed.");
        let details = stale.get_error_details();
        let info = details.error_info().expect("ErrorInfo must be present");
        assert_eq!(info.reason, "STALE_WRITE");
        assert_eq!(
            info.metadata.get("conflicts").map(String::as_str),
            Some("[{\"id\":42,\"version\":3}]")
        );
    }
}
