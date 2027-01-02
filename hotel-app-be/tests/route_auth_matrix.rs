//! Source-level CI invariant test (A3): every registered REST endpoint and
//! every Tonic gRPC RPC must either enforce authentication/authorization/
//! cryptographic signature verification or appear in the explicitly audited
//! public/capability allowlist.
//!
//! Runs with zero database connection so accidentally dropping a permission or
//! auth check on any route fails CI immediately.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const GUARD_MARKERS: &[&str] = &[
    "RequirePermission<",
    "RequireStaffPermission<",
    "AuthenticatedUser",
    "require_permission_helper",
    "require_any_permission_helper",
    "require_auth",
    "require_guest_user",
    "require_guest_session",
    "require_booking_access",
    "verify_webhook_signature",
    "is_super_admin",
    "reject_guest_only",
    "extract_claims",
    "check_permission",
    "check_any_permission",
    "enforce_step_up",
    "require_step_up",
    "SEC_WEBSOCKET_PROTOCOL",
];

/// Every intentionally unauthenticated, login/bootstrap, or capability-token-only
/// route as `(module, path, route_handler_ref)`. Keeping this exact set pinned
/// guarantees both directions: no new unguarded route slips in silently, and no
/// stale allowlist entries linger after a refactor.
const EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES: &[(&str, &str, &str)] = &[
    // Auth & onboarding
    ("auth", "/auth/login", "login"),
    ("auth", "/auth/login/lookup", "login_lookup"),
    ("auth", "/auth/google", "google_login"),
    ("auth", "/auth/refresh", "refresh"),
    ("auth", "/auth/session-hint", "session_hint"),
    ("auth", "/auth/logout", "logout"),
    ("auth", "/auth/register", "register"),
    ("auth", "/auth/verify-email", "verify_email"),
    ("auth", "/auth/resend-verification", "resend_verification"),
    ("auth", "/auth/accept-invite", "accept_invite"),
    // Passkey login / 2FA challenge flows
    ("passkey", "/auth/passkey/login/start", "login_start"),
    ("passkey", "/auth/passkey/login/finish", "login_finish"),
    ("passkey", "/auth/passkey/2fa/start", "second_factor_start"),
    (
        "passkey",
        "/auth/passkey/2fa/finish",
        "second_factor_finish",
    ),
    // Public branding & code dictionaries
    ("settings", "/settings/public", "get_public_settings"),
    ("code_setup", "/codes/public", "get_public_codes"),
    // Public promotions catalogue
    (
        "promotions",
        "/promotions",
        "handlers::list_public_promotions_handler",
    ),
    (
        "promotions",
        "/promotions/{slug}",
        "handlers::get_public_promotion_handler",
    ),
    // Email unsubscribe capability token
    (
        "communications",
        "/communications/unsubscribe/{token}",
        "handlers::unsubscribe_view_handler",
    ),
    (
        "communications",
        "/communications/unsubscribe/{token}",
        "handlers::unsubscribe_apply_handler",
    ),
    // iCal capability-token calendar export
    (
        "ical",
        "/ical/export/{token}",
        "handlers::export_feed_ics_handler",
    ),
    // Public website booking search/quote/reserve flow
    (
        "guest_booking",
        "/booking/offers",
        "handlers::public_search_handler",
    ),
    (
        "guest_booking",
        "/booking/room-types",
        "handlers::public_room_types_handler",
    ),
    (
        "guest_booking",
        "/booking/quote",
        "handlers::public_quote_handler",
    ),
    (
        "guest_booking",
        "/booking/reservations",
        "handlers::public_create_booking_handler",
    ),
    (
        "guest_booking",
        "/booking/group-quote",
        "handlers::public_group_quote_handler",
    ),
    (
        "guest_booking",
        "/booking/group-reservations",
        "handlers::public_create_group_booking_handler",
    ),
    // Public guest-selectable services catalogue
    (
        "services",
        "/booking/services",
        "handlers::list_public_services_handler",
    ),
    // Emailed single-use payment recovery capability token
    (
        "payment_retry",
        "/booking/recover-payment/{token}",
        "handlers::view_recovery_handler",
    ),
    (
        "payment_retry",
        "/booking/recover-payment/{token}/bank-transfer",
        "handlers::recover_bank_transfer_handler",
    ),
    (
        "payment_retry",
        "/booking/recover-payment/{token}/paypal/create-order",
        "handlers::recover_paypal_create_order_handler",
    ),
    (
        "payment_retry",
        "/booking/recover-payment/{token}/paypal/capture",
        "handlers::recover_paypal_capture_handler",
    ),
    (
        "payment_retry",
        "/booking/recover-payment/{token}/payments/{payment_id}/receipt",
        "handlers::recover_upload_receipt_handler",
    ),
    // Guest portal verification, logout, and booking-access-token capability endpoints
    ("guest_portal", "/guest-portal/verify", "verify_booking"),
    (
        "guest_portal",
        "/guest-portal/booking",
        "get_booking_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/{token}",
        "get_booking",
    ),
    (
        "guest_portal",
        "/guest-portal/pre-checkin",
        "submit_precheckin_header",
    ),
    (
        "guest_portal",
        "/guest-portal/pre-checkin/{token}",
        "submit_precheckin",
    ),
    (
        "guest_portal",
        "/guest-portal/auto-checkin",
        "auto_checkin_header",
    ),
    (
        "guest_portal",
        "/guest-portal/auto-checkin/{token}",
        "auto_checkin",
    ),
    (
        "guest_portal",
        "/guest-portal/claim-account",
        "claim_account",
    ),
    ("guest_portal", "/guest-portal/logout", "handlers::logout"),
    (
        "guest_portal",
        "/guest-portal/booking/payments/bank-transfer",
        "token_bank_transfer_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/payments/{payment_id}/receipt",
        "token_upload_payment_receipt_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/payments/paypal/create-order",
        "token_paypal_create_order_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/payments/paypal/capture",
        "token_paypal_capture_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/{token}/payments/bank-transfer",
        "token_bank_transfer",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/group-payments/bank-transfer",
        "token_group_bank_transfer_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/group-payments/paypal/create-order",
        "token_group_paypal_create_order_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/group-payments/paypal/capture",
        "token_group_paypal_capture_header",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/{token}/payments/{payment_id}/receipt",
        "token_upload_payment_receipt",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/{token}/payments/paypal/create-order",
        "token_paypal_create_order",
    ),
    (
        "guest_portal",
        "/guest-portal/booking/{token}/payments/paypal/capture",
        "token_paypal_capture",
    ),
    // Public guest portal upcoming events feed
    (
        "events",
        "/guest-portal/events",
        "handlers::list_public_events_handler",
    ),
];

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn strip_line_comments(src: &str) -> String {
    src.lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_guard(text: &str) -> bool {
    GUARD_MARKERS.iter().any(|marker| text.contains(marker))
}

fn extract_balanced(src: &str, open_idx: usize, open_ch: char, close_ch: char) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, ch) in src[open_idx..].char_indices() {
        if ch == open_ch {
            depth += 1;
        } else if ch == close_ch {
            depth -= 1;
            if depth == 0 {
                return Some(open_idx + offset);
            }
        }
    }
    None
}

