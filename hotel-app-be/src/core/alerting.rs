//! External operational alerting webhook (Slack/Discord/ntfy/generic JSON).
//!
//! Sends bounded, deduplicated alert POSTs for critical operational failures
//! (job failures, failed automated night audit, PayPal webhook conflicts,
//! permanent email delivery failures) without blocking callers or leaking
//! webhook credentials into logs.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::core::config::{self, AlertWebhookConfig, AlertWebhookFormat, Environment};
use crate::core::error::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertSeverity {
    Critical,
    Warning,
    Info,
}

impl AlertSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "CRITICAL",
            Self::Warning => "WARNING",
            Self::Info => "INFO",
        }
    }
}

static ALERT_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .ok()
});

static COOLDOWN_MAP: LazyLock<Mutex<HashMap<String, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// True when `ip` targets loopback, RFC1918 private space, CGNAT (`100.64.0.0/10`),
/// link-local (`169.254.0.0/16` / `fe80::/10`), ULA (`fc00::/7`), unspecified, or multicast.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_ipv4(mapped);
            }
            is_forbidden_ipv6(v6)
        }
    }
}

fn is_forbidden_ipv4(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_this_net = octets[0] == 0;
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_multicast()
        || v4.is_broadcast()
        || is_cgnat
        || is_this_net
}

fn is_forbidden_ipv6(v6: Ipv6Addr) -> bool {
    let seg0 = v6.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_unicast_link_local = (seg0 & 0xffc0) == 0xfe80;
    v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_unicast_link_local
}

/// Static host/scheme validation shared by startup config check and runtime send.
pub fn validate_webhook_url_static(
    raw: &str,
    allow_dev_local: bool,
) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(raw.trim())
        .map_err(|_| "ALERT_WEBHOOK_URL must be a valid URL".to_string())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("ALERT_WEBHOOK_URL must not contain embedded credentials".to_string());
    }
    let Some(host) = parsed.host_str() else {
        return Err("ALERT_WEBHOOK_URL must include a hostname".to_string());
    };
    let lower_host = host.to_ascii_lowercase();

    if allow_dev_local {
        if parsed.scheme() != "https" && parsed.scheme() != "http" {
            return Err("ALERT_WEBHOOK_URL must use http or https".to_string());
        }
        return Ok(parsed);
    }

    if parsed.scheme() != "https" {
        return Err(
            "ALERT_WEBHOOK_URL must use https:// in non-development environments".to_string(),
        );
    }
    if matches!(
        lower_host.as_str(),
        "localhost" | "0.0.0.0" | "::1" | "[::1]"
    ) || lower_host.ends_with(".localhost")
        || lower_host.ends_with(".local")
        || lower_host.ends_with(".internal")
    {
        return Err(
            "ALERT_WEBHOOK_URL must not point to localhost or internal hostnames".to_string(),
        );
    }
    let bare = lower_host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err("ALERT_WEBHOOK_URL must not target loopback or private IP ranges".to_string());
    }
    Ok(parsed)
}

async fn validate_webhook_url_runtime(
    raw: &str,
    allow_dev_local: bool,
) -> Result<reqwest::Url, String> {
    let parsed = validate_webhook_url_static(raw, allow_dev_local)?;
    if allow_dev_local {
        return Ok(parsed);
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "ALERT_WEBHOOK_URL missing host".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(443);
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err("Refusing forbidden alert webhook IP address".to_string());
        }
        return Ok(parsed);
    }
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "Alert webhook hostname resolution failed".to_string())?;
    let mut resolved_any = false;
    for addr in addrs {
        resolved_any = true;
        if is_forbidden_ip(addr.ip()) {
            return Err(
                "Refusing alert webhook hostname resolving to private/internal IP".to_string(),
            );
        }
    }
    if !resolved_any {
        return Err("Alert webhook hostname resolved to zero addresses".to_string());
    }
    Ok(parsed)
}

pub fn format_payload(
    format: AlertWebhookFormat,
    severity: AlertSeverity,
    kind: &str,
    title: &str,
    detail: &str,
) -> serde_json::Value {
    let detail_trimmed: String = detail.chars().take(500).collect();
    let msg = format!(
        "[saliminn][{}][{}] {}: {}",
        severity.as_str(),
        kind,
        title,
        detail_trimmed
    );
    match format {
        AlertWebhookFormat::Text => serde_json::json!({ "text": msg }),
        AlertWebhookFormat::Discord => serde_json::json!({ "content": msg }),
    }
}

