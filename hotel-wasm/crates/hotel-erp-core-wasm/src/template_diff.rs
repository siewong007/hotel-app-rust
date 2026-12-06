use std::collections::HashSet;

use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateVariablesOutput {
    pub used: Vec<String>,
    pub unknown: Vec<String>,
    pub unused_allowed: Vec<String>,
    pub malformed_count: usize,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLineOutput {
    pub kind: String,
    pub text: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineDiffOutput {
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub lines: Vec<DiffLineOutput>,
}

pub fn extract_template_variables(
    subject: &str,
    body_html: &str,
    body_text: Option<&str>,
    allowed: &[String],
) -> TemplateVariablesOutput {
    let mut used = Vec::new();
    let mut seen = HashSet::new();
    let mut malformed_count = 0usize;

    for source in [Some(subject), Some(body_html), body_text]
        .into_iter()
        .flatten()
    {
        let bytes = source.as_bytes();
        let mut i = 0usize;
        while i + 1 < bytes.len() {
            if bytes[i] == b'{' && bytes[i + 1] == b'{' {
                let start = i + 2;
                if let Some(rel_end) = source[start..].find("}}") {
                    let inner = source[start..start + rel_end].trim();
                    if inner.is_empty()
                        || !inner
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                    {
                        malformed_count += 1;
                    } else if seen.insert(inner.to_string()) {
                        used.push(inner.to_string());
                    }
                    i = start + rel_end + 2;
                    continue;
                }
                malformed_count += 1;
                break;
            }
            i += 1;
        }
    }

    let allowed_set: HashSet<&str> = allowed.iter().map(String::as_str).collect();
    let unknown = if allowed_set.is_empty() {
        Vec::new()
    } else {
        used.iter()
            .filter(|v| !allowed_set.contains(v.as_str()))
            .cloned()
            .collect()
    };
    let unused_allowed = allowed
        .iter()
        .filter(|v| !seen.contains(v.as_str()))
        .cloned()
        .collect();

    TemplateVariablesOutput {
        used,
        unknown,
        unused_allowed,
        malformed_count,
    }
}

/// Computes a clean line-by-line Myers-style / bounded LCS diff with common prefix/suffix trimming.
pub fn diff_lines(before: &str, after: &str) -> LineDiffOutput {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();

    let mut prefix = 0usize;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < a.len().saturating_sub(prefix)
        && suffix < b.len().saturating_sub(prefix)
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut lines = Vec::with_capacity(a.len() + b.len());
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut unchanged = 0usize;

    for (idx, text) in a[..prefix].iter().enumerate() {
        unchanged += 1;
        lines.push(DiffLineOutput {
            kind: "equal".to_string(),
            text: (*text).to_string(),
            old_line: Some(idx + 1),
            new_line: Some(idx + 1),
        });
    }

    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];

    if a_mid.len().saturating_mul(b_mid.len()) <= 400_000 {
        let m = a_mid.len();
        let n = b_mid.len();
        let cols = n + 1;
        let mut dp = vec![0u32; (m + 1) * cols];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * cols + j] = if a_mid[i] == b_mid[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if a_mid[i] == b_mid[j] {
                unchanged += 1;
                lines.push(DiffLineOutput {
                    kind: "equal".to_string(),
                    text: a_mid[i].to_string(),
                    old_line: Some(prefix + i + 1),
                    new_line: Some(prefix + j + 1),
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                removed += 1;
                lines.push(DiffLineOutput {
                    kind: "remove".to_string(),
                    text: a_mid[i].to_string(),
                    old_line: Some(prefix + i + 1),
                    new_line: None,
                });
                i += 1;
            } else {
                added += 1;
                lines.push(DiffLineOutput {
                    kind: "add".to_string(),
                    text: b_mid[j].to_string(),
                    old_line: None,
                    new_line: Some(prefix + j + 1),
                });
                j += 1;
            }
        }
        while i < m {
            removed += 1;
            lines.push(DiffLineOutput {
                kind: "remove".to_string(),
                text: a_mid[i].to_string(),
                old_line: Some(prefix + i + 1),
                new_line: None,
            });
            i += 1;
        }
        while j < n {
            added += 1;
            lines.push(DiffLineOutput {
                kind: "add".to_string(),
                text: b_mid[j].to_string(),
                old_line: None,
                new_line: Some(prefix + j + 1),
            });
            j += 1;
        }
    } else {
        for (i, text) in a_mid.iter().enumerate() {
            removed += 1;
            lines.push(DiffLineOutput {
                kind: "remove".to_string(),
                text: (*text).to_string(),
                old_line: Some(prefix + i + 1),
                new_line: None,
            });
        }
        for (j, text) in b_mid.iter().enumerate() {
            added += 1;
            lines.push(DiffLineOutput {
                kind: "add".to_string(),
                text: (*text).to_string(),
                old_line: None,
                new_line: Some(prefix + j + 1),
            });
        }
    }

    for k in 0..suffix {
        let old_idx = a.len() - suffix + k;
        let new_idx = b.len() - suffix + k;
        unchanged += 1;
        lines.push(DiffLineOutput {
            kind: "equal".to_string(),
            text: a[old_idx].to_string(),
            old_line: Some(old_idx + 1),
            new_line: Some(new_idx + 1),
        });
    }

    LineDiffOutput {
        added,
        removed,
        unchanged,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_validates_template_variables() {
        let res = extract_template_variables(
            "Booking {{booking_number}}",
            "<p>Hello {{guest_name}}, {{ typo_var }} {{ }}</p>",
            Some("Check in {{check_in_date}}"),
            &[
                "booking_number".into(),
                "guest_name".into(),
                "check_in_date".into(),
                "room_number".into(),
            ],
        );
        assert_eq!(
            res.used,
            vec!["booking_number", "guest_name", "typo_var", "check_in_date"]
        );
        assert_eq!(res.unknown, vec!["typo_var"]);
        assert_eq!(res.unused_allowed, vec!["room_number"]);
        assert_eq!(res.malformed_count, 1);
    }

    #[test]
    fn diffs_multi_line_audit_payloads() {
        let out = diff_lines("a\nb\nc", "a\nb2\nc\nd");
        assert_eq!(out.unchanged, 2);
        assert_eq!(out.removed, 1);
        assert_eq!(out.added, 2);
    }
}
