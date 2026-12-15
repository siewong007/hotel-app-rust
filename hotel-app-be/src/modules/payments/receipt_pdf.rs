//! Multi-page PDF generator for checkout receipts and guest folios.
//!
//! Guest documents go out in English, Malay, and both Chinese scripts, so
//! rendering loads `NotoSansCJKsc-Regular.ttf` at runtime from disk instead of
//! embedding the 19 MB font binary with `include_bytes!`. `krilla` subsets the
//! loaded font to only the glyphs used per document, keeping attached receipts
//! well under email limits. `skrifa` measures glyph advances for right-aligned
//! amounts, and `qrcodegen` draws crisp vector QR verification badges.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::surface::Surface;
use krilla::text::{Font, TextDirection};
use qrcodegen::{QrCode, QrCodeEcc};
use skrifa::MetadataProvider;
use skrifa::raw::FontRef;

fn resolve_font_bytes() -> Result<Arc<Vec<u8>>, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(explicit) = std::env::var("HOTEL_PDF_FONT_PATH")
        && !explicit.trim().is_empty()
    {
        candidates.push(PathBuf::from(explicit));
    }
    candidates.push(PathBuf::from("assets/fonts/NotoSansCJKsc-Regular.ttf"));
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("assets/fonts/NotoSansCJKsc-Regular.ttf"));
        candidates.push(dir.join("../Resources/assets/fonts/NotoSansCJKsc-Regular.ttf"));
    }
    candidates.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/fonts/NotoSansCJKsc-Regular.ttf"
    )));

    for candidate in &candidates {
        if let Ok(bytes) = std::fs::read(candidate) {
            return Ok(Arc::new(bytes));
        }
    }
    Err(format!("PDF CJK font not found (checked {:?})", candidates))
}

struct LoadedFont {
    bytes: Arc<Vec<u8>>,
    krilla_font: Font,
}