fn extract_fn_source<'a>(src: &'a str, fn_name: &str) -> Option<&'a str> {
    for needle in [
        format!("async fn {fn_name}("),
        format!("async fn {fn_name} ("),
        format!("fn {fn_name}("),
        format!("fn {fn_name} ("),
    ] {
        let mut search_from = 0usize;
        while let Some(rel) = src[search_from..].find(&needle) {
            let start = search_from + rel;
            let prev_ok = start == 0
                || src[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_');
            if prev_ok {
                let after_sig = start + needle.len() - 1;
                if let Some(paren_end) = extract_balanced(src, after_sig, '(', ')')
                    && let Some(brace_rel) = src[paren_end..].find('{')
                    && let Some(brace_end) = extract_balanced(src, paren_end + brace_rel, '{', '}')
                {
                    return Some(&src[start..=brace_end]);
                }
            }
            search_from = start + needle.len();
        }
    }
    None
}

fn extract_quoted_first_arg(call_args: &str) -> Option<&str> {
    let trimmed = call_args.trim_start();
    let rest = trimmed.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn extract_route_handlers(expr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        for method in ["get", "post", "put", "patch", "delete"] {
            if expr[i..].starts_with(method) {
                let prev_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let after = i + method.len();
                let next_ok = expr[after..].trim_start().starts_with('(');
                if prev_ok && next_ok {
                    let paren_start =
                        after + (expr[after..].len() - expr[after..].trim_start().len());
                    if let Some(paren_end) = extract_balanced(expr, paren_start, '(', ')') {
                        let inner = expr[paren_start + 1..paren_end].trim();
                        if !inner.is_empty() && !inner.contains('(') {
                            out.push(inner.to_string());
                        }
                    }
                }
            }
        }
        i += expr[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    out
}

fn extract_call_targets<'a>(body: &'a str, prefix: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = body[pos..].find(prefix) {
        let start = pos + rel + prefix.len();
        let name_end = body[start..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .map(|e| start + e)
            .unwrap_or(body.len());
        if name_end > start {
            out.push(&body[start..name_end]);
        }
        pos = name_end;
    }
    out
}

fn read_stripped(path: &Path) -> String {
    strip_line_comments(
        &fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display())),
    )
}

