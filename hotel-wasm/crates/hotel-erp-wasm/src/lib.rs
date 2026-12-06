pub mod csv_export;
pub mod image_prep;
pub mod ledger;
pub mod pdf;
pub mod pricing;
pub mod search;
pub mod timeline;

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

#[wasm_bindgen]
pub fn calculate_charges_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::ChargesInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid charges input: {e}")))?;
    let out = pricing::calculate_charges(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize charges: {e}")))
}

#[wasm_bindgen]
pub fn calculate_promotion_pricing_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::PromotionInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid promotion input: {e}")))?;
    let out = pricing::calculate_promotion(&input).map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize promotion: {e}")))
}

#[wasm_bindgen]
pub fn strip_jpeg_exif(bytes: &[u8]) -> Vec<u8> {
    image_prep::strip_jpeg_exif(bytes)
}

#[wasm_bindgen]
pub fn assess_luma_sharpness(luma: &[u8], width: u32, height: u32) -> f32 {
    image_prep::assess_luma_sharpness(luma, width, height)
}

#[wasm_bindgen]
pub fn calculate_stay_quote_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::StayQuoteInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid stay quote input: {e}")))?;
    let out = pricing::calculate_stay_quote(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize stay quote: {e}")))
}

#[wasm_bindgen]
pub fn project_bulk_inventory_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::BulkInventoryInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid bulk inventory input: {e}")))?;
    let out = pricing::project_bulk_inventory(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize bulk inventory: {e}")))
}

#[wasm_bindgen]
pub fn aggregate_customer_ledgers_json(input_json: &str) -> Result<String, JsValue> {
    let input: ledger::LedgerAggregateInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid ledger aggregate input: {e}")))?;
    let out = ledger::aggregate_customer_ledgers(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize ledger aggregate: {e}")))
}

#[wasm_bindgen]
pub fn allocate_company_payment_json(input_json: &str) -> Result<String, JsValue> {
    let input: ledger::PaymentAllocationInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid payment allocation input: {e}")))?;
    let out = ledger::allocate_company_payment(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize payment allocation: {e}")))
}

#[wasm_bindgen]
pub fn layout_reservation_timeline_json(input_json: &str) -> Result<String, JsValue> {
    let input: timeline::TimelineLayoutInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid timeline layout input: {e}")))?;
    let out = timeline::layout_reservation_timeline(&input).map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize timeline layout: {e}")))
}

#[wasm_bindgen]
pub fn build_safe_csv_bytes(rows_json: &str, include_bom: bool) -> Result<Vec<u8>, JsValue> {
    let rows: Vec<Vec<String>> = serde_json::from_str(rows_json)
        .map_err(|e| JsValue::from_str(&format!("invalid csv rows: {e}")))?;
    Ok(csv_export::build_safe_csv_bytes(&rows, include_bom))
}

#[wasm_bindgen]
pub fn analyze_document_image_metrics_json(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<String, JsValue> {
    let metrics = image_prep::analyze_document_image_metrics(rgba, width, height)
        .map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&metrics)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize image metrics: {e}")))
}

#[wasm_bindgen]
pub fn search_help_documents_json(docs_json: &str, query_json: &str) -> Result<String, JsValue> {
    let docs: Vec<search::SearchDocumentInput> = serde_json::from_str(docs_json)
        .map_err(|e| JsValue::from_str(&format!("invalid search documents: {e}")))?;
    let query: search::SearchQueryInput = serde_json::from_str(query_json)
        .map_err(|e| JsValue::from_str(&format!("invalid search query: {e}")))?;
    let hits = search::search_help_documents(&docs, &query);
    serde_json::to_string(&hits)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize search hits: {e}")))
}

#[wasm_bindgen]
pub struct HelpSearchIndex {
    inner: search::BuiltSearchIndex,
}

#[wasm_bindgen]
impl HelpSearchIndex {
    #[wasm_bindgen(constructor)]
    pub fn new(docs_json: &str) -> Result<HelpSearchIndex, JsValue> {
        let docs: Vec<search::SearchDocumentInput> = serde_json::from_str(docs_json)
            .map_err(|e| JsValue::from_str(&format!("invalid search documents: {e}")))?;
        Ok(Self {
            inner: search::BuiltSearchIndex::build(&docs),
        })
    }

    #[wasm_bindgen]
    pub fn search_json(&self, query_json: &str) -> Result<String, JsValue> {
        let query: search::SearchQueryInput = serde_json::from_str(query_json)
            .map_err(|e| JsValue::from_str(&format!("invalid search query: {e}")))?;
        let hits = self.inner.search(&query);
        serde_json::to_string(&hits)
            .map_err(|e| JsValue::from_str(&format!("failed to serialize search hits: {e}")))
    }
}
