use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MrzValidationOutput {
    pub valid: bool,
    pub format: String,
    pub document_number: Option<String>,
    pub issuing_country: Option<String>,
    pub nationality: Option<String>,
    pub date_of_birth: Option<String>,
    pub expiry_date: Option<String>,
    pub sex: Option<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MykadValidationOutput {
    pub valid: bool,
    pub formatted: Option<String>,
    pub birth_date: Option<String>,
    pub state_code: Option<String>,
    pub gender: Option<String>,
    pub errors: Vec<String>,
}

fn mrz_char_value(ch: u8) -> Option<u32> {
    match ch {
        b'0'..=b'9' => Some(u32::from(ch - b'0')),
        b'A'..=b'Z' => Some(u32::from(ch - b'A') + 10),
        b'<' => Some(0),
        _ => None,
    }
}

pub fn icao_check_digit(field: &str) -> Option<u8> {
    const WEIGHTS: [u32; 3] = [7, 3, 1];
    let mut sum = 0u32;
    for (idx, b) in field.as_bytes().iter().enumerate() {
        let val = mrz_char_value(*b)?;
        sum += val * WEIGHTS[idx % 3];
    }
    Some((sum % 10) as u8)
}

fn check_mrz_digit(field: &str, expected_digit: u8, label: &str, errors: &mut Vec<String>) -> bool {
    if !expected_digit.is_ascii_digit() {
        errors.push(format!("{label}: non-digit check char"));
        return false;
    }
    let Some(calc) = icao_check_digit(field) else {
        errors.push(format!("{label}: invalid MRZ character"));
        return false;
    };
    let expected = expected_digit - b'0';
    if calc != expected {
        errors.push(format!(
            "{label}: check digit mismatch (expected {calc}, got {expected})"
        ));
        return false;
    }
    true
}

fn parse_yymmdd(raw: &str) -> Option<String> {
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let m: u8 = raw[2..4].parse().ok()?;
    let d: u8 = raw[4..6].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(format!("{}-{}-{}", &raw[0..2], &raw[2..4], &raw[4..6]))
}

/// Validates ICAO 9303 TD3 (2x44) and TD1 (3x30) machine-readable zones.
pub fn validate_mrz(lines: &[String]) -> MrzValidationOutput {
    let cleaned: Vec<String> = lines
        .iter()
        .map(|l| l.trim().to_ascii_uppercase().replace(' ', ""))
        .filter(|l| !l.is_empty())
        .collect();

    let mut errors = Vec::new();
    if cleaned.len() == 2
        && cleaned[0].len() == 44
        && cleaned[1].len() == 44
        && cleaned.iter().all(|l| l.is_ascii())
    {
        let l1 = cleaned[0].as_bytes();
        let l2 = cleaned[1].as_bytes();
        let l2s = cleaned[1].as_str();
        let doc_num_raw = &l2s[0..9];
        check_mrz_digit(doc_num_raw, l2[9], "document_number", &mut errors);
        let dob_raw = &l2s[13..19];
        check_mrz_digit(dob_raw, l2[19], "date_of_birth", &mut errors);
        let exp_raw = &l2s[21..27];
        check_mrz_digit(exp_raw, l2[27], "expiry_date", &mut errors);
        let opt_raw = &l2s[28..42];
        if opt_raw.bytes().any(|b| b != b'<') || l2[42].is_ascii_digit() {
            check_mrz_digit(opt_raw, l2[42], "personal_number", &mut errors);
        }
        let composite = format!(
            "{}{}{}{}",
            &l2s[0..10],
            &l2s[13..20],
            &l2s[21..28],
            &l2s[28..43]
        );
        check_mrz_digit(&composite, l2[43], "composite", &mut errors);

        let dob = parse_yymmdd(dob_raw);
        if dob.is_none() {
            errors.push("date_of_birth: invalid YYMMDD".to_string());
        }
        let exp = parse_yymmdd(exp_raw);
        if exp.is_none() {
            errors.push("expiry_date: invalid YYMMDD".to_string());
        }

        return MrzValidationOutput {
            valid: errors.is_empty(),
            format: "TD3".to_string(),
            document_number: Some(doc_num_raw.trim_end_matches('<').to_string()),
            issuing_country: Some(
                String::from_utf8_lossy(&l1[2..5])
                    .trim_end_matches('<')
                    .to_string(),
            ),
            nationality: Some(l2s[10..13].trim_end_matches('<').to_string()),
            date_of_birth: dob,
            expiry_date: exp,
            sex: Some((l2[20] as char).to_string()),
            errors,
        };
    }

    if cleaned.len() == 3 && cleaned.iter().all(|l| l.len() == 30 && l.is_ascii()) {
        let l1 = cleaned[0].as_str();
        let l2 = cleaned[1].as_str();
        let l1b = l1.as_bytes();
        let l2b = l2.as_bytes();

        let doc_raw = &l1[5..14];
        check_mrz_digit(doc_raw, l1b[14], "document_number", &mut errors);
        let dob_raw = &l2[0..6];
        check_mrz_digit(dob_raw, l2b[6], "date_of_birth", &mut errors);
        let exp_raw = &l2[8..14];
        check_mrz_digit(exp_raw, l2b[14], "expiry_date", &mut errors);
        let composite = format!("{}{}{}", &l1[5..30], &l2[0..7], &l2[8..29]);
        check_mrz_digit(&composite, l2b[29], "composite", &mut errors);

        let dob = parse_yymmdd(dob_raw);
        if dob.is_none() {
            errors.push("date_of_birth: invalid YYMMDD".to_string());
        }
        let exp = parse_yymmdd(exp_raw);
        if exp.is_none() {
            errors.push("expiry_date: invalid YYMMDD".to_string());
        }

        return MrzValidationOutput {
            valid: errors.is_empty(),
            format: "TD1".to_string(),
            document_number: Some(doc_raw.trim_end_matches('<').to_string()),
            issuing_country: Some(l1[2..5].trim_end_matches('<').to_string()),
            nationality: Some(l2[15..18].trim_end_matches('<').to_string()),
            date_of_birth: dob,
            expiry_date: exp,
            sex: Some((l2b[7] as char).to_string()),
            errors,
        };
    }

    errors.push("MRZ must match ICAO 9303 TD3 (2x44) or TD1 (3x30) dimensions".to_string());
    MrzValidationOutput {
        valid: false,
        format: "UNKNOWN".to_string(),
        document_number: None,
        issuing_country: None,
        nationality: None,
        date_of_birth: None,
        expiry_date: None,
        sex: None,
        errors,
    }
}

fn is_valid_mykad_birth_code(code: u8) -> bool {
    matches!(
        code,
        1..=16 | 21..=59 | 60..=68 | 71..=79 | 82..=93 | 98..=99
    )
}

pub const DEFAULT_MYKAD_REFERENCE_YEAR: i32 = 2026;

/// Resolves a 2-digit MyKad birth year against `reference_year` using a sliding 100-year window.
pub fn resolve_mykad_birth_year(yy: u16, reference_year: i32) -> i32 {
    let ref_year = reference_year.clamp(1900, 9999);
    let century_base = (ref_year / 100) * 100;
    let pivot = ref_year % 100;
    let yy_i32 = i32::from(yy);
    if yy_i32 <= pivot {
        century_base + yy_i32
    } else {
        century_base - 100 + yy_i32
    }
}

/// Validates Malaysian MyKad (12-digit NRIC: YYMMDD-BP-###G) calendar, JPN state code, and gender bit.
pub fn validate_mykad(raw: &str) -> MykadValidationOutput {
    validate_mykad_with_reference_year(raw, None)
}

/// Validates Malaysian MyKad using an explicit `reference_year` for the 2-digit `YY` century pivot.
pub fn validate_mykad_with_reference_year(
    raw: &str,
    reference_year: Option<i32>,
) -> MykadValidationOutput {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let stripped_len = raw.trim().replace(['-', ' '], "").len();
    let mut errors = Vec::new();
    if digits.len() != 12 || stripped_len != 12 {
        errors.push("MyKad number must contain exactly 12 digits (YYMMDD-PB-XXXX)".to_string());
        return MykadValidationOutput {
            valid: false,
            formatted: None,
            birth_date: None,
            state_code: None,
            gender: None,
            errors,
        };
    }

    let yy: u16 = digits[0..2].parse().unwrap_or(0);
    let mm: u8 = digits[2..4].parse().unwrap_or(0);
    let dd: u8 = digits[4..6].parse().unwrap_or(0);
    let bp: u8 = digits[6..8].parse().unwrap_or(0);
    let year = resolve_mykad_birth_year(yy, reference_year.unwrap_or(DEFAULT_MYKAD_REFERENCE_YEAR));
    let is_leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match mm {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    };
    if max_day == 0 || dd < 1 || dd > max_day {
        errors.push("MyKad YYMMDD prefix is not a valid calendar date".to_string());
    }
    if !is_valid_mykad_birth_code(bp) {
        errors.push(format!("invalid MyKad JPN birthplace code: {bp:02}"));
    }

    let last_digit = digits.as_bytes()[11] - b'0';
    let gender = if last_digit.is_multiple_of(2) {
        "female"
    } else {
        "male"
    };
    let valid = errors.is_empty();
    MykadValidationOutput {
        valid,
        formatted: valid.then(|| format!("{}-{}-{}", &digits[0..6], &digits[6..8], &digits[8..12])),
        birth_date: valid.then(|| format!("{year:04}-{mm:02}-{dd:02}")),
        state_code: Some(format!("{bp:02}")),
        gender: Some(gender.to_string()),
        errors,
    }
}

/// Computes a `[0.0, 1.0]` Sobel edge-energy document framing score for camera guides.
/// Rewards strong inner document edges relative to uniform noisy borders.
pub fn assess_document_sobel_framing(rgba: &[u8], width: u32, height: u32) -> Result<f32, String> {
    let w = usize::try_from(width).map_err(|_| "width overflow".to_string())?;
    let h = usize::try_from(height).map_err(|_| "height overflow".to_string())?;
    if w < 8 || h < 8 {
        return Err("image dimensions must be >= 8x8 for Sobel framing".to_string());
    }
    let needed = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "image dimension overflow".to_string())?;
    if rgba.len() < needed {
        return Err("RGBA buffer smaller than width * height * 4".to_string());
    }

    let mut luma = vec![0i32; w * h];
    for (idx, px) in rgba[..needed].as_chunks::<4>().0.iter().enumerate() {
        luma[idx] = (77 * i32::from(px[0]) + 150 * i32::from(px[1]) + 29 * i32::from(px[2])) >> 8;
    }

    let border_x = (w / 10).max(1);
    let border_y = (h / 10).max(1);
    let mut strong_card_edges = 0u64;
    let mut card_samples = 0u64;

    for y in 1..h - 1 {
        let in_card_y = y >= border_y && y < h - border_y;
        for x in 1..w - 1 {
            let in_card = in_card_y && x >= border_x && x < w - border_x;
            if !in_card {
                continue;
            }
            let row0 = (y - 1) * w;
            let row1 = y * w;
            let row2 = (y + 1) * w;
            let gx = -luma[row0 + x - 1] + luma[row0 + x + 1] - 2 * luma[row1 + x - 1]
                + 2 * luma[row1 + x + 1]
                - luma[row2 + x - 1]
                + luma[row2 + x + 1];
            let gy = -luma[row0 + x - 1] - 2 * luma[row0 + x] - luma[row0 + x + 1]
                + luma[row2 + x - 1]
                + 2 * luma[row2 + x]
                + luma[row2 + x + 1];
            let mag = gx.abs() + gy.abs();
            card_samples += 1;
            if mag >= 80 {
                strong_card_edges += 1;
            }
        }
    }

    if card_samples == 0 {
        return Ok(0.0);
    }
    let density = (strong_card_edges as f32) / (card_samples as f32);
    // Ideal card text/photo edge ratio sits around 4%..18% of pixels
    Ok((density / 0.12).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_icao_9303_td3_passport_mrz() {
        let lines = vec![
            "P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<".to_string(),
            "L898902C36UTO7408122F1204159ZE184226B<<<<<10".to_string(),
        ];
        let res = validate_mrz(&lines);
        assert!(res.valid, "errors: {:?}", res.errors);
        assert_eq!(res.format, "TD3");
        assert_eq!(res.document_number.as_deref(), Some("L898902C3"));
        assert_eq!(res.date_of_birth.as_deref(), Some("74-08-12"));
        assert_eq!(res.expiry_date.as_deref(), Some("12-04-15"));
    }

    #[test]
    fn validates_malaysian_mykad_and_rejects_bad_state() {
        let ok = validate_mykad("920314-10-5123");
        assert!(ok.valid, "errors: {:?}", ok.errors);
        assert_eq!(ok.birth_date.as_deref(), Some("1992-03-14"));
        assert_eq!(ok.state_code.as_deref(), Some("10"));
        assert_eq!(ok.gender.as_deref(), Some("male"));

        let bad_date = validate_mykad("990229-10-1234");
        assert!(!bad_date.valid);

        let bad_state = validate_mykad("920314-00-5122");
        assert!(!bad_state.valid);
    }

    #[test]
    fn resolves_mykad_century_pivot_dynamically_for_1926_vs_2026_and_post_2030() {
        let pre_centennial = validate_mykad_with_reference_year("260101-10-1234", Some(2025));
        assert!(pre_centennial.valid);
        assert_eq!(pre_centennial.birth_date.as_deref(), Some("1926-01-01"));

        let same_year = validate_mykad_with_reference_year("260101-10-1234", Some(2026));
        assert!(same_year.valid);
        assert_eq!(same_year.birth_date.as_deref(), Some("2026-01-01"));

        let future_yy_in_2026 = validate_mykad_with_reference_year("270101-10-1234", Some(2026));
        assert!(future_yy_in_2026.valid);
        assert_eq!(future_yy_in_2026.birth_date.as_deref(), Some("1927-01-01"));

        let post_2030 = validate_mykad_with_reference_year("320101-10-1234", Some(2035));
        assert!(post_2030.valid);
        assert_eq!(post_2030.birth_date.as_deref(), Some("2032-01-01"));

        let post_2030_prior_century =
            validate_mykad_with_reference_year("360101-10-1234", Some(2035));
        assert!(post_2030_prior_century.valid);
        assert_eq!(
            post_2030_prior_century.birth_date.as_deref(),
            Some("1936-01-01")
        );

        let year_2000_leap = validate_mykad_with_reference_year("000229-10-1234", Some(2026));
        assert!(year_2000_leap.valid);
        assert_eq!(year_2000_leap.birth_date.as_deref(), Some("2000-02-29"));
    }

    #[test]
    fn scores_sobel_framing_higher_with_sharp_edges() {
        let w = 24u32;
        let h = 24u32;
        let flat = vec![128u8; (w * h * 4) as usize];
        let mut striped = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let v = if ((x / 2) + (y / 2)).is_multiple_of(2) {
                    240u8
                } else {
                    10u8
                };
                let idx = ((y * w + x) * 4) as usize;
                striped[idx] = v;
                striped[idx + 1] = v;
                striped[idx + 2] = v;
                striped[idx + 3] = 255;
            }
        }
        assert_eq!(
            assess_document_sobel_framing(&flat, w, h).expect("flat"),
            0.0
        );
        assert!(assess_document_sobel_framing(&striped, w, h).expect("striped") > 0.5);
    }

    #[test]
    fn rejects_non_ascii_mrz_byte_length_matches_without_panicking() {
        // 44 UTF-8 bytes per line containing multi-byte characters must not panic on slicing.
        let utf8_44_bytes = format!("{}{}", "A".repeat(42), "é");
        assert_eq!(utf8_44_bytes.len(), 44);
        let out = validate_mrz(&[utf8_44_bytes.clone(), utf8_44_bytes]);
        assert!(!out.valid);
        assert_eq!(out.format, "UNKNOWN");

        let utf8_30_bytes = format!("{}{}", "I".repeat(28), "é");
        assert_eq!(utf8_30_bytes.len(), 30);
        let td1 = validate_mrz(&[utf8_30_bytes.clone(), utf8_30_bytes.clone(), utf8_30_bytes]);
        assert!(!td1.valid);
        assert_eq!(td1.format, "UNKNOWN");
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn prop_validate_mrz_and_mykad_never_panic_on_arbitrary_strings(
                l1 in "\\PC{0,60}",
                l2 in "\\PC{0,60}",
                raw_ic in "\\PC{0,32}",
            ) {
                let mrz = validate_mrz(&[l1, l2]);
                let mykad = validate_mykad(&raw_ic);
                prop_assert!(!mrz.format.is_empty());
                if mykad.valid {
                    prop_assert!(mykad.formatted.is_some());
                    prop_assert!(mykad.birth_date.is_some());
                }
            }
        }
    }
}