fn handler_is_guarded(
    src_dir: &Path,
    module: &str,
    routes_src: &str,
    handlers_src: &str,
    service_src: &str,
    handler_ref: &str,
) -> bool {
    let fn_name = handler_ref.rsplit("::").next().unwrap_or(handler_ref);

    // Direct cross-module route handler reference, e.g. `crate::modules::ekyc::portal::submit_handler`.
    if let Some(rest) = handler_ref.strip_prefix("crate::modules::") {
        let mut parts: Vec<&str> = rest.split("::").collect();
        if parts.len() >= 3 {
            let target_fn = parts.pop().unwrap_or("");
            let rel_mod = parts.join("/");
            let file = src_dir.join("modules").join(format!("{rel_mod}.rs"));
            if file.is_file() {
                let target_src = read_stripped(&file);
                if extract_fn_source(&target_src, target_fn).is_some_and(contains_guard) {
                    return true;
                }
            }
        }
    }

    let primary_body =
        if handler_ref.starts_with("handlers::") || handler_ref.starts_with("super::handlers::") {
            extract_fn_source(handlers_src, fn_name)
        } else {
            extract_fn_source(routes_src, fn_name)
        };

    let Some(body) = primary_body else {
        return false;
    };
    if contains_guard(body) {
        return true;
    }

    // One-hop into module `handlers::*`
    for target in extract_call_targets(body, "handlers::") {
        if let Some(hbody) = extract_fn_source(handlers_src, target)
            && contains_guard(hbody)
        {
            return true;
        }
        if let Some(hbody) = extract_fn_source(handlers_src, target) {
            for svc_prefix in ["room_service::", "service::", "svc::", "super::service::"] {
                for svc_fn in extract_call_targets(hbody, svc_prefix) {
                    if extract_fn_source(service_src, svc_fn).is_some_and(contains_guard) {
                        return true;
                    }
                }
            }
        }
    }

    // One-hop into same-module service or helper fns
    for svc_prefix in ["room_service::", "service::", "svc::", "super::service::"] {
        for svc_fn in extract_call_targets(body, svc_prefix) {
            if extract_fn_source(service_src, svc_fn).is_some_and(contains_guard) {
                return true;
            }
        }
    }
    for local_fn in body.match_indices('(').filter_map(|(paren_idx, _)| {
        let before = body[..paren_idx].trim_end();
        let ident_start = before
            .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .map(|i| i + 1)
            .unwrap_or(0);
        let ident = &before[ident_start..];
        (!ident.is_empty() && ident != fn_name).then_some(ident)
    }) {
        if extract_fn_source(routes_src, local_fn).is_some_and(contains_guard) {
            return true;
        }
    }

    // Cross-module delegation inside local route/handler wrapper
    for cm in extract_call_targets(body, "crate::modules::") {
        let _ = (cm, module);
    }

    false
}

#[test]
fn merged_modules_match_disk_routes() {
    let src_dir = crate_root().join("src");
    let mod_rs = read_stripped(&src_dir.join("routes/mod.rs"));

    let mut merged = BTreeSet::new();
    let prefix = "crate::modules::";
    let mut pos = 0usize;
    while let Some(rel) = mod_rs[pos..].find(prefix) {
        let start = pos + rel + prefix.len();
        if let Some(end) = mod_rs[start..].find("::routes::routes()") {
            let name = &mod_rs[start..start + end];
            if !name.contains(':') {
                merged.insert(name.to_string());
            }
        }
        pos = start;
    }

    let mut on_disk = BTreeSet::new();
    for entry in fs::read_dir(src_dir.join("modules")).expect("read src/modules") {
        let entry = entry.expect("dir entry");
        if entry.path().join("routes.rs").is_file() {
            on_disk.insert(entry.file_name().to_string_lossy().into_owned());
        }
    }

    assert_eq!(
        merged, on_disk,
        "modules merged in src/routes/mod.rs must match modules/*/routes.rs on disk"
    );
    assert!(
        merged.len() >= 40,
        "expected >= 40 merged modules, found {}",
        merged.len()
    );
}

