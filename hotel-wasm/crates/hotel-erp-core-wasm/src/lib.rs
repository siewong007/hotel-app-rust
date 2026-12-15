pub mod backup;
pub mod csv_export;
pub mod ekyc_validate;
pub mod image_prep;
pub mod ledger;
pub mod pricing;
pub mod qr;
pub mod search;
pub mod template_diff;
pub mod timeline;

use wasm_bindgen::prelude::*;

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
pub fn strip_image_metadata(bytes: &[u8]) -> Vec<u8> {
    image_prep::strip_image_metadata(bytes)
}

#[wasm_bindgen]
pub fn read_jpeg_exif_orientation(bytes: &[u8]) -> u8 {
    image_prep::read_jpeg_exif_orientation(bytes)
}

#[wasm_bindgen]
pub fn assess_luma_sharpness(luma: &[u8], width: u32, height: u32) -> f32 {
    image_prep::assess_luma_sharpness(luma, width, height)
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

#[wasm_bindgen]
pub fn sum_money_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::SumMoneyInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid sum money input: {e}")))?;
    let out = pricing::sum_money(&input.values);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize money sum: {e}")))
}

#[wasm_bindgen]
pub fn calculate_effective_tax_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::EffectiveTaxInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid effective tax input: {e}")))?;
    let out = pricing::calculate_effective_tax(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize effective tax: {e}")))
}

#[wasm_bindgen]
pub fn project_bulk_rates_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::BulkRateProjectionInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid bulk rate projection input: {e}")))?;
    let out = pricing::project_bulk_rates(&input).map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize bulk rate projection: {e}")))
}

#[wasm_bindgen]
pub fn simulate_channel_pricing_json(input_json: &str) -> Result<String, JsValue> {
    let input: pricing::ChannelPricingInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid channel pricing input: {e}")))?;
    let out = pricing::simulate_channel_pricing(&input);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize channel pricing: {e}")))
}

#[wasm_bindgen]
pub fn render_qr_svg_path(payload: &str, ecl: &str) -> Result<String, JsValue> {
    let out = qr::render_qr_svg_path(payload, ecl).map_err(|e| JsValue::from_str(&e))?;
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize QR output: {e}")))
}

#[wasm_bindgen]
pub fn validate_mrz_json(lines_json: &str) -> Result<String, JsValue> {
    let lines: Vec<String> = serde_json::from_str(lines_json)
        .map_err(|e| JsValue::from_str(&format!("invalid MRZ lines JSON: {e}")))?;
    let out = ekyc_validate::validate_mrz(&lines);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize MRZ result: {e}")))
}

#[wasm_bindgen]
pub fn validate_mykad_json(nric: &str, reference_year: Option<i32>) -> Result<String, JsValue> {
    let out = ekyc_validate::validate_mykad_with_reference_year(nric, reference_year);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize MyKad result: {e}")))
}

#[wasm_bindgen]
pub fn assess_document_sobel_framing(rgba: &[u8], width: u32, height: u32) -> Result<f32, JsValue> {
    ekyc_validate::assess_document_sobel_framing(rgba, width, height)
        .map_err(|e| JsValue::from_str(&e))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtractTemplateVarsInput {
    subject: String,
    body_html: String,
    body_text: Option<String>,
    #[serde(default)]
    allowed: Vec<String>,
}

#[wasm_bindgen]
pub fn extract_template_variables_json(input_json: &str) -> Result<String, JsValue> {
    let input: ExtractTemplateVarsInput = serde_json::from_str(input_json)
        .map_err(|e| JsValue::from_str(&format!("invalid template variables input: {e}")))?;
    let out = template_diff::extract_template_variables(
        &input.subject,
        &input.body_html,
        input.body_text.as_deref(),
        &input.allowed,
    );
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize template variables: {e}")))
}

#[wasm_bindgen]
pub fn diff_lines_json(before: &str, after: &str) -> Result<String, JsValue> {
    let out = template_diff::diff_lines(before, after);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize line diff: {e}")))
}

#[wasm_bindgen]
pub fn inspect_backup_header_json(bytes: &[u8]) -> Result<String, JsValue> {
    let out = backup::inspect_backup_header(bytes);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("failed to serialize backup header: {e}")))
}
