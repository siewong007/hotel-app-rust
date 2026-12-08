//! Formula-safe RFC-4180 CSV encoder matching `hotel-web-fe/src/utils/csv.ts`.
//!
//! Neutralizes cells starting with `=`, `+`, `-`, `@`, `|`, `\t`, `\r`, `\n`,
//! or leading whitespace before a formula trigger character, wraps every cell in
//! double quotes, escapes interior quotes as `""`, and optionally prepends a UTF-8 BOM.

fn needs_formula_neutralization(raw: &str) -> bool {
    let mut bytes = raw.bytes().peekable();
    let Some(&first) = bytes.peek() else {
        return false;
    };
    if matches!(
        first,
        b'=' | b'+' | b'-' | b'@' | b'|' | b'\t' | b'\r' | b'\n'
    ) {
        return true;
    }
    if first.is_ascii_whitespace() {
        while let Some(&b) = bytes.peek() {
            if b.is_ascii_whitespace() {
                bytes.next();
            } else {
                return matches!(b, b'=' | b'+' | b'-' | b'@' | b'|');
            }
        }
    }
    false
}

fn push_safe_csv_cell(out: &mut String, cell: &str) {
    out.push('"');
    if needs_formula_neutralization(cell) {
        out.push('\'');
    }
    for ch in cell.chars() {
        if ch == '"' {
            out.push('"');
            out.push('"');
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}

pub fn build_safe_csv_bytes(rows: &[Vec<String>], include_bom: bool) -> Vec<u8> {
    let approx_chars: usize = rows
        .iter()
        .map(|row| row.iter().map(|c| c.len() + 4).sum::<usize>() + 1)
        .sum();
    let mut out = String::with_capacity(approx_chars + usize::from(include_bom) * 3);
    if include_bom {
        out.push('\u{FEFF}');
    }
    for (row_idx, row) in rows.iter().enumerate() {
        if row_idx > 0 {
            out.push('\n');
        }
        for (col_idx, cell) in row.iter().enumerate() {
            if col_idx > 0 {
                out.push(',');
            }
            push_safe_csv_cell(&mut out, cell);
        }
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutralizes_owasp_triggers_and_escapes_quotes() {
        let rows = vec![
            vec!["Col A".into(), "Col B".into()],
            vec!["=SUM(A1:A2)".into(), "+cmd".into()],
            vec!["-10".into(), "@IMPORT".into()],
            vec!["\tTAB".into(), "  =1+1".into()],
            vec!["Doe, \"Jane\"".into(), "|calc".into()],
            vec![],
            vec!["".into()],
        ];
        let bytes = build_safe_csv_bytes(&rows, true);
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let text = std::str::from_utf8(&bytes[3..]).expect("utf8");
        let lines: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines[0], "\"Col A\",\"Col B\"");
        assert_eq!(lines[1], "\"'=SUM(A1:A2)\",\"'+cmd\"");
        assert_eq!(lines[2], "\"'-10\",\"'@IMPORT\"");
        assert_eq!(lines[3], "\"'\tTAB\",\"'  =1+1\"");
        assert_eq!(lines[4], "\"Doe, \"\"Jane\"\"\",\"'|calc\"");
        assert_eq!(lines[5], "");
        assert_eq!(lines[6], "\"\"");
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn prop_csv_export_neutralizes_formula_triggers_and_is_valid_utf8(
                rows in prop::collection::vec(
                    prop::collection::vec(
                        prop_oneof![
                            "\\PC{0,32}",
                            "[ \\t\\r\\n=|+@-]{1,6}[A-Za-z0-9\"']{0,16}",
                        ],
                        0..=6,
                    ),
                    0..=8,
                ),
                include_bom in any::<bool>(),
            ) {
                let bytes = build_safe_csv_bytes(&rows, include_bom);
                if include_bom {
                    prop_assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
                }
                let text = std::str::from_utf8(&bytes).expect("csv must be valid UTF-8");
                for row in &rows {
                    for cell in row {
                        if needs_formula_neutralization(cell) {
                            let mut expected = String::new();
                            push_safe_csv_cell(&mut expected, cell);
                            prop_assert!(expected.starts_with("\"'"));
                            prop_assert!(text.contains(&expected));
                        }
                    }
                }
            }
        }
    }
}