#[test]
fn every_rest_route_is_guarded_or_explicitly_allowlisted() {
    let src_dir = crate_root().join("src");
    let mod_rs = read_stripped(&src_dir.join("routes/mod.rs"));

    let mut modules = BTreeSet::new();
    let mut pos = 0usize;
    let prefix = "crate::modules::";
    while let Some(rel) = mod_rs[pos..].find(prefix) {
        let start = pos + rel + prefix.len();
        if let Some(end) = mod_rs[start..].find("::routes::routes()") {
            let name = &mod_rs[start..start + end];
            if !name.contains(':') {
                modules.insert(name.to_string());
            }
        }
        pos = start;
    }

    let allowlist: HashSet<(&str, &str, &str)> = EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES
        .iter()
        .copied()
        .collect();
    assert_eq!(
        allowlist.len(),
        EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES.len(),
        "duplicate entries in EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES"
    );

    let mut seen_public = HashSet::<(String, String, String)>::new();
    let mut unguarded_unexpected = Vec::new();
    let mut total_routes = 0usize;

    for module in &modules {
        let mod_dir = src_dir.join("modules").join(module);
        let routes_src = read_stripped(&mod_dir.join("routes.rs"));
        let handlers_path = mod_dir.join("handlers.rs");
        let handlers_src = if handlers_path.is_file() {
            read_stripped(&handlers_path)
        } else {
            String::new()
        };
        let service_path = mod_dir.join("service.rs");
        let service_src = if service_path.is_file() {
            read_stripped(&service_path)
        } else {
            String::new()
        };

        let mut idx = 0usize;
        while let Some(rel) = routes_src[idx..].find(".route(") {
            let open_paren = idx + rel + ".route".len();
            let Some(close_paren) = extract_balanced(&routes_src, open_paren, '(', ')') else {
                idx = open_paren + 1;
                continue;
            };
            let call_inner = &routes_src[open_paren + 1..close_paren];
            if let Some(path) = extract_quoted_first_arg(call_inner)
                && let Some(comma) = call_inner.find(',')
            {
                let expr = &call_inner[comma + 1..];
                for handler_ref in extract_route_handlers(expr) {
                    total_routes += 1;
                    let key = (module.as_str(), path, handler_ref.as_str());
                    let guarded = handler_is_guarded(
                        &src_dir,
                        module,
                        &routes_src,
                        &handlers_src,
                        &service_src,
                        &handler_ref,
                    );
                    if allowlist.contains(&key) {
                        seen_public.insert((module.clone(), path.to_string(), handler_ref.clone()));
                    } else if !guarded {
                        unguarded_unexpected.push(format!("{module} :: {path} :: {handler_ref}"));
                    }
                }
            }
            idx = close_paren + 1;
        }
    }

    assert!(
        unguarded_unexpected.is_empty(),
        "Found {} REST route(s) without an auth/permission/signature guard or allowlist entry:\n  {}",
        unguarded_unexpected.len(),
        unguarded_unexpected.join("\n  ")
    );

    let stale: Vec<String> = EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES
        .iter()
        .filter(|(m, p, h)| !seen_public.contains(&(m.to_string(), p.to_string(), h.to_string())))
        .map(|(m, p, h)| format!("{m} :: {p} :: {h}"))
        .collect();
    assert!(
        stale.is_empty(),
        "Found {} stale entry/entries in EXPLICIT_PUBLIC_OR_CAPABILITY_ROUTES:\n  {}",
        stale.len(),
        stale.join("\n  ")
    );

    assert!(
        total_routes >= 450,
        "expected >= 450 audited REST route handlers, found {total_routes}"
    );
}

/// Explicit, pinned set of gRPC RPCs that delegate authorization directly to
/// an audited handler forwarding `auth.headers` (`rooms.rs`) or enforce
/// self-scoped / service-layer ownership checks (`guests.rs`) rather than
/// calling inline `check_permission`.
const GRPC_DELEGATED_OR_SELF_SCOPED_RPCS: &[&str] = &[
    // Self-scoped or service-enforced in `modules::guests::service` (matches REST):
    "guests.rs::list_guests",
    "guests.rs::get_guest_credits",
    "guests.rs::list_my_guests",
    "guests.rs::list_my_guests_with_credits",
    // Forward `auth.headers.clone()` into `room_service::*_handler` which
    // enforces `rooms:read` / `ROOM_OPERATIONS_READ` + `reject_guest_only`:
    "rooms.rs::get_room_detailed_status",
    "rooms.rs::list_room_occupancy",
    "rooms.rs::get_occupancy_summary",
    "rooms.rs::list_room_type_occupancy",
    "rooms.rs::list_rooms_with_occupancy",
    "rooms.rs::get_room_occupancy",
    "rooms.rs::get_room_type",
];

