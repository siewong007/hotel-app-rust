//! RFC 5545 `.ics` parsing/serialization and outbound URL SSRF guard.

use std::net::{IpAddr, SocketAddr};

use chrono::{Duration, NaiveDate, Utc};

use super::models::{ExportCalendarItem, ParsedIcsEvent};
use crate::core::alerting::is_forbidden_ip;
use crate::core::config::{self, Environment};
use crate::core::error::ApiError;
use crate::utils::sanitization::Sanitizer;

/// True when the process is configured in local development/desktop mode,
/// allowing `http://` external URLs (while still blocking private/loopback IPs).
pub fn allow_insecure_http_in_dev() -> bool {
    config::try_get().is_some_and(|c| c.desktop_mode || c.environment == Environment::Development)
}

/// Validates an outbound URL statically against scheme, credential, hostname,
/// and forbidden-IP SSRF rules.
pub fn validate_outbound_url_static(
    raw: &str,
    allow_http_in_dev: bool,
) -> Result<reqwest::Url, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "Outbound URL must be a non-empty valid URL".to_string(),
        ));
    }

    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| ApiError::BadRequest("Outbound URL is malformed".to_string()))?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ApiError::BadRequest(
            "Outbound URL must not contain embedded credentials".to_string(),
        ));
    }

    match parsed.scheme() {
        "https" => {}
        "http" if allow_http_in_dev => {}
        "http" => {
            return Err(ApiError::BadRequest(
                "Outbound URL must use https://".to_string(),
            ));
        }
        _ => {
            return Err(ApiError::BadRequest(
                "Outbound URL must use https://".to_string(),
            ));
        }
    }

    let Some(host) = parsed.host_str() else {
        return Err(ApiError::BadRequest(
            "Outbound URL must include a valid host".to_string(),
        ));
    };

    let lower_host = host.trim_end_matches('.').to_ascii_lowercase();
    if lower_host.is_empty()
        || matches!(
            lower_host.as_str(),
            "localhost" | "0.0.0.0" | "::" | "::1" | "[::]" | "[::1]" | "metadata.google.internal"
        )
        || lower_host.ends_with(".localhost")
        || lower_host.ends_with(".local")
        || lower_host.ends_with(".internal")
        || lower_host.ends_with(".localdomain")
    {
        return Err(ApiError::BadRequest(
            "Outbound URL must not target localhost or internal hostnames".to_string(),
        ));
    }

    let bare = lower_host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err(ApiError::BadRequest(
            "Outbound URL must not target loopback, private, or link-local IP ranges".to_string(),
        ));
    }

    Ok(parsed)
}

/// Performs static validation plus DNS resolution, verifying no resolved IP
/// targets loopback, RFC1918 private, CGNAT, link-local/metadata, ULA, or
/// multicast ranges, and returns a pinned `SocketAddr` to prevent DNS rebinding.
pub async fn validate_outbound_url_runtime(
    raw: &str,
    allow_http_in_dev: bool,
) -> Result<(reqwest::Url, String, SocketAddr), ApiError> {
    let parsed = validate_outbound_url_static(raw, allow_http_in_dev)?;
    let host = parsed
        .host_str()
        .ok_or_else(|| ApiError::BadRequest("Outbound URL missing host".to_string()))?
        .to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let bare = host.trim_start_matches('[').trim_end_matches(']');

    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err(ApiError::BadRequest(
                "Outbound URL resolves to a forbidden IP address".to_string(),
            ));
        }
        return Ok((parsed, host, SocketAddr::new(ip, port)));
    }

    let addrs = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|_| ApiError::BadRequest("Failed to resolve outbound URL host".to_string()))?;

    let mut chosen: Option<SocketAddr> = None;
    for addr in addrs {
        if is_forbidden_ip(addr.ip()) {
            return Err(ApiError::BadRequest(
                "Outbound URL hostname resolves to a forbidden private or internal IP".to_string(),
            ));
        }
        if chosen.is_none() {
            chosen = Some(addr);
        }
    }

    let socket_addr = chosen.ok_or_else(|| {
        ApiError::BadRequest("Outbound URL hostname resolved to zero addresses".to_string())
    })?;

    Ok((parsed, host, socket_addr))
}

