//! Assembles the tonic services into an `axum::Router` merged at the server
//! root — gRPC paths live at `/{package}.{Service}/{Method}` next to the
//! existing `/api/*` REST tree on the same port and process.
//!
//! - Each service is mounted at its canonical `/{NAME}/{*rest}` gRPC path (no
//!   `/api` prefix — that prefix is REST-only), exactly what
//!   `Routes::add_service` does internally. `Routes` itself is NOT used: its
//!   pre-set `unimplemented` fallback would merge into the app router and
//!   swallow every unrouted REST path.
//! - `GrpcWebLayer` wraps each service route individually so every service
//!   speaks native gRPC *and* Connect/gRPC-Web to the browser without an
//!   envoy sidecar. It must NOT wrap the router: `GrpcWebService` answers
//!   HTTP 400 to any non-grpc-web h1 request, and a layered router fallback
//!   would merge that 400 into every unrouted REST path.
//! - `tonic-health` and `tonic-reflection` (v1 + v1alpha) make grpcurl and
//!   Postman work out of the box.

use std::convert::Infallible;
use std::net::SocketAddr;

use axum::{
    Router,
    body::Body as AxumBody,
    extract::ConnectInfo,
    http::{HeaderMap, HeaderValue, Request, StatusCode, header::CONTENT_TYPE},
    middleware::Next,
    response::IntoResponse,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use tonic::{
    body::Body as GrpcBody,
    codegen::{Body as HttpBody, Bytes, http::Response},
    server::NamedService,
};
use tower::Service;

use super::bookings::BookingGrpc;
use super::guests::GuestGrpc;
use super::ledgers::LedgerGrpc;
use super::payments::PaymentGrpc;
use super::pb::hotel::bookings::v1::booking_service_server::BookingServiceServer;
use super::pb::hotel::guests::v1::guest_service_server::GuestServiceServer;
use super::pb::hotel::housekeeping::v1::housekeeping_service_server::HousekeepingServiceServer;
use super::pb::hotel::housekeeping::v1::maintenance_service_server::MaintenanceServiceServer;
use super::pb::hotel::ledgers::v1::ledger_service_server::LedgerServiceServer;
use super::pb::hotel::payments::v1::payment_service_server::PaymentServiceServer;
use super::pb::hotel::rooms::v1::room_service_server::RoomServiceServer;
use super::pb::hotel::rooms::v1::room_type_service_server::RoomTypeServiceServer;
use super::{housekeeping::HousekeepingGrpc, housekeeping::MaintenanceGrpc};
use super::{rooms::RoomGrpc, rooms::RoomTypeGrpc};
use crate::core::db::DbPool;
use crate::modules::guest_booking::availability::AvailabilityHub;
use crate::modules::realtime::hub::DataChangeHub;

/// File descriptor set emitted by build.rs — powers server reflection.
const DESCRIPTORS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hotel_descriptor.bin"));

/// Mounts one tonic service at `/{NAME}/{*rest}` — identical to
/// `Routes::add_service`, plus the per-service `GrpcWebLayer` that translates
/// grpc-web-text/grpc-web-proto to native gRPC (and vice versa). The layer
/// does the axum-Body → tonic-Body coercion itself, so no map_request here.
fn add_grpc_service<S, ResBody>(router: Router, svc: S) -> Router
where
    S: Service<Request<GrpcBody>, Response = Response<ResBody>, Error = Infallible>
        + NamedService
        + Clone
        + Send
        + Sync
        + 'static,
    S::Future: Send + 'static,
    ResBody: HttpBody<Data = Bytes> + Send + 'static,
    ResBody::Error: Into<Box<dyn std::error::Error + Send + Sync>> + std::fmt::Display,
{
    router.route_service(
        &format!("/{}/{{*rest}}", S::NAME),
        tower::ServiceBuilder::new()
            .layer(tonic_web::GrpcWebLayer::new())
            .service(svc),
    )
}

const MAX_GRPC_DECODE_BYTES: usize = 2 * 1024 * 1024;

fn grpc_rate_limited_response(
    req_headers: &HeaderMap,
    retry_after: u64,
) -> axum::response::Response {
    let message = format!("Too many gRPC requests. Please retry in {retry_after} seconds.");
    let content_type = req_headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let mut resp = if content_type.starts_with("application/grpc-web") {
        let is_text = content_type.starts_with("application/grpc-web-text");
        let trailer_str = format!("grpc-status: 8\r\ngrpc-message: {message}\r\n");
        let trailer_bytes = trailer_str.as_bytes();
        let len = trailer_bytes.len() as u32;
        let mut frame = Vec::with_capacity(5 + trailer_bytes.len());
        frame.push(0x80);
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(trailer_bytes);

        let (resp_ct, body_bytes) = if is_text {
            ("application/grpc-web-text", B64.encode(&frame).into_bytes())
        } else {
            ("application/grpc-web+proto", frame)
        };
        let mut r = axum::response::Response::new(AxumBody::from(body_bytes));
        *r.status_mut() = StatusCode::OK;
        r.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(resp_ct));
        r
    } else if content_type.starts_with("application/grpc") {
        let mut r = axum::response::Response::new(AxumBody::empty());
        *r.status_mut() = StatusCode::OK;
        r.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
        r.headers_mut().insert(
            axum::http::HeaderName::from_static("grpc-status"),
            HeaderValue::from_static("8"),
        );
        if let Ok(val) = HeaderValue::from_str(&message) {
            r.headers_mut()
                .insert(axum::http::HeaderName::from_static("grpc-message"), val);
        }
        r
    } else {
        (
            StatusCode::TOO_MANY_REQUESTS,
            axum::Json(serde_json::json!({ "error": message })),
        )
            .into_response()
    };

    if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
        resp.headers_mut()
            .insert(axum::http::header::RETRY_AFTER, val);
    }
    resp
}