#[test]
fn every_grpc_rpc_enforces_authentication_and_authorization() {
    let grpc_dir = crate_root().join("src/grpc");
    let infra_files: HashSet<&str> = [
        "auth.rs",
        "convert.rs",
        "error.rs",
        "idempotency.rs",
        "mod.rs",
        "server.rs",
    ]
    .into_iter()
    .collect();

    let mut service_files = BTreeSet::new();
    for entry in fs::read_dir(&grpc_dir).expect("read src/grpc") {
        let name = entry
            .expect("dir entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if name.ends_with(".rs") && !infra_files.contains(name.as_str()) {
            service_files.insert(name);
        }
    }
    assert!(
        !service_files.is_empty(),
        "expected gRPC service files in src/grpc"
    );

    let expected_delegated: BTreeSet<&str> =
        GRPC_DELEGATED_OR_SELF_SCOPED_RPCS.iter().copied().collect();
    let mut observed_delegated = BTreeSet::new();
    let mut total_rpcs = 0usize;
    let mut unauthenticated = Vec::new();
    let mut unauthorized = Vec::new();

    for file_name in service_files {
        let src = read_stripped(&grpc_dir.join(&file_name));
        let mut pos = 0usize;
        while let Some(rel) = src[pos..].find("impl ") {
            let impl_start = pos + rel;
            let Some(brace_rel) = src[impl_start..].find('{') else {
                break;
            };
            let header = &src[impl_start..impl_start + brace_rel];
            let brace_idx = impl_start + brace_rel;
            let Some(brace_end) = extract_balanced(&src, brace_idx, '{', '}') else {
                break;
            };
            if header.contains(" for ") {
                let block = &src[brace_idx + 1..brace_end];
                let mut fn_pos = 0usize;
                while let Some(frel) = block[fn_pos..].find("async fn ") {
                    let fstart = fn_pos + frel;
                    let name_start = fstart + "async fn ".len();
                    let name_end = block[name_start..]
                        .find('(')
                        .map(|i| name_start + i)
                        .unwrap_or(name_start);
                    let rpc_name = block[name_start..name_end].trim();
                    let Some(fbrace_rel) = block[name_end..].find('{') else {
                        break;
                    };
                    let fbrace = name_end + fbrace_rel;
                    let Some(fend) = extract_balanced(block, fbrace, '{', '}') else {
                        break;
                    };
                    let body = &block[fbrace..=fend];
                    total_rpcs += 1;
                    let key = format!("{file_name}::{rpc_name}");

                    if !body.contains("authenticate") {
                        unauthenticated.push(key.clone());
                    }

                    let has_inline_authz = body.contains("check_permission")
                        || body.contains("check_any_permission")
                        || body.contains("require_permission")
                        || body.contains("reject_guest_only");

                    if !has_inline_authz {
                        if let Some(&pinned) = expected_delegated.get(key.as_str()) {
                            observed_delegated.insert(pinned);
                            if file_name == "rooms.rs" {
                                assert!(
                                    body.contains("room_service::")
                                        && body.contains("auth.headers"),
                                    "delegated room RPC {key} must forward auth.headers into room_service::*"
                                );
                            }
                        } else {
                            unauthorized.push(key);
                        }
                    }

                    fn_pos = fend + 1;
                }
            }
            pos = brace_end + 1;
        }
    }

    assert!(
        unauthenticated.is_empty(),
        "Found gRPC RPC(s) missing authenticate():\n  {}",
        unauthenticated.join("\n  ")
    );
    assert!(
        unauthorized.is_empty(),
        "Found gRPC RPC(s) missing authorization guard:\n  {}",
        unauthorized.join("\n  ")
    );
    assert_eq!(
        observed_delegated, expected_delegated,
        "Delegated/self-scoped gRPC allowlist drifted from source"
    );
    assert_eq!(total_rpcs, 96, "expected 96 Tonic RPCs across 8 services");
}
