use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupHeaderInspectionOutput {
    pub format: String,
    pub encrypted: bool,
    pub compressed: bool,
    pub version: Option<String>,
    pub created_at: Option<String>,
    pub table_count: Option<usize>,
    pub tables: Vec<String>,
    pub total_rows: Option<u64>,
    pub valid: bool,
    pub warnings: Vec<String>,
}

fn find_json_string_field(src: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if let Some(tail) = after.strip_prefix('"') {
        let end = tail.find('"')?;
        return Some(tail[..end].to_string());
    }
    let digits: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    (!digits.is_empty()).then_some(digits)
}

/// Inspects an uploaded backup file prefix/buffer without hydrating multi-MB table arrays into JS.
pub fn inspect_backup_header(bytes: &[u8]) -> BackupHeaderInspectionOutput {
    let mut warnings = Vec::new();
    if bytes.is_empty() {
        return BackupHeaderInspectionOutput {
            format: "empty".to_string(),
            encrypted: false,
            compressed: false,
            version: None,
            created_at: None,
            table_count: None,
            tables: Vec::new(),
            total_rows: None,
            valid: false,
            warnings: vec!["Backup file is empty".to_string()],
        };
    }

    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        return BackupHeaderInspectionOutput {
            format: "gzip".to_string(),
            encrypted: false,
            compressed: true,
            version: None,
            created_at: None,
            table_count: None,
            tables: Vec::new(),
            total_rows: None,
            valid: true,
            warnings,
        };
    }
    if bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04" {
        return BackupHeaderInspectionOutput {
            format: "zip".to_string(),
            encrypted: false,
            compressed: true,
            version: None,
            created_at: None,
            table_count: None,
            tables: Vec::new(),
            total_rows: None,
            valid: true,
            warnings,
        };
    }
    if bytes.starts_with(b"age-encryption.org/") {
        return BackupHeaderInspectionOutput {
            format: "age".to_string(),
            encrypted: true,
            compressed: true,
            version: None,
            created_at: None,
            table_count: None,
            tables: Vec::new(),
            total_rows: None,
            valid: true,
            warnings,
        };
    }

    let prefix_len = bytes.len().min(256 * 1024);
    let text = String::from_utf8_lossy(&bytes[..prefix_len]);
    let trimmed = text.trim_start();
    if !trimmed.starts_with('{') {
        warnings.push(
            "Unrecognized backup header bytes; expected JSON, gzip, zip, or encrypted envelope"
                .to_string(),
        );
        return BackupHeaderInspectionOutput {
            format: "unknown".to_string(),
            encrypted: false,
            compressed: false,
            version: None,
            created_at: None,
            table_count: None,
            tables: Vec::new(),
            total_rows: None,
            valid: false,
            warnings,
        };
    }

    let encrypted = trimmed.contains("\"ciphertext\"") && trimmed.contains("\"nonce\"");
    let version = find_json_string_field(trimmed, "format_version")
        .or_else(|| find_json_string_field(trimmed, "version"))
        .or_else(|| find_json_string_field(trimmed, "schema_version"));
    let created_at = find_json_string_field(trimmed, "exported_at")
        .or_else(|| find_json_string_field(trimmed, "created_at"));

    // For bounded JSON envelopes (< 2 MiB), summarize top-level/tables key counts quickly.
    let mut tables = Vec::new();
    let mut total_rows = None;
    let mut table_count = None;
    if !encrypted
        && bytes.len() <= 2 * 1024 * 1024
        && let Ok(serde_json::Value::Object(root)) =
            serde_json::from_slice::<serde_json::Value>(bytes)
    {
        if let Some(serde_json::Value::Object(tbls)) =
            root.get("tables").or_else(|| root.get("data"))
        {
            let mut sum = 0u64;
            for (k, v) in tbls {
                tables.push(k.clone());
                if let Some(arr) = v.as_array() {
                    sum += arr.len() as u64;
                }
            }
            table_count = Some(tables.len());
            total_rows = Some(sum);
        } else if let Some(arr) = root.get("records").and_then(|v| v.as_array()) {
            total_rows = Some(arr.len() as u64);
        }
    }

    BackupHeaderInspectionOutput {
        format: if encrypted {
            "encrypted-json".to_string()
        } else {
            "json".to_string()
        },
        encrypted,
        compressed: false,
        version,
        created_at,
        table_count,
        tables,
        total_rows,
        valid: true,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_encrypted_and_plain_json_backup_headers() {
        let enc = inspect_backup_header(br#"{"version":"2.0","ciphertext":"abc","nonce":"xyz"}"#);
        assert!(enc.valid);
        assert!(enc.encrypted);
        assert_eq!(enc.format, "encrypted-json");
        assert_eq!(enc.version.as_deref(), Some("2.0"));

        let plain = inspect_backup_header(
            br#"{"format_version":"1.0","exported_at":"2026-12-06T00:00:00Z","tables":{"rooms":[{"id":1}],"guests":[{"id":1},{"id":2}]}}"#,
        );
        assert!(plain.valid);
        assert!(!plain.encrypted);
        assert_eq!(plain.table_count, Some(2));
        assert_eq!(plain.total_rows, Some(3));
    }

    #[test]
    fn detects_gzip_magic() {
        let gz = inspect_backup_header(&[0x1f, 0x8b, 0x08, 0x00]);
        assert!(gz.valid);
        assert!(gz.compressed);
        assert_eq!(gz.format, "gzip");
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn prop_inspect_backup_header_never_panics_on_arbitrary_bytes(
                bytes in prop::collection::vec(any::<u8>(), 0..=1024),
            ) {
                let out = inspect_backup_header(&bytes);
                prop_assert!(!out.format.is_empty());
            }
        }
    }
}