fn escape_ics_text(input: &str) -> String {
    let clean = Sanitizer::sanitize_header_line(input);
    let mut out = String::with_capacity(clean.len());
    for ch in clean.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_ics_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(c @ ('\\' | ';' | ',')) => out.push(c),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Sanitizer::sanitize_text(&out).trim().to_string()
}

/// Serializes calendar items into a valid RFC 5545 `text/calendar` payload.
pub fn render_ics_calendar(calendar_name: &str, items: &[ExportCalendarItem]) -> String {
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//SalimInn PMS//iCal Feed//EN".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        "METHOD:PUBLISH".to_string(),
        format!("X-WR-CALNAME:{}", escape_ics_text(calendar_name)),
    ];

    for item in items {
        let end = if item.end_date > item.start_date {
            item.end_date
        } else {
            item.start_date + Duration::days(1)
        };
        lines.push("BEGIN:VEVENT".to_string());
        lines.push(format!("UID:{}", escape_ics_text(&item.uid)));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!(
            "DTSTART;VALUE=DATE:{}",
            item.start_date.format("%Y%m%d")
        ));
        lines.push(format!("DTEND;VALUE=DATE:{}", end.format("%Y%m%d")));
        lines.push(format!("SUMMARY:{}", escape_ics_text(&item.summary)));
        lines.push("STATUS:CONFIRMED".to_string());
        lines.push("END:VEVENT".to_string());
    }

    lines.push("END:VCALENDAR".to_string());
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// Unfolds RFC 5545 physical lines (CRLF/LF followed by single space or tab).
fn unfold_ics_lines(raw: &str) -> Vec<String> {
    let mut unfolded: Vec<String> = Vec::new();
    for raw_line in raw.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        if let Some(cont) = raw_line
            .strip_prefix(' ')
            .or_else(|| raw_line.strip_prefix('\t'))
        {
            if let Some(last) = unfolded.last_mut() {
                last.push_str(cont);
            }
        } else {
            unfolded.push(raw_line.to_string());
        }
    }
    unfolded
}

fn parse_ics_date(value: &str) -> Option<NaiveDate> {
    let trimmed = value.trim();
    let date_part = trimmed.split('T').next().unwrap_or(trimmed).trim();
    if date_part.len() == 8 && date_part.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(date_part, "%Y%m%d").ok();
    }
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()
}

