pub mod pdf;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn register_pdf_font(name: &str, bytes: &[u8]) -> Result<(), JsValue> {
    pdf::cache_font(name, bytes.to_vec()).map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn has_pdf_font(name: &str) -> bool {
    pdf::has_cached_font(name)
}

#[wasm_bindgen]
pub fn render_table_report_pdf_cached(
    spec_json: &str,
    regular_key: &str,
    bold_key: Option<String>,
) -> Result<Vec<u8>, JsValue> {
    pdf::render_table_report_pdf_cached(spec_json, regular_key, bold_key.as_deref())
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn render_table_report_pdf(
    spec_json: &str,
    regular_font: &[u8],
    bold_font: Option<Vec<u8>>,
) -> Result<Vec<u8>, JsValue> {
    pdf::render_table_report_pdf(spec_json, regular_font, bold_font.as_deref())
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn render_folio_pdf_cached(
    spec_json: &str,
    regular_key: &str,
    bold_key: Option<String>,
) -> Result<Vec<u8>, JsValue> {
    pdf::render_folio_pdf_cached(spec_json, regular_key, bold_key.as_deref())
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn render_folio_pdf(
    spec_json: &str,
    regular_font: &[u8],
    bold_font: Option<Vec<u8>>,
) -> Result<Vec<u8>, JsValue> {
    pdf::render_folio_pdf(spec_json, regular_font, bold_font.as_deref())
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn render_image_pdf(image_bytes: &[u8], mime_type: &str) -> Result<Vec<u8>, JsValue> {
    pdf::render_image_pdf(image_bytes, mime_type).map_err(|e| JsValue::from_str(&e))
}