fn should_send_under_cooldown(
    map: &mut HashMap<String, Instant>,
    dedup_key: &str,
    cooldown: Duration,
    now: Instant,
) -> bool {
    if map.len() > 1024 {
        map.retain(|_, seen_at| now.saturating_duration_since(*seen_at) < cooldown);
    }
    if let Some(prev) = map.get(dedup_key)
        && now.saturating_duration_since(*prev) < cooldown
    {
        return false;
    }
    map.insert(dedup_key.to_string(), now);
    true
}

async fn post_alert(
    cfg: &AlertWebhookConfig,
    allow_dev_local: bool,
    severity: AlertSeverity,
    kind: &str,
    title: &str,
    detail: &str,
) -> Result<(), String> {
    let Some(raw_url) = cfg.url.as_deref() else {
        return Err("Operational alert webhook URL is not configured".to_string());
    };
    let url = validate_webhook_url_runtime(raw_url, allow_dev_local).await?;
    let client = ALERT_CLIENT
        .as_ref()
        .ok_or_else(|| "Alert HTTP client unavailable".to_string())?;
    let body = format_payload(cfg.format, severity, kind, title, detail);
    let response = client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|_| "Alert webhook HTTP request failed".to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "Alert webhook returned HTTP {}",
            response.status().as_u16()
        ));
    }
    Ok(())
}

/// Non-blocking operational alert dispatch governed by configured cooldown deduplication.
/// Safe no-op in tests/environments before `AppConfig` initialization or without `ALERT_WEBHOOK_URL`.
pub fn emit_alert(severity: AlertSeverity, kind: &str, title: &str, detail: &str, dedup_key: &str) {
    let Some(app_cfg) = config::try_get() else {
        return;
    };
    let webhook_cfg = app_cfg.alert_webhook.clone();
    if !webhook_cfg.is_configured() {
        return;
    }
    let cooldown = Duration::from_secs(webhook_cfg.cooldown_secs);
    {
        let Ok(mut map) = COOLDOWN_MAP.lock() else {
            return;
        };
        if !should_send_under_cooldown(&mut map, dedup_key, cooldown, Instant::now()) {
            return;
        }
    }
    let allow_dev_local = app_cfg.desktop_mode || app_cfg.environment == Environment::Development;
    let kind = kind.to_string();
    let title = title.to_string();
    let detail = detail.to_string();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            if let Err(err) = post_alert(
                &webhook_cfg,
                allow_dev_local,
                severity,
                &kind,
                &title,
                &detail,
            )
            .await
            {
                // Never log webhook URL or secrets.
                log::warn!("Operational alert dispatch ({kind}) failed: {err}");
            }
        });
    }
}