/// Parses `VEVENT` entries from an RFC 5545 `.ics` calendar document.
pub fn parse_ics_events(raw: &str) -> Result<Vec<ParsedIcsEvent>, ApiError> {
    if !raw.contains("BEGIN:VCALENDAR") {
        return Err(ApiError::BadRequest(
            "Invalid iCal payload: missing BEGIN:VCALENDAR".to_string(),
        ));
    }

    let lines = unfold_ics_lines(raw);
    let mut events = Vec::new();
    let mut in_event = false;
    let mut uid: Option<String> = None;
    let mut start_date: Option<NaiveDate> = None;
    let mut end_date: Option<NaiveDate> = None;
    let mut summary: Option<String> = None;
    let mut status: Option<String> = None;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            uid = None;
            start_date = None;
            end_date = None;
            summary = None;
            status = None;
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if in_event {
                if let (Some(event_uid), Some(start)) = (uid.take(), start_date.take()) {
                    let end = match end_date.take() {
                        Some(d) if d > start => d,
                        _ => start + Duration::days(1),
                    };
                    events.push(ParsedIcsEvent {
                        uid: event_uid,
                        start_date: start,
                        end_date: end,
                        summary: summary.take(),
                        status: status.take(),
                    });
                }
                in_event = false;
            }
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((prop_and_params, value)) = line.split_once(':') else {
            continue;
        };
        let prop_name = prop_and_params
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();

        match prop_name.as_str() {
            "UID" => {
                let clean: String = Sanitizer::sanitize_header_line(value)
                    .chars()
                    .take(255)
                    .collect();
                if !clean.is_empty() {
                    uid = Some(clean);
                }
            }
            "DTSTART" => {
                start_date = parse_ics_date(value);
            }
            "DTEND" => {
                end_date = parse_ics_date(value);
            }
            "SUMMARY" => {
                let clean: String = unescape_ics_text(value).chars().take(255).collect();
                if !clean.is_empty() {
                    summary = Some(clean);
                }
            }
            "STATUS" => {
                let clean: String = Sanitizer::sanitize_header_line(value)
                    .to_ascii_uppercase()
                    .chars()
                    .take(40)
                    .collect();
                if !clean.is_empty() {
                    status = Some(clean);
                }
            }
            _ => {}
        }
    }

    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_rejects_local_private_metadata_and_non_https_in_prod() {
        let bad = [
            "",
            "ftp://example.com/cal.ics",
            "http://ota.example.com/cal.ics",
            "https://localhost/cal.ics",
            "https://sub.localhost/cal.ics",
            "https://service.internal/cal.ics",
            "https://127.0.0.1/cal.ics",
            "https://10.0.0.5/cal.ics",
            "https://172.16.10.2/cal.ics",
            "https://192.168.1.20/cal.ics",
            "https://169.254.169.254/latest/meta-data/",
            "https://[::1]/cal.ics",
            "https://user:pass@ota.example.com/cal.ics",
        ];
        for url in bad {
            assert!(
                validate_outbound_url_static(url, false).is_err(),
                "expected SSRF guard to reject {url:?}"
            );
        }

        // Even with allow_http_in_dev=true, private/loopback/metadata IPs stay blocked.
        assert!(validate_outbound_url_static("http://127.0.0.1/cal.ics", true).is_err());
        assert!(validate_outbound_url_static("http://169.254.169.254/meta", true).is_err());
        assert!(validate_outbound_url_static("https://ota.example.com/feed.ics", false).is_ok());
    }

    #[test]
    fn render_and_parse_ics_round_trip() {
        let items = vec![ExportCalendarItem {
            uid: "booking-42@hotel-pms".to_string(),
            start_date: NaiveDate::from_ymd_opt(2026, 8, 10).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2026, 8, 13).unwrap(),
            summary: "Reserved (BK-0042)".to_string(),
        }];
        let ics = render_ics_calendar("Room 101", &items);
        assert!(ics.contains("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("DTSTART;VALUE=DATE:20260810\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20260813\r\n"));

        let parsed = parse_ics_events(&ics).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].uid, "booking-42@hotel-pms");
        assert_eq!(
            parsed[0].start_date,
            NaiveDate::from_ymd_opt(2026, 8, 10).unwrap()
        );
        assert_eq!(
            parsed[0].end_date,
            NaiveDate::from_ymd_opt(2026, 8, 13).unwrap()
        );
        assert_eq!(parsed[0].summary.as_deref(), Some("Reserved (BK-0042)"));
    }

    #[test]
    fn parse_ics_handles_folded_lines_and_datetime_values() {
        let raw = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ext-123\r\nDTSTART;TZID=Asia/Kuala_Lumpur:20260901T150000\r\nDTEND:20260904T110000Z\r\nSUMMARY:Airbnb\\, Guest \r\n Stay\r\nSTATUS:CONFIRMED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_ics_events(raw).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].uid, "ext-123");
        assert_eq!(
            events[0].start_date,
            NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
        );
        assert_eq!(
            events[0].end_date,
            NaiveDate::from_ymd_opt(2026, 9, 4).unwrap()
        );
        assert_eq!(events[0].summary.as_deref(), Some("Airbnb, Guest Stay"));
        assert_eq!(events[0].status.as_deref(), Some("CONFIRMED"));
    }
}