async fn limit_grpc_ip(request: Request<AxumBody>, next: Next) -> axum::response::Response {
    if let Some(limiters) = request
        .extensions()
        .get::<crate::core::rate_limiter::RateLimiters>()
        .cloned()
        && let Some(ConnectInfo(peer_addr)) = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .copied()
    {
        let ip = crate::routes::extract_client_ip(request.headers(), peer_addr);
        let (allowed, retry_after) = limiters.grpc_ip.check_with_retry(ip).await;
        if !allowed {
            return grpc_rate_limited_response(request.headers(), retry_after);
        }
    }
    next.run(request).await
}

fn reflection_enabled() -> bool {
    if let Ok(flag) = std::env::var("GRPC_REFLECTION_ENABLED") {
        return matches!(
            flag.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        );
    }
    let env = std::env::var("APP_ENV")
        .or_else(|_| std::env::var("ENVIRONMENT"))
        .unwrap_or_else(|_| "development".to_string());
    matches!(
        env.trim().to_ascii_lowercase().as_str(),
        "development" | "dev"
    )
}

/// Builds the gRPC router merged into the top-level Axum router.
pub fn grpc_router(
    pool: DbPool,
    data_change_hub: DataChangeHub,
    availability_hub: AvailabilityHub,
) -> Router {
    let (health_reporter, health_service) = tonic_health::server::health_reporter();

    // Mark every domain service SERVING once the runtime is up (the reporter
    // is async; create_router itself is sync, so this is spawned).
    tokio::spawn(async move {
        health_reporter
            .set_serving::<RoomServiceServer<RoomGrpc>>()
            .await;
        health_reporter
            .set_serving::<RoomTypeServiceServer<RoomTypeGrpc>>()
            .await;
        health_reporter
            .set_serving::<HousekeepingServiceServer<HousekeepingGrpc>>()
            .await;
        health_reporter
            .set_serving::<MaintenanceServiceServer<MaintenanceGrpc>>()
            .await;
        health_reporter
            .set_serving::<GuestServiceServer<GuestGrpc>>()
            .await;
        health_reporter
            .set_serving::<LedgerServiceServer<LedgerGrpc>>()
            .await;
        health_reporter
            .set_serving::<PaymentServiceServer<PaymentGrpc>>()
            .await;
        health_reporter
            .set_serving::<BookingServiceServer<BookingGrpc>>()
            .await;
    });

    let router = Router::new();
    let router = add_grpc_service(router, health_service);
    let router = if reflection_enabled() {
        // Reflection v1 (current) + v1alpha (legacy grpcurl/Postman clients).
        let reflection_v1 = tonic_reflection::server::Builder::configure()
            .register_encoded_file_descriptor_set(DESCRIPTORS)
            .build_v1()
            .expect("reflection v1 build failed");
        let reflection_v1alpha = tonic_reflection::server::Builder::configure()
            .register_encoded_file_descriptor_set(DESCRIPTORS)
            .build_v1alpha()
            .expect("reflection v1alpha build failed");
        let router = add_grpc_service(router, reflection_v1);
        add_grpc_service(router, reflection_v1alpha)
    } else {
        router
    };
    let router = add_grpc_service(
        router,
        RoomServiceServer::new(RoomGrpc::with_hubs(
            pool.clone(),
            data_change_hub.clone(),
            availability_hub.clone(),
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        RoomTypeServiceServer::new(RoomTypeGrpc::with_hubs(
            pool.clone(),
            data_change_hub.clone(),
            availability_hub.clone(),
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        HousekeepingServiceServer::new(HousekeepingGrpc::with_hubs(
            pool.clone(),
            data_change_hub.clone(),
            availability_hub.clone(),
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        MaintenanceServiceServer::new(MaintenanceGrpc::with_hub(
            pool.clone(),
            data_change_hub.clone(),
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        GuestServiceServer::new(GuestGrpc::with_hub(pool.clone(), data_change_hub.clone()))
            .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        LedgerServiceServer::new(LedgerGrpc::with_hub(pool.clone(), data_change_hub.clone()))
            .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    let router = add_grpc_service(
        router,
        PaymentServiceServer::new(PaymentGrpc::with_hubs(
            pool.clone(),
            data_change_hub.clone(),
            availability_hub.clone(),
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    );
    add_grpc_service(
        router,
        BookingServiceServer::new(BookingGrpc::with_hubs(
            pool,
            data_change_hub,
            availability_hub,
        ))
        .max_decoding_message_size(MAX_GRPC_DECODE_BYTES),
    )
    .route_layer(axum::middleware::from_fn(limit_grpc_ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn grpc_rate_limited_response_matches_transport_framing() {
        let mut h_proto = HeaderMap::new();
        h_proto.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/grpc-web+proto"),
        );
        let r_proto = grpc_rate_limited_response(&h_proto, 15);
        assert_eq!(r_proto.status(), StatusCode::OK);
        assert_eq!(
            r_proto.headers().get(CONTENT_TYPE).unwrap(),
            "application/grpc-web+proto"
        );
        assert_eq!(
            r_proto
                .headers()
                .get(axum::http::header::RETRY_AFTER)
                .unwrap(),
            "15"
        );
        let bytes = axum::body::to_bytes(r_proto.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(bytes[0], 0x80);
        let text = String::from_utf8_lossy(&bytes[5..]);
        assert!(text.contains("grpc-status: 8"));

        let mut h_text = HeaderMap::new();
        h_text.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/grpc-web-text"),
        );
        let r_text = grpc_rate_limited_response(&h_text, 20);
        assert_eq!(r_text.status(), StatusCode::OK);
        assert_eq!(
            r_text.headers().get(CONTENT_TYPE).unwrap(),
            "application/grpc-web-text"
        );
        let b64_bytes = axum::body::to_bytes(r_text.into_body(), 4096)
            .await
            .unwrap();
        let decoded = B64.decode(&b64_bytes).unwrap();
        assert_eq!(decoded[0], 0x80);
        assert!(String::from_utf8_lossy(&decoded[5..]).contains("grpc-status: 8"));

        let mut h_native = HeaderMap::new();
        h_native.insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
        let r_native = grpc_rate_limited_response(&h_native, 30);
        assert_eq!(r_native.status(), StatusCode::OK);
        assert_eq!(r_native.headers().get("grpc-status").unwrap(), "8");

        let r_http = grpc_rate_limited_response(&HeaderMap::new(), 5);
        assert_eq!(r_http.status(), StatusCode::TOO_MANY_REQUESTS);
    }
}