/// Synchronous administrator-triggered test alert (bypasses cooldown).
pub async fn send_test_alert(actor_username: &str) -> Result<(), ApiError> {
    let Some(app_cfg) = config::try_get() else {
        return Err(ApiError::BadRequest(
            "Application configuration unavailable".to_string(),
        ));
    };
    if !app_cfg.alert_webhook.is_configured() {
        return Err(ApiError::BadRequest(
            "Operational alert webhook URL is not configured (set ALERT_WEBHOOK_URL)".to_string(),
        ));
    }
    let allow_dev_local = app_cfg.desktop_mode || app_cfg.environment == Environment::Development;
    post_alert(
        &app_cfg.alert_webhook,
        allow_dev_local,
        AlertSeverity::Info,
        "test",
        "Operational alerting test",
        &format!("Triggered manually by staff account '{actor_username}'."),
    )
    .await
    .map_err(|err| ApiError::Internal(format!("Alert webhook test failed: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_blocks_loopback_private_link_local_cgnat_and_ula() {
        let forbidden = [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.254",
            "0.0.0.0",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
        ];
        for raw in forbidden {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_forbidden_ip(ip), "expected {raw} to be forbidden");
        }
        for allowed in [
            "1.1.1.1",
            "8.8.8.8",
            "100.128.0.1",
            "172.32.0.1",
            "2606:4700:4700::1111",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(!is_forbidden_ip(ip), "expected {allowed} to be allowed");
        }
    }

    #[test]
    fn static_webhook_url_validation_enforces_non_dev_https_and_rejects_local() {
        assert!(
            validate_webhook_url_static("https://hooks.slack.com/services/T/B/X", false).is_ok()
        );
        for bad in [
            "http://hooks.slack.com/services/T/B/X",
            "https://localhost/hook",
            "https://127.0.0.1/hook",
            "https://169.254.169.254/latest/meta-data",
            "https://user:pass@hooks.slack.com/hook",
            "https://alert.internal/hook",
            "https://[::1]/hook",
        ] {
            assert!(
                validate_webhook_url_static(bad, false).is_err(),
                "expected rejection for {bad}"
            );
        }
        assert!(validate_webhook_url_static("http://127.0.0.1:9999/hook", true).is_ok());
    }

    #[test]
    fn payload_formats_text_and_discord() {
        let text_payload = format_payload(
            AlertWebhookFormat::Text,
            AlertSeverity::Critical,
            "job_failure",
            "Night audit failed",
            "SQL connection lost",
        );
        assert!(
            text_payload["text"]
                .as_str()
                .unwrap()
                .contains("[CRITICAL][job_failure] Night audit failed: SQL connection lost")
        );

        let discord_payload = format_payload(
            AlertWebhookFormat::Discord,
            AlertSeverity::Warning,
            "email_delivery_failure",
            "Email failed",
            "SMTP 550",
        );
        assert!(
            discord_payload["content"]
                .as_str()
                .unwrap()
                .contains("[WARNING][email_delivery_failure] Email failed: SMTP 550")
        );
    }

    #[test]
    fn cooldown_deduplicates_within_window_and_allows_after_expiry() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        let cooldown = Duration::from_secs(3600);
        assert!(should_send_under_cooldown(
            &mut map,
            "job_failure:night_audit",
            cooldown,
            t0
        ));
        assert!(!should_send_under_cooldown(
            &mut map,
            "job_failure:night_audit",
            cooldown,
            t0 + Duration::from_secs(120)
        ));
        assert!(should_send_under_cooldown(
            &mut map,
            "job_failure:receipts",
            cooldown,
            t0 + Duration::from_secs(120)
        ));
        assert!(should_send_under_cooldown(
            &mut map,
            "job_failure:night_audit",
            cooldown,
            t0 + Duration::from_secs(3601)
        ));
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        fn forbidden_v4_strat() -> impl Strategy<Value = Ipv4Addr> {
            prop_oneof![
                (any::<u8>(), any::<u8>(), any::<u8>())
                    .prop_map(|(b, c, d)| Ipv4Addr::new(127, b, c, d)),
                (any::<u8>(), any::<u8>(), any::<u8>())
                    .prop_map(|(b, c, d)| Ipv4Addr::new(10, b, c, d)),
                (16u8..=31u8, any::<u8>(), any::<u8>())
                    .prop_map(|(b, c, d)| Ipv4Addr::new(172, b, c, d)),
                (any::<u8>(), any::<u8>()).prop_map(|(c, d)| Ipv4Addr::new(192, 168, c, d)),
                (64u8..=127u8, any::<u8>(), any::<u8>())
                    .prop_map(|(b, c, d)| Ipv4Addr::new(100, b, c, d)),
                (any::<u8>(), any::<u8>()).prop_map(|(c, d)| Ipv4Addr::new(169, 254, c, d)),
                (any::<u8>(), any::<u8>(), any::<u8>())
                    .prop_map(|(b, c, d)| Ipv4Addr::new(0, b, c, d)),
                (224u8..=239u8, any::<u8>(), any::<u8>(), any::<u8>())
                    .prop_map(|(a, b, c, d)| Ipv4Addr::new(a, b, c, d)),
            ]
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            #[test]
            fn prop_is_forbidden_ip_blocks_all_private_and_mapped_ranges(
                v4 in forbidden_v4_strat(),
                ula_hi in 0xfc00u16..=0xfdffu16,
                ll_hi in 0xfe80u16..=0xfebfu16,
                s1 in any::<u16>(),
                s2 in any::<u16>(),
                s3 in any::<u16>(),
            ) {
                prop_assert!(is_forbidden_ip(IpAddr::V4(v4)));
                prop_assert!(is_forbidden_ip(IpAddr::V6(v4.to_ipv6_mapped())));
                let ula = Ipv6Addr::new(ula_hi, s1, s2, s3, 0, 0, 0, 1);
                let ll = Ipv6Addr::new(ll_hi, s1, s2, s3, 0, 0, 0, 1);
                prop_assert!(is_forbidden_ip(IpAddr::V6(ula)));
                prop_assert!(is_forbidden_ip(IpAddr::V6(ll)));
            }
        }
    }
}