/// Loaded once per process; immutable across requests.
fn font() -> Result<&'static LoadedFont, String> {
    static FONT: OnceLock<Result<LoadedFont, String>> = OnceLock::new();
    FONT.get_or_init(|| {
        let bytes = resolve_font_bytes()?;
        let krilla_font = Font::new(Arc::clone(&bytes).into(), 0)
            .ok_or_else(|| "PDF font could not be parsed".to_string())?;
        Ok(LoadedFont { bytes, krilla_font })
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// What a checkout receipt / folio PDF prints. Every string is localized and
/// formatted by the caller so the PDF matches the API/email figures.
#[derive(Debug, Clone)]
pub struct ReceiptPdf {
    pub hotel: String,
    pub heading: String,
    pub guest_name: String,
    pub rows: Vec<(String, String)>,
}

/// Rich multi-page folio specification for `/api/invoices/{booking_id}/pdf`.
#[derive(Debug, Clone)]
pub struct FolioPdf {
    pub hotel: String,
    pub heading: String,
    pub subtitle: String,
    pub rows: Vec<(String, String)>,
    pub qr_payload: Option<String>,
}

/// Optional non-void `booking_services` line item rendered on a folio or receipt PDF.
#[derive(Debug, Clone)]
pub struct FolioServiceLine {
    pub label: String,
    pub amount: String,
}

const PAGE_W: f32 = 595.0; // A4 in points
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 56.0;
const RIGHT_EDGE: f32 = PAGE_W - MARGIN;
const FOOTER_Y: f32 = PAGE_H - 36.0;
const CONTENT_MAX_Y: f32 = PAGE_H - 72.0;

fn color(surface: &mut Surface<'_>, r: u8, g: u8, b: u8) {
    surface.set_fill(Some(Fill {
        paint: rgb::Color::new(r, g, b).into(),
        ..Default::default()
    }));
}

fn rule(surface: &mut Surface<'_>, y: f32) {
    let mut path = PathBuilder::new();
    if let Some(rect) = Rect::from_xywh(MARGIN, y, PAGE_W - 2.0 * MARGIN, 0.75) {
        path.push_rect(rect);
    }
    if let Some(path) = path.finish() {
        color(surface, 200, 200, 200);
        surface.draw_path(&path);
    }
}

fn text(surface: &mut Surface<'_>, font: &Font, x: f32, y: f32, size: f32, value: &str) {
    surface.draw_text(
        Point::from_xy(x, y),
        font.clone(),
        size,
        value,
        false,
        TextDirection::Auto,
    );
}

fn measure_text_width(font_bytes: &[u8], size: f32, value: &str) -> f32 {
    let Ok(font_ref) = FontRef::from_index(font_bytes, 0) else {
        return (value.chars().count() as f32) * size * 0.52;
    };
    let charmap = font_ref.charmap();
    let metrics = font_ref.glyph_metrics(
        skrifa::instance::Size::new(size),
        skrifa::instance::LocationRef::default(),
    );
    value
        .chars()
        .map(|ch| {
            charmap
                .map(ch)
                .and_then(|gid| metrics.advance_width(gid))
                .unwrap_or(size * 0.5)
        })
        .sum()
}

fn draw_qr(surface: &mut Surface<'_>, x: f32, y: f32, size_pt: f32, payload: &str) {
    let Ok(qr) = QrCode::encode_text(payload, QrCodeEcc::Medium) else {
        return;
    };
    let n = qr.size().max(1);
    let cell = size_pt / (n as f32);
    let mut path = PathBuilder::new();
    for row in 0..n {
        for col in 0..n {
            if qr.get_module(col, row)
                && let Some(rect) = Rect::from_xywh(
                    x + (col as f32) * cell,
                    y + (row as f32) * cell,
                    cell + 0.05,
                    cell + 0.05,
                )
            {
                path.push_rect(rect);
            }
        }
    }
    if let Some(finished) = path.finish() {
        color(surface, 20, 20, 20);
        surface.draw_path(&finished);
    }
}

/// Render a checkout receipt. CPU-bound: call it from `spawn_blocking`.
pub fn render(receipt: &ReceiptPdf) -> Result<Vec<u8>, String> {
    render_folio_pdf(&FolioPdf {
        hotel: receipt.hotel.clone(),
        heading: receipt.heading.clone(),
        subtitle: receipt.guest_name.clone(),
        rows: receipt.rows.clone(),
        qr_payload: None,
    })
}

/// Render a checkout receipt with optional non-void `booking_services` line items.
/// Preserves [`render`] byte-for-byte when `services` is empty.
pub fn render_with_services(
    receipt: &ReceiptPdf,
    services: &[FolioServiceLine],
) -> Result<Vec<u8>, String> {
    render_folio_pdf_with_services(
        &FolioPdf {
            hotel: receipt.hotel.clone(),
            heading: receipt.heading.clone(),
            subtitle: receipt.guest_name.clone(),
            rows: receipt.rows.clone(),
            qr_payload: None,
        },
        services,
    )
}

/// Render a multi-page receipt/folio PDF with vector QR verification and
/// `skrifa`-measured right-aligned values. CPU-bound: call via `spawn_blocking`.
pub fn render_folio_pdf(folio: &FolioPdf) -> Result<Vec<u8>, String> {
    render_folio_pdf_internal(folio, &[])
}

/// Render a multi-page receipt/folio PDF including non-void `booking_services`
/// line items when `services` is non-empty. When `services` is empty, returns
/// the exact same PDF as [`render_folio_pdf`].
pub fn render_folio_pdf_with_services(
    folio: &FolioPdf,
    services: &[FolioServiceLine],
) -> Result<Vec<u8>, String> {
    if services.is_empty() {
        return render_folio_pdf(folio);
    }
    render_folio_pdf_internal(folio, services)
}

fn draw_folio_row(
    surface: &mut Surface<'_>,
    loaded: &LoadedFont,
    y: &mut f32,
    label: &str,
    value: &str,
) {
    color(surface, 100, 100, 100);
    text(surface, &loaded.krilla_font, MARGIN, *y, 11.0, label);
    color(surface, 20, 20, 20);
    let value_w = measure_text_width(&loaded.bytes, 11.0, value);
    let value_x = (RIGHT_EDGE - value_w).max(MARGIN + 180.0);
    text(surface, &loaded.krilla_font, value_x, *y, 11.0, value);
    *y += 10.0;
    rule(surface, *y);
    *y += 20.0;
}

fn render_folio_pdf_internal(
    folio: &FolioPdf,
    services: &[FolioServiceLine],
) -> Result<Vec<u8>, String> {
    let loaded = font()?;
    let font_ref = &loaded.krilla_font;
    let mut document = Document::new();
    let settings = PageSettings::from_wh(PAGE_W, PAGE_H).ok_or("invalid page size")?;

    let mut page_num = 1usize;
    let mut page = document.start_page_with(settings.clone());
    let mut surface = page.surface();

    let mut y = MARGIN + 18.0;
    color(&mut surface, 20, 20, 20);
    text(&mut surface, font_ref, MARGIN, y, 20.0, &folio.hotel);
    y += 30.0;
    color(&mut surface, 60, 60, 60);
    text(&mut surface, font_ref, MARGIN, y, 14.0, &folio.heading);
    y += 22.0;
    text(&mut surface, font_ref, MARGIN, y, 11.0, &folio.subtitle);
    y += 16.0;
    rule(&mut surface, y);
    y += 26.0;

    for (label, value) in &folio.rows {
        if y > CONTENT_MAX_Y {
            color(&mut surface, 130, 130, 130);
            text(
                &mut surface,
                font_ref,
                MARGIN,
                FOOTER_Y,
                9.0,
                &format!("{} · {}", folio.hotel, page_num),
            );
            surface.finish();
            page.finish();

            page_num += 1;
            page = document.start_page_with(settings.clone());
            surface = page.surface();
            y = MARGIN + 18.0;
            color(&mut surface, 60, 60, 60);
            text(&mut surface, font_ref, MARGIN, y, 11.0, &folio.heading);
            y += 14.0;
            rule(&mut surface, y);
            y += 22.0;
        }

        draw_folio_row(&mut surface, loaded, &mut y, label, value);
    }

    if !services.is_empty() {
        if y + 36.0 > CONTENT_MAX_Y {
            color(&mut surface, 130, 130, 130);
            text(
                &mut surface,
                font_ref,
                MARGIN,
                FOOTER_Y,
                9.0,
                &format!("{} · {}", folio.hotel, page_num),
            );
            surface.finish();
            page.finish();

            page_num += 1;
            page = document.start_page_with(settings.clone());
            surface = page.surface();
            y = MARGIN + 18.0;
            color(&mut surface, 60, 60, 60);
            text(&mut surface, font_ref, MARGIN, y, 11.0, &folio.heading);
            y += 14.0;
            rule(&mut surface, y);
            y += 22.0;
        }

        y += 6.0;
        color(&mut surface, 40, 40, 40);
        text(
            &mut surface,
            font_ref,
            MARGIN,
            y,
            12.0,
            "Additional Services",
        );
        y += 10.0;
        rule(&mut surface, y);
        y += 20.0;

        for item in services {
            if y > CONTENT_MAX_Y {
                color(&mut surface, 130, 130, 130);
                text(
                    &mut surface,
                    font_ref,
                    MARGIN,
                    FOOTER_Y,
                    9.0,
                    &format!("{} · {}", folio.hotel, page_num),
                );
                surface.finish();
                page.finish();

                page_num += 1;
                page = document.start_page_with(settings.clone());
                surface = page.surface();
                y = MARGIN + 18.0;
                color(&mut surface, 60, 60, 60);
                text(&mut surface, font_ref, MARGIN, y, 11.0, &folio.heading);
                y += 14.0;
                rule(&mut surface, y);
                y += 22.0;
            }
            draw_folio_row(&mut surface, loaded, &mut y, &item.label, &item.amount);
        }
    }

    if let Some(qr_payload) = folio.qr_payload.as_deref()
        && !qr_payload.trim().is_empty()
    {
        let qr_size = 72.0;
        if y + qr_size + 16.0 > CONTENT_MAX_Y {
            color(&mut surface, 130, 130, 130);
            text(
                &mut surface,
                font_ref,
                MARGIN,
                FOOTER_Y,
                9.0,
                &format!("{} · {}", folio.hotel, page_num),
            );
            surface.finish();
            page.finish();

            page_num += 1;
            page = document.start_page_with(settings);
            surface = page.surface();
            y = MARGIN + 18.0;
        }
        draw_qr(&mut surface, MARGIN, y + 6.0, qr_size, qr_payload);
    }

    color(&mut surface, 130, 130, 130);
    text(
        &mut surface,
        font_ref,
        MARGIN,
        FOOTER_Y,
        9.0,
        &format!("{} · {}", folio.hotel, page_num),
    );
    surface.finish();
    page.finish();

    document
        .finish()
        .map_err(|e| format!("receipt PDF could not be written: {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ReceiptPdf {
        ReceiptPdf {
            hotel: "Salim Inn".to_string(),
            heading: "您的收据".to_string(),
            guest_name: "张伟 Zhang Wei".to_string(),
            rows: vec![
                ("预订".to_string(), "B-1004".to_string()),
                ("發票".to_string(), "INV-2026-000123".to_string()),
                ("Jumlah dibayar".to_string(), "1234.50".to_string()),
            ],
        }
    }

    #[test]
    fn renders_a_small_pdf_with_a_subset_cjk_font() {
        let pdf = render(&sample()).expect("receipt renders");
        assert!(pdf.starts_with(b"%PDF"), "not a PDF");
        // The full font is ~19 MB; anything near that means subsetting broke
        // and every receipt email would be rejected by mail servers.
        assert!(pdf.len() < 300 * 1024, "receipt PDF is {} bytes", pdf.len());
    }

    #[test]
    fn renders_with_no_rows() {
        let mut receipt = sample();
        receipt.rows.clear();
        assert!(render(&receipt).is_ok());
    }

    #[test]
    fn renders_multipage_folio_with_qr() {
        let rows = (1..=45)
            .map(|i| {
                (
                    format!("Room Night #{i}"),
                    format!("RM {:.2}", 150.0 + i as f64),
                )
            })
            .collect();
        let pdf = render_folio_pdf(&FolioPdf {
            hotel: "Salim Inn".to_string(),
            heading: "Tax Invoice INV-202612-0001".to_string(),
            subtitle: "Guest A".to_string(),
            rows,
            qr_payload: Some("https://saliminn.example/verify/INV-202612-0001".to_string()),
        })
        .expect("multipage folio renders");
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() < 400 * 1024, "pdf size {} bytes", pdf.len());
    }

    #[test]
    fn folio_with_empty_services_matches_original_bytes() {
        let folio = FolioPdf {
            hotel: "Salim Inn".to_string(),
            heading: "Invoice INV-202612-0002".to_string(),
            subtitle: "Guest B".to_string(),
            rows: vec![("Room".to_string(), "101".to_string())],
            qr_payload: None,
        };
        let baseline = render_folio_pdf(&folio).expect("baseline renders");
        let with_empty = render_folio_pdf_with_services(&folio, &[]).expect("empty renders");
        assert_eq!(baseline, with_empty);
    }

    #[test]
    fn renders_folio_with_booking_service_lines() {
        let folio = FolioPdf {
            hotel: "Salim Inn".to_string(),
            heading: "Invoice INV-202612-0003".to_string(),
            subtitle: "Guest C".to_string(),
            rows: vec![("Room".to_string(), "102".to_string())],
            qr_payload: Some("invoice:INV-202612-0003:10".to_string()),
        };
        let services = vec![
            FolioServiceLine {
                label: "Breakfast Buffet x2 (guest)".to_string(),
                amount: "MYR 75.60".to_string(),
            },
            FolioServiceLine {
                label: "Airport Transfer x1 (company)".to_string(),
                amount: "MYR 120.00".to_string(),
            },
        ];
        let pdf = render_folio_pdf_with_services(&folio, &services).expect("services PDF renders");
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() < 400 * 1024, "pdf size {} bytes", pdf.len());
    }
}
