use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, TextDirection};
use serde::Deserialize;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size as SkrifaSize};
use skrifa::raw::FontRef;

const MM_TO_PT: f32 = 72.0 / 25.4;
const A4_SHORT_PT: f32 = 595.28;
const A4_LONG_PT: f32 = 841.89;
const FOOTER_RESERVE_MM: f32 = 14.0;

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubtitleLine {
    pub text: String,
    #[serde(default = "default_subtitle_size")]
    pub size: f32,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub align: TextAlign,
}

fn default_subtitle_size() -> f32 {
    10.0
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ColumnSpec {
    pub width_mm: Option<f32>,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default)]
    pub bold: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SectionSpec {
    pub heading: Option<String>,
    #[serde(default = "default_heading_size")]
    pub heading_size: f32,
    #[serde(default)]
    pub page_break_before: bool,
    #[serde(default = "default_true")]
    pub show_head: bool,
    #[serde(default)]
    pub head: Vec<String>,
    pub head_fill: Option<[u8; 3]>,
    pub head_text_color: Option<[u8; 3]>,
    #[serde(default)]
    pub body: Vec<Vec<String>>,
    pub foot: Option<Vec<String>>,
    pub foot_fill: Option<[u8; 3]>,
    #[serde(default)]
    pub columns: Vec<ColumnSpec>,
    #[serde(default = "default_table_font_size")]
    pub font_size: f32,
    #[serde(default = "default_cell_pad_mm")]
    pub cell_padding_mm: f32,
    #[serde(default = "default_true")]
    pub grid_border: bool,
}

fn default_heading_size() -> f32 {
    13.0
}

fn default_table_font_size() -> f32 {
    8.5
}

fn default_cell_pad_mm() -> f32 {
    2.0
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct TableReportSpec {
    #[serde(default)]
    pub orientation: Orientation,
    #[serde(default = "default_margin_mm")]
    pub margin_mm: f32,
    pub title: String,
    #[serde(default)]
    pub title_align: TextAlign,
    #[serde(default = "default_title_size")]
    pub title_size: f32,
    #[serde(default)]
    pub subtitle_lines: Vec<SubtitleLine>,
    #[serde(default)]
    pub sections: Vec<SectionSpec>,
    pub footer_template: Option<String>,
}

fn default_margin_mm() -> f32 {
    14.0
}

fn default_title_size() -> f32 {
    16.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct FolioMetaRow {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FolioMetaColumn {
    pub heading: String,
    #[serde(default)]
    pub rows: Vec<FolioMetaRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FolioTotalsRow {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub bold: bool,
    pub accent_color: Option<[u8; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FolioQrCodeSpec {
    pub payload: String,
    pub caption: Option<String>,
    #[serde(default = "default_qr_size_mm")]
    pub size_mm: f32,
}

fn default_qr_size_mm() -> f32 {
    24.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct FolioPdfSpec {
    #[serde(default)]
    pub orientation: Orientation,
    #[serde(default = "default_margin_mm")]
    pub margin_mm: f32,
    pub hotel_name: String,
    pub hotel_subtitle: Option<String>,
    pub document_title: String,
    pub document_badge: Option<String>,
    pub accent_color: Option<[u8; 3]>,
    #[serde(default)]
    pub meta_columns: Vec<FolioMetaColumn>,
    #[serde(default)]
    pub sections: Vec<SectionSpec>,
    #[serde(default)]
    pub totals: Vec<FolioTotalsRow>,
    #[serde(default)]
    pub notes: Vec<String>,
    pub footer_template: Option<String>,
    #[serde(default)]
    pub qr_code: Option<FolioQrCodeSpec>,
}

#[derive(Clone)]
pub struct CachedPdfFont {
    pub krilla_font: Font,
    raw_bytes: Arc<Vec<u8>>,
}

impl CachedPdfFont {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let arc = Arc::new(bytes);
        let krilla_font =
            Font::new(arc.clone().into(), 0).ok_or_else(|| "invalid font file".to_string())?;
        Ok(Self {
            krilla_font,
            raw_bytes: arc,
        })
    }

    fn measure_width(&self, text: &str, font_size_pt: f32) -> f32 {
        let Ok(font_ref) = FontRef::from_index(self.raw_bytes.as_slice(), 0) else {
            return (text.chars().count() as f32) * font_size_pt * 0.55;
        };
        let charmap = font_ref.charmap();
        let metrics = font_ref.glyph_metrics(SkrifaSize::new(font_size_pt), LocationRef::default());
        let mut total = 0.0f32;
        for ch in text.chars() {
            let gid = charmap.map(ch).unwrap_or_default();
            total += metrics.advance_width(gid).unwrap_or(font_size_pt * 0.5);
        }
        total
    }

    fn measurer(&self, font_size_pt: f32) -> LineWidthMeasurer<'_> {
        LineWidthMeasurer::new(self.raw_bytes.as_slice(), font_size_pt)
    }
}

struct LineWidthMeasurer<'a> {
    inner: Option<(
        skrifa::charmap::Charmap<'a>,
        skrifa::metrics::GlyphMetrics<'a>,
    )>,
    ascii_advances: [f32; 128],
    non_ascii: HashMap<char, f32>,
    font_size_pt: f32,
}

impl<'a> LineWidthMeasurer<'a> {
    fn new(raw_bytes: &'a [u8], font_size_pt: f32) -> Self {
        let fallback_w = font_size_pt * 0.55;
        let Ok(font_ref) = FontRef::from_index(raw_bytes, 0) else {
            return Self {
                inner: None,
                ascii_advances: [fallback_w; 128],
                non_ascii: HashMap::new(),
                font_size_pt,
            };
        };
        let charmap = font_ref.charmap();
        let metrics = font_ref.glyph_metrics(SkrifaSize::new(font_size_pt), LocationRef::default());
        let default_adv = font_size_pt * 0.5;
        let mut ascii_advances = [default_adv; 128];
        for (code, slot) in ascii_advances.iter_mut().enumerate() {
            let ch = char::from(code as u8);
            let gid = charmap.map(ch).unwrap_or_default();
            *slot = metrics.advance_width(gid).unwrap_or(default_adv);
        }
        Self {
            inner: Some((charmap, metrics)),
            ascii_advances,
            non_ascii: HashMap::new(),
            font_size_pt,
        }
    }

    fn char_width(&mut self, ch: char) -> f32 {
        if (ch as u32) < 128 {
            return self.ascii_advances[ch as usize];
        }
        if let Some(&cached) = self.non_ascii.get(&ch) {
            return cached;
        }
        let width = match &self.inner {
            Some((charmap, metrics)) => {
                let gid = charmap.map(ch).unwrap_or_default();
                metrics
                    .advance_width(gid)
                    .unwrap_or(self.font_size_pt * 0.5)
            }
            None => self.font_size_pt * 0.55,
        };
        self.non_ascii.insert(ch, width);
        width
    }
}

thread_local! {
    static FONT_CACHE: RefCell<HashMap<String, CachedPdfFont>> = RefCell::new(HashMap::new());
}

pub fn cache_font(name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let cached = CachedPdfFont::from_bytes(bytes)?;
    FONT_CACHE.with(|cell| {
        cell.borrow_mut().insert(name.to_string(), cached);
    });
    Ok(())
}

pub fn has_cached_font(name: &str) -> bool {
    FONT_CACHE.with(|cell| cell.borrow().contains_key(name))
}

fn get_cached_font(name: &str) -> Option<CachedPdfFont> {
    FONT_CACHE.with(|cell| cell.borrow().get(name).cloned())
}

fn wrap_text(
    font: &CachedPdfFont,
    text: &str,
    font_size_pt: f32,
    max_width_pt: f32,
) -> Vec<String> {
    if text.is_empty() || max_width_pt <= 4.0 {
        return vec![text.to_string()];
    }
    let mut measurer = font.measurer(font_size_pt);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_w = 0.0f32;
        let mut last_break: Option<(usize, f32)> = None;
        for ch in raw_line.chars() {
            let cw = measurer.char_width(ch);
            current.push(ch);
            current_w += cw;
            if ch.is_whitespace() || matches!(ch, '-' | '/' | '_') {
                last_break = Some((current.len(), current_w));
            }
            if current_w > max_width_pt && current.chars().count() > 1 {
                if let Some((bp, wb)) = last_break.filter(|&(b, _)| b > 0 && b < current.len()) {
                    let head = current[..bp].trim_end().to_string();
                    let tail = current[bp..].to_string();
                    if !head.is_empty() {
                        lines.push(head);
                    }
                    current = tail;
                    current_w = (current_w - wb).max(0.0);
                    last_break = None;
                } else {
                    let last = current.pop();
                    if !current.is_empty() {
                        lines.push(current);
                    }
                    current = last.map(|c| c.to_string()).unwrap_or_default();
                    current_w = cw;
                    last_break = None;
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn draw_filled_rect(surface: &mut Surface<'_>, x: f32, y: f32, w: f32, h: f32, color: [u8; 3]) {
    let mut pb = PathBuilder::new();
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        pb.push_rect(rect);
    }
    if let Some(path) = pb.finish() {
        surface.set_stroke(None);
        surface.set_fill(Some(Fill {
            paint: rgb::Color::new(color[0], color[1], color[2]).into(),
            ..Default::default()
        }));
        surface.draw_path(&path);
    }
}

fn draw_rect_border(
    surface: &mut Surface<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: [u8; 3],
    width_pt: f32,
) {
    let mut pb = PathBuilder::new();
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        pb.push_rect(rect);
    }
    if let Some(path) = pb.finish() {
        surface.set_fill(None);
        surface.set_stroke(Some(Stroke {
            paint: rgb::Color::new(color[0], color[1], color[2]).into(),
            width: width_pt,
            ..Default::default()
        }));
        surface.draw_path(&path);
    }
}

struct TextDrawStyle {
    x: f32,
    y: f32,
    width: f32,
    font_size: f32,
    align: TextAlign,
    color: [u8; 3],
}

fn draw_aligned_text(
    surface: &mut Surface<'_>,
    font: &CachedPdfFont,
    text: &str,
    style: TextDrawStyle,
) {
    if text.is_empty() {
        return;
    }
    let text_w = font.measure_width(text, style.font_size);
    let draw_x = match style.align {
        TextAlign::Left => style.x,
        TextAlign::Center => style.x + (style.width - text_w).max(0.0) * 0.5,
        TextAlign::Right => style.x + (style.width - text_w).max(0.0),
    };
    surface.set_stroke(None);
    surface.set_fill(Some(Fill {
        paint: rgb::Color::new(style.color[0], style.color[1], style.color[2]).into(),
        ..Default::default()
    }));
    surface.draw_text(
        Point::from_xy(draw_x, style.y),
        font.krilla_font.clone(),
        style.font_size,
        text,
        false,
        TextDirection::Auto,
    );
}

#[derive(Clone)]
struct PreparedRow {
    cells: Vec<Vec<String>>,
    height_pt: f32,
    fill: Option<[u8; 3]>,
    text_color: [u8; 3],
    is_header: bool,
    is_footer: bool,
}

#[derive(Clone)]
enum DrawCmd {
    FilledRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [u8; 3],
    },
    BorderRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [u8; 3],
        width_pt: f32,
    },
    StyledText {
        text: String,
        x: f32,
        y: f32,
        width: f32,
        size: f32,
        bold: bool,
        align: TextAlign,
        color: [u8; 3],
    },
    Heading {
        text: String,
        size: f32,
        y: f32,
    },
    TableRow {
        row: PreparedRow,
        y: f32,
        col_widths: Vec<f32>,
        col_aligns: Vec<TextAlign>,
        col_bold: Vec<bool>,
        font_size: f32,
        pad_pt: f32,
        grid_border: bool,
    },
}

fn compute_col_widths(section: &SectionSpec, content_w_pt: f32) -> Vec<f32> {
    let col_count = section
        .head
        .len()
        .max(section.columns.len())
        .max(section.body.first().map_or(0, Vec::len))
        .max(section.foot.as_ref().map_or(0, Vec::len))
        .max(1);

    let mut fixed_sum = 0.0f32;
    let mut flex_count = 0usize;
    let mut raw_widths = vec![None; col_count];
    for (i, slot) in raw_widths.iter_mut().enumerate() {
        if let Some(w_mm) = section.columns.get(i).and_then(|c| c.width_mm) {
            let w_pt = (w_mm * MM_TO_PT).max(16.0);
            *slot = Some(w_pt);
            fixed_sum += w_pt;
        } else {
            flex_count += 1;
        }
    }

    if flex_count > 0 {
        let remaining = (content_w_pt - fixed_sum).max(flex_count as f32 * 24.0);
        let each = remaining / (flex_count as f32);
        raw_widths.into_iter().map(|w| w.unwrap_or(each)).collect()
    } else if fixed_sum > content_w_pt && fixed_sum > 0.0 {
        let scale = content_w_pt / fixed_sum;
        raw_widths
            .into_iter()
            .map(|w| w.unwrap_or(30.0) * scale)
            .collect()
    } else {
        raw_widths.into_iter().map(|w| w.unwrap_or(30.0)).collect()
    }
}

struct RowStyle {
    font_size: f32,
    pad_pt: f32,
    fill: Option<[u8; 3]>,
    text_color: [u8; 3],
    is_header: bool,
    is_footer: bool,
}

fn prepare_row(
    cells: &[String],
    col_widths: &[f32],
    col_bold: &[bool],
    regular: &CachedPdfFont,
    bold: &CachedPdfFont,
    style: RowStyle,
) -> PreparedRow {
    let line_h = style.font_size * 1.28;
    let mut max_lines = 1usize;
    let mut wrapped = Vec::with_capacity(col_widths.len());
    for (idx, &w) in col_widths.iter().enumerate() {
        let text = cells.get(idx).map(String::as_str).unwrap_or("");
        let f = if style.is_header || style.is_footer || *col_bold.get(idx).unwrap_or(&false) {
            bold
        } else {
            regular
        };
        let lines = wrap_text(f, text, style.font_size, (w - style.pad_pt * 2.0).max(8.0));
        max_lines = max_lines.max(lines.len());
        wrapped.push(lines);
    }
    let height_pt = (max_lines as f32) * line_h + style.pad_pt * 2.0;
    PreparedRow {
        cells: wrapped,
        height_pt,
        fill: style.fill,
        text_color: style.text_color,
        is_header: style.is_header,
        is_footer: style.is_footer,
    }
}

pub fn render_table_report_pdf_with_fonts(
    spec_json: &str,
    regular: &CachedPdfFont,
    bold: &CachedPdfFont,
) -> Result<Vec<u8>, String> {
    let spec: TableReportSpec =
        serde_json::from_str(spec_json).map_err(|e| format!("invalid report spec: {e}"))?;

    let (page_w, page_h) = match spec.orientation {
        Orientation::Portrait => (A4_SHORT_PT, A4_LONG_PT),
        Orientation::Landscape => (A4_LONG_PT, A4_SHORT_PT),
    };
    let margin_pt = (spec.margin_mm.max(6.0)) * MM_TO_PT;
    let content_w = (page_w - margin_pt * 2.0).max(100.0);
    let bottom_limit = page_h - FOOTER_RESERVE_MM * MM_TO_PT;
    let top_start = margin_pt + 14.0;

    let mut pages: Vec<Vec<DrawCmd>> = vec![Vec::new()];
    let mut cur_y = top_start;

    // Report title + subtitles on page 1
    if !spec.title.is_empty() {
        let title_lines = wrap_text(bold, &spec.title, spec.title_size, content_w);
        let step = spec.title_size * 1.25;
        for line in title_lines {
            let align_line = line;
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::Heading {
                    text: match spec.title_align {
                        TextAlign::Center => format!("\x01C{align_line}"),
                        TextAlign::Right => format!("\x01R{align_line}"),
                        TextAlign::Left => align_line,
                    },
                    size: spec.title_size,
                    y: cur_y,
                });
            }
            cur_y += step;
        }
        cur_y += 4.0;
    }

    for sub in &spec.subtitle_lines {
        let font = if sub.bold { bold } else { regular };
        let sub_lines = wrap_text(font, &sub.text, sub.size, content_w);
        let step = sub.size * 1.3;
        for line in sub_lines {
            let tag = if sub.bold {
                match sub.align {
                    TextAlign::Center => "\x02C",
                    TextAlign::Right => "\x02R",
                    TextAlign::Left => "\x02L",
                }
            } else {
                match sub.align {
                    TextAlign::Center => "\x01C",
                    TextAlign::Right => "\x01R",
                    TextAlign::Left => "\x01L",
                }
            };
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::Heading {
                    text: format!("{tag}{line}"),
                    size: sub.size,
                    y: cur_y,
                });
            }
            cur_y += step;
        }
    }
    if !spec.title.is_empty() || !spec.subtitle_lines.is_empty() {
        cur_y += 8.0;
    }

    for section in &spec.sections {
        if section.page_break_before && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            cur_y = top_start;
        }

        let col_widths = compute_col_widths(section, content_w);
        let col_count = col_widths.len();
        let col_aligns: Vec<TextAlign> = (0..col_count)
            .map(|i| section.columns.get(i).map_or(TextAlign::Left, |c| c.align))
            .collect();
        let col_bold: Vec<bool> = (0..col_count)
            .map(|i| section.columns.get(i).is_some_and(|c| c.bold))
            .collect();
        let pad_pt = section.cell_padding_mm.max(0.5) * MM_TO_PT;
        let head_fill = section.head_fill;
        let head_text = section.head_text_color.unwrap_or([0, 0, 0]);

        let header_row = if section.show_head && !section.head.is_empty() {
            Some(prepare_row(
                &section.head,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: head_fill,
                    text_color: head_text,
                    is_header: true,
                    is_footer: false,
                },
            ))
        } else {
            None
        };

        let heading_h = section
            .heading
            .as_ref()
            .filter(|h| !h.is_empty())
            .map_or(0.0, |_| section.heading_size * 1.45);
        let min_needed = heading_h + header_row.as_ref().map_or(0.0, |h| h.height_pt) + 22.0;
        if cur_y + min_needed > bottom_limit && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            cur_y = top_start;
        }

        if let Some(heading) = section.heading.as_ref().filter(|h| !h.is_empty()) {
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::Heading {
                    text: format!("\x02L{heading}"),
                    size: section.heading_size,
                    y: cur_y,
                });
            }
            cur_y += section.heading_size * 1.35;
        }

        let push_row = |pages: &mut Vec<Vec<DrawCmd>>, cur_y: &mut f32, row: PreparedRow| {
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::TableRow {
                    row: row.clone(),
                    y: *cur_y,
                    col_widths: col_widths.clone(),
                    col_aligns: col_aligns.clone(),
                    col_bold: col_bold.clone(),
                    font_size: section.font_size,
                    pad_pt,
                    grid_border: section.grid_border,
                });
            }
            *cur_y += row.height_pt;
        };

        if let Some(hdr) = &header_row {
            push_row(&mut pages, &mut cur_y, hdr.clone());
        }

        for raw_row in &section.body {
            let row = prepare_row(
                raw_row,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: None,
                    text_color: [20, 20, 20],
                    is_header: false,
                    is_footer: false,
                },
            );
            if cur_y + row.height_pt > bottom_limit && pages.last().is_some_and(|p| !p.is_empty()) {
                pages.push(Vec::new());
                cur_y = top_start;
                if let Some(hdr) = &header_row {
                    push_row(&mut pages, &mut cur_y, hdr.clone());
                }
            }
            push_row(&mut pages, &mut cur_y, row);
        }

        if let Some(foot_cells) = &section.foot {
            let foot = prepare_row(
                foot_cells,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: section.foot_fill.or(Some([240, 240, 240])),
                    text_color: [0, 0, 0],
                    is_header: false,
                    is_footer: true,
                },
            );
            if cur_y + foot.height_pt > bottom_limit && pages.last().is_some_and(|p| !p.is_empty())
            {
                pages.push(Vec::new());
                cur_y = top_start;
                if let Some(hdr) = &header_row {
                    push_row(&mut pages, &mut cur_y, hdr.clone());
                }
            }
            push_row(&mut pages, &mut cur_y, foot);
        }

        cur_y += 14.0;
    }

    let total_pages = pages.len();
    let settings = PageSettings::from_wh(page_w, page_h)
        .ok_or_else(|| "invalid A4 page settings".to_string())?;
    let mut doc = Document::new();

    for (page_idx, cmds) in pages.into_iter().enumerate() {
        let mut page = doc.start_page_with(settings.clone());
        let mut surface = page.surface();

        for cmd in cmds {
            match cmd {
                DrawCmd::Heading { text, size, y } => {
                    let (font_ref, align, body) = if let Some(rest) = text.strip_prefix("\x01C") {
                        (regular, TextAlign::Center, rest)
                    } else if let Some(rest) = text.strip_prefix("\x01R") {
                        (regular, TextAlign::Right, rest)
                    } else if let Some(rest) = text.strip_prefix("\x01L") {
                        (regular, TextAlign::Left, rest)
                    } else if let Some(rest) = text.strip_prefix("\x02C") {
                        (bold, TextAlign::Center, rest)
                    } else if let Some(rest) = text.strip_prefix("\x02R") {
                        (bold, TextAlign::Right, rest)
                    } else if let Some(rest) = text.strip_prefix("\x02L") {
                        (bold, TextAlign::Left, rest)
                    } else {
                        (bold, TextAlign::Left, text.as_str())
                    };
                    draw_aligned_text(
                        &mut surface,
                        font_ref,
                        body,
                        TextDrawStyle {
                            x: margin_pt,
                            y,
                            width: content_w,
                            font_size: size,
                            align,
                            color: [0, 0, 0],
                        },
                    );
                }
                DrawCmd::FilledRect { x, y, w, h, color } => {
                    draw_filled_rect(&mut surface, x, y, w, h, color);
                }
                DrawCmd::BorderRect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    width_pt,
                } => {
                    draw_rect_border(&mut surface, x, y, w, h, color, width_pt);
                }
                DrawCmd::StyledText {
                    text,
                    x,
                    y,
                    width,
                    size,
                    bold: is_bold,
                    align,
                    color,
                } => {
                    let f = if is_bold { bold } else { regular };
                    draw_aligned_text(
                        &mut surface,
                        f,
                        &text,
                        TextDrawStyle {
                            x,
                            y,
                            width,
                            font_size: size,
                            align,
                            color,
                        },
                    );
                }
                DrawCmd::TableRow {
                    row,
                    y,
                    col_widths,
                    col_aligns,
                    col_bold,
                    font_size,
                    pad_pt,
                    grid_border,
                } => {
                    let mut x = margin_pt;
                    let line_h = font_size * 1.28;
                    for (idx, &w) in col_widths.iter().enumerate() {
                        if let Some(bg) = row.fill {
                            draw_filled_rect(&mut surface, x, y, w, row.height_pt, bg);
                        }
                        if grid_border {
                            draw_rect_border(
                                &mut surface,
                                x,
                                y,
                                w,
                                row.height_pt,
                                [120, 120, 120],
                                0.4,
                            );
                        }
                        let cell_font = if row.is_header
                            || row.is_footer
                            || *col_bold.get(idx).unwrap_or(&false)
                        {
                            bold
                        } else {
                            regular
                        };
                        let align = if row.is_footer && idx > 0 {
                            col_aligns.get(idx).copied().unwrap_or(TextAlign::Right)
                        } else {
                            col_aligns.get(idx).copied().unwrap_or(TextAlign::Left)
                        };
                        if let Some(lines) = row.cells.get(idx) {
                            let mut text_y = y + pad_pt + font_size * 0.85;
                            for line in lines {
                                draw_aligned_text(
                                    &mut surface,
                                    cell_font,
                                    line,
                                    TextDrawStyle {
                                        x: x + pad_pt,
                                        y: text_y,
                                        width: (w - pad_pt * 2.0).max(4.0),
                                        font_size,
                                        align,
                                        color: row.text_color,
                                    },
                                );
                                text_y += line_h;
                            }
                        }
                        x += w;
                    }
                }
            }
        }

        if let Some(tpl) = &spec.footer_template {
            let rendered = tpl
                .replace("{page}", &(page_idx + 1).to_string())
                .replace("{total}", &total_pages.to_string());
            draw_aligned_text(
                &mut surface,
                regular,
                &rendered,
                TextDrawStyle {
                    x: margin_pt,
                    y: page_h - 10.0 * MM_TO_PT,
                    width: content_w,
                    font_size: 8.0,
                    align: TextAlign::Left,
                    color: [140, 140, 140],
                },
            );
        }

        surface.finish();
        page.finish();
    }

    doc.finish()
        .map_err(|e| format!("failed to finalize PDF: {e:?}"))
}

pub fn render_table_report_pdf_cached(
    spec_json: &str,
    regular_key: &str,
    bold_key: Option<&str>,
) -> Result<Vec<u8>, String> {
    let regular =
        get_cached_font(regular_key).ok_or_else(|| format!("font not cached: {regular_key}"))?;
    let bold = bold_key
        .and_then(get_cached_font)
        .unwrap_or_else(|| regular.clone());
    render_table_report_pdf_with_fonts(spec_json, &regular, &bold)
}

pub fn render_table_report_pdf(
    spec_json: &str,
    regular_font: &[u8],
    bold_font: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let regular = CachedPdfFont::from_bytes(regular_font.to_vec())?;
    let bold = match bold_font {
        Some(b) if !b.is_empty() => CachedPdfFont::from_bytes(b.to_vec())?,
        _ => regular.clone(),
    };
    render_table_report_pdf_with_fonts(spec_json, &regular, &bold)
}

#[derive(Clone, Copy)]
struct PageMetrics {
    margin_pt: f32,
    top_start: f32,
    content_w: f32,
    bottom_limit: f32,
}

fn push_folio_sections(
    pages: &mut Vec<Vec<DrawCmd>>,
    cur_y: &mut f32,
    sections: &[SectionSpec],
    metrics: PageMetrics,
    regular: &CachedPdfFont,
    bold: &CachedPdfFont,
) {
    let margin_pt = metrics.margin_pt;
    let top_start = metrics.top_start;
    let content_w = metrics.content_w;
    let bottom_limit = metrics.bottom_limit;
    for section in sections {
        if section.page_break_before && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            *cur_y = top_start;
        }
        let col_widths = compute_col_widths(section, content_w);
        let col_count = col_widths.len();
        let col_aligns: Vec<TextAlign> = (0..col_count)
            .map(|i| section.columns.get(i).map_or(TextAlign::Left, |c| c.align))
            .collect();
        let col_bold: Vec<bool> = (0..col_count)
            .map(|i| section.columns.get(i).is_some_and(|c| c.bold))
            .collect();
        let pad_pt = section.cell_padding_mm.max(0.5) * MM_TO_PT;
        let head_fill = section.head_fill.or(Some([32, 48, 64]));
        let head_text = section.head_text_color.unwrap_or([255, 255, 255]);

        let header_row = if section.show_head && !section.head.is_empty() {
            Some(prepare_row(
                &section.head,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: head_fill,
                    text_color: head_text,
                    is_header: true,
                    is_footer: false,
                },
            ))
        } else {
            None
        };

        let heading_h = section
            .heading
            .as_ref()
            .filter(|h| !h.is_empty())
            .map_or(0.0, |_| section.heading_size * 1.45);
        let min_needed = heading_h + header_row.as_ref().map_or(0.0, |h| h.height_pt) + 22.0;
        if *cur_y + min_needed > bottom_limit && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            *cur_y = top_start;
        }
        if let Some(heading) = section.heading.as_ref().filter(|h| !h.is_empty()) {
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::StyledText {
                    text: heading.clone(),
                    x: margin_pt,
                    y: *cur_y,
                    width: content_w,
                    size: section.heading_size,
                    bold: true,
                    align: TextAlign::Left,
                    color: [25, 35, 45],
                });
            }
            *cur_y += section.heading_size * 1.35;
        }

        let push_row = |pages: &mut Vec<Vec<DrawCmd>>, cy: &mut f32, row: PreparedRow| {
            if let Some(last) = pages.last_mut() {
                last.push(DrawCmd::TableRow {
                    row: row.clone(),
                    y: *cy,
                    col_widths: col_widths.clone(),
                    col_aligns: col_aligns.clone(),
                    col_bold: col_bold.clone(),
                    font_size: section.font_size,
                    pad_pt,
                    grid_border: section.grid_border,
                });
            }
            *cy += row.height_pt;
        };

        if let Some(hdr) = &header_row {
            push_row(pages, cur_y, hdr.clone());
        }
        for raw_row in &section.body {
            let row = prepare_row(
                raw_row,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: None,
                    text_color: [25, 25, 25],
                    is_header: false,
                    is_footer: false,
                },
            );
            if *cur_y + row.height_pt > bottom_limit && pages.last().is_some_and(|p| !p.is_empty())
            {
                pages.push(Vec::new());
                *cur_y = top_start;
                if let Some(hdr) = &header_row {
                    push_row(pages, cur_y, hdr.clone());
                }
            }
            push_row(pages, cur_y, row);
        }
        if let Some(foot_cells) = &section.foot {
            let foot = prepare_row(
                foot_cells,
                &col_widths,
                &col_bold,
                regular,
                bold,
                RowStyle {
                    font_size: section.font_size,
                    pad_pt,
                    fill: section.foot_fill.or(Some([240, 244, 248])),
                    text_color: [15, 20, 25],
                    is_header: false,
                    is_footer: true,
                },
            );
            if *cur_y + foot.height_pt > bottom_limit && pages.last().is_some_and(|p| !p.is_empty())
            {
                pages.push(Vec::new());
                *cur_y = top_start;
                if let Some(hdr) = &header_row {
                    push_row(pages, cur_y, hdr.clone());
                }
            }
            push_row(pages, cur_y, foot);
        }
        *cur_y += 12.0;
    }
}

pub fn render_folio_pdf_with_fonts(
    spec_json: &str,
    regular: &CachedPdfFont,
    bold: &CachedPdfFont,
) -> Result<Vec<u8>, String> {
    let spec: FolioPdfSpec =
        serde_json::from_str(spec_json).map_err(|e| format!("invalid folio spec: {e}"))?;
    let (page_w, page_h) = match spec.orientation {
        Orientation::Portrait => (A4_SHORT_PT, A4_LONG_PT),
        Orientation::Landscape => (A4_LONG_PT, A4_SHORT_PT),
    };
    let margin_pt = spec.margin_mm.max(8.0) * MM_TO_PT;
    let content_w = (page_w - margin_pt * 2.0).max(120.0);
    let bottom_limit = page_h - FOOTER_RESERVE_MM * MM_TO_PT;
    let top_start = margin_pt + 14.0;
    let accent = spec.accent_color.unwrap_or([24, 92, 74]);

    let mut pages: Vec<Vec<DrawCmd>> = vec![Vec::new()];
    let mut cur_y = top_start;

    // Header band: hotel identity on left, document title/badge on right
    let mut header_cmds = Vec::new();
    let hotel_lines = wrap_text(bold, &spec.hotel_name, 16.0, content_w * 0.58);
    let mut hy = cur_y;
    for line in &hotel_lines {
        header_cmds.push(DrawCmd::StyledText {
            text: line.clone(),
            x: margin_pt,
            y: hy,
            width: content_w * 0.58,
            size: 16.0,
            bold: true,
            align: TextAlign::Left,
            color: accent,
        });
        hy += 19.0;
    }
    if let Some(sub) = spec.hotel_subtitle.as_deref().filter(|s| !s.is_empty()) {
        for line in wrap_text(regular, sub, 8.5, content_w * 0.58) {
            header_cmds.push(DrawCmd::StyledText {
                text: line,
                x: margin_pt,
                y: hy,
                width: content_w * 0.58,
                size: 8.5,
                bold: false,
                align: TextAlign::Left,
                color: [90, 95, 102],
            });
            hy += 11.5;
        }
    }

    let mut ry = cur_y;
    for line in wrap_text(bold, &spec.document_title, 15.0, content_w * 0.4) {
        header_cmds.push(DrawCmd::StyledText {
            text: line,
            x: margin_pt + content_w * 0.6,
            y: ry,
            width: content_w * 0.4,
            size: 15.0,
            bold: true,
            align: TextAlign::Right,
            color: [20, 25, 30],
        });
        ry += 18.0;
    }
    if let Some(badge) = spec.document_badge.as_deref().filter(|s| !s.is_empty()) {
        header_cmds.push(DrawCmd::StyledText {
            text: badge.to_string(),
            x: margin_pt + content_w * 0.6,
            y: ry,
            width: content_w * 0.4,
            size: 9.0,
            bold: true,
            align: TextAlign::Right,
            color: accent,
        });
        ry += 12.0;
    }

    let rule_y = hy.max(ry) + 4.0;
    header_cmds.push(DrawCmd::FilledRect {
        x: margin_pt,
        y: rule_y,
        w: content_w,
        h: 1.5,
        color: accent,
    });
    if let Some(first_page) = pages.last_mut() {
        first_page.extend(header_cmds);
    }
    cur_y = rule_y + 16.0;

    // Metadata columns grid
    if !spec.meta_columns.is_empty() {
        let cols = spec.meta_columns.len().min(3);
        let gap = 12.0f32;
        let col_w = (content_w - gap * (cols as f32 - 1.0)) / (cols as f32);
        let mut max_col_bottom = cur_y;
        for (c_idx, col) in spec.meta_columns.iter().take(3).enumerate() {
            let cx = margin_pt + (c_idx as f32) * (col_w + gap);
            let mut y_col = cur_y;
            if let Some(p) = pages.last_mut() {
                p.push(DrawCmd::StyledText {
                    text: col.heading.clone(),
                    x: cx,
                    y: y_col,
                    width: col_w,
                    size: 9.0,
                    bold: true,
                    align: TextAlign::Left,
                    color: accent,
                });
            }
            y_col += 13.0;
            for row in &col.rows {
                let text = if row.label.is_empty() {
                    row.value.clone()
                } else {
                    format!("{}: {}", row.label, row.value)
                };
                for line in wrap_text(regular, &text, 8.5, col_w) {
                    if let Some(p) = pages.last_mut() {
                        p.push(DrawCmd::StyledText {
                            text: line,
                            x: cx,
                            y: y_col,
                            width: col_w,
                            size: 8.5,
                            bold: false,
                            align: TextAlign::Left,
                            color: [40, 45, 52],
                        });
                    }
                    y_col += 11.5;
                }
            }
            max_col_bottom = max_col_bottom.max(y_col);
        }
        cur_y = max_col_bottom + 12.0;
    }

    push_folio_sections(
        &mut pages,
        &mut cur_y,
        &spec.sections,
        PageMetrics {
            margin_pt,
            top_start,
            content_w,
            bottom_limit,
        },
        regular,
        bold,
    );

    // Financial totals block (right-aligned card) + optional vector QR verification block (left-aligned)
    let qr_payload_opt = spec
        .qr_code
        .as_ref()
        .map(|q| (q, q.payload.trim()))
        .filter(|(_, p)| !p.is_empty());
    let has_totals = !spec.totals.is_empty();

    if has_totals || qr_payload_opt.is_some() {
        let box_w = (content_w * 0.48).max(200.0);
        let box_x = margin_pt + content_w - box_w;
        let row_h = 16.0f32;
        let totals_h = if has_totals {
            (spec.totals.len() as f32) * row_h + 12.0
        } else {
            0.0
        };

        let qr_encoded = if let Some((qr_spec, payload)) = qr_payload_opt {
            let qr = qrcodegen::QrCode::encode_text(payload, qrcodegen::QrCodeEcc::Medium)
                .map_err(|_| "QR payload exceeds maximum capacity".to_string())?;
            let max_qr_w = if has_totals {
                (box_x - margin_pt - 14.0).clamp(44.0, 96.0)
            } else {
                96.0
            };
            let qr_pt = (qr_spec.size_mm.clamp(16.0, 42.0) * MM_TO_PT).min(max_qr_w);
            let caption = qr_spec
                .caption
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty());
            let qr_total_h = qr_pt + if caption.is_some() { 14.0 } else { 4.0 };
            Some((qr, qr_pt, caption, qr_total_h))
        } else {
            None
        };

        let block_h = totals_h.max(qr_encoded.as_ref().map_or(0.0, |q| q.3));
        if cur_y + block_h > bottom_limit && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            cur_y = top_start;
        }

        if let Some(p) = pages.last_mut() {
            if let Some((qr, qr_pt, caption, _)) = qr_encoded {
                let origin_x = margin_pt;
                let origin_y = cur_y - 4.0;
                let quiet_modules = 2.0f32;
                let size = qr.size().max(1);
                let module_pt = qr_pt / (size as f32 + quiet_modules * 2.0);
                p.push(DrawCmd::FilledRect {
                    x: origin_x,
                    y: origin_y,
                    w: qr_pt,
                    h: qr_pt,
                    color: [255, 255, 255],
                });
                p.push(DrawCmd::BorderRect {
                    x: origin_x,
                    y: origin_y,
                    w: qr_pt,
                    h: qr_pt,
                    color: [215, 222, 228],
                    width_pt: 0.6,
                });
                let mod_origin_x = origin_x + quiet_modules * module_pt;
                let mod_origin_y = origin_y + quiet_modules * module_pt;
                for my in 0..size {
                    let mut mx = 0;
                    while mx < size {
                        if qr.get_module(mx, my) {
                            let start = mx;
                            while mx < size && qr.get_module(mx, my) {
                                mx += 1;
                            }
                            p.push(DrawCmd::FilledRect {
                                x: mod_origin_x + (start as f32) * module_pt,
                                y: mod_origin_y + (my as f32) * module_pt,
                                w: ((mx - start) as f32) * module_pt,
                                h: module_pt,
                                color: [17, 24, 39],
                            });
                        } else {
                            mx += 1;
                        }
                    }
                }
                if let Some(cap) = caption {
                    let cap_w = if has_totals {
                        (box_x - origin_x - 12.0).max(qr_pt)
                    } else {
                        qr_pt + 80.0
                    };
                    p.push(DrawCmd::StyledText {
                        text: cap.to_string(),
                        x: origin_x,
                        y: origin_y + qr_pt + 10.0,
                        width: cap_w,
                        size: 7.2,
                        bold: false,
                        align: TextAlign::Left,
                        color: [90, 96, 104],
                    });
                }
            }

            if has_totals {
                p.push(DrawCmd::FilledRect {
                    x: box_x,
                    y: cur_y - 4.0,
                    w: box_w,
                    h: totals_h,
                    color: [246, 248, 250],
                });
                p.push(DrawCmd::BorderRect {
                    x: box_x,
                    y: cur_y - 4.0,
                    w: box_w,
                    h: totals_h,
                    color: [215, 222, 228],
                    width_pt: 0.6,
                });
                let mut ty = cur_y + 10.0;
                for tot in &spec.totals {
                    let sz = if tot.bold { 10.0 } else { 8.8 };
                    let color =
                        tot.accent_color
                            .unwrap_or(if tot.bold { accent } else { [45, 52, 60] });
                    p.push(DrawCmd::StyledText {
                        text: tot.label.clone(),
                        x: box_x + 8.0,
                        y: ty,
                        width: box_w * 0.56,
                        size: sz,
                        bold: tot.bold,
                        align: TextAlign::Left,
                        color,
                    });
                    p.push(DrawCmd::StyledText {
                        text: tot.value.clone(),
                        x: box_x + box_w * 0.56,
                        y: ty,
                        width: box_w * 0.44 - 8.0,
                        size: sz,
                        bold: tot.bold,
                        align: TextAlign::Right,
                        color,
                    });
                    ty += row_h;
                }
            }
        }
        cur_y += block_h + 12.0;
    }

    if !spec.notes.is_empty() {
        for note in &spec.notes {
            for line in wrap_text(regular, note, 8.5, content_w) {
                if cur_y + 14.0 > bottom_limit && pages.last().is_some_and(|p| !p.is_empty()) {
                    pages.push(Vec::new());
                    cur_y = top_start;
                }
                if let Some(p) = pages.last_mut() {
                    p.push(DrawCmd::StyledText {
                        text: line,
                        x: margin_pt,
                        y: cur_y,
                        width: content_w,
                        size: 8.5,
                        bold: false,
                        align: TextAlign::Left,
                        color: [90, 96, 104],
                    });
                }
                cur_y += 12.0;
            }
        }
    }

    let total_pages = pages.len();
    let settings = PageSettings::from_wh(page_w, page_h)
        .ok_or_else(|| "invalid A4 folio page settings".to_string())?;
    let mut doc = Document::new();
    for (page_idx, cmds) in pages.into_iter().enumerate() {
        let mut page = doc.start_page_with(settings.clone());
        let mut surface = page.surface();
        for cmd in cmds {
            match cmd {
                DrawCmd::FilledRect { x, y, w, h, color } => {
                    draw_filled_rect(&mut surface, x, y, w, h, color);
                }
                DrawCmd::BorderRect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    width_pt,
                } => {
                    draw_rect_border(&mut surface, x, y, w, h, color, width_pt);
                }
                DrawCmd::StyledText {
                    text,
                    x,
                    y,
                    width,
                    size,
                    bold: is_bold,
                    align,
                    color,
                } => {
                    let f = if is_bold { bold } else { regular };
                    draw_aligned_text(
                        &mut surface,
                        f,
                        &text,
                        TextDrawStyle {
                            x,
                            y,
                            width,
                            font_size: size,
                            align,
                            color,
                        },
                    );
                }
                DrawCmd::TableRow {
                    row,
                    y,
                    col_widths,
                    col_aligns,
                    col_bold,
                    font_size,
                    pad_pt,
                    grid_border,
                } => {
                    let mut x = margin_pt;
                    let line_h = font_size * 1.28;
                    for (idx, &w) in col_widths.iter().enumerate() {
                        if let Some(bg) = row.fill {
                            draw_filled_rect(&mut surface, x, y, w, row.height_pt, bg);
                        }
                        if grid_border {
                            draw_rect_border(
                                &mut surface,
                                x,
                                y,
                                w,
                                row.height_pt,
                                [205, 212, 220],
                                0.4,
                            );
                        }
                        let cell_font = if row.is_header
                            || row.is_footer
                            || *col_bold.get(idx).unwrap_or(&false)
                        {
                            bold
                        } else {
                            regular
                        };
                        let align = if row.is_footer && idx > 0 {
                            col_aligns.get(idx).copied().unwrap_or(TextAlign::Right)
                        } else {
                            col_aligns.get(idx).copied().unwrap_or(TextAlign::Left)
                        };
                        if let Some(lines) = row.cells.get(idx) {
                            let mut text_y = y + pad_pt + font_size * 0.85;
                            for line in lines {
                                draw_aligned_text(
                                    &mut surface,
                                    cell_font,
                                    line,
                                    TextDrawStyle {
                                        x: x + pad_pt,
                                        y: text_y,
                                        width: (w - pad_pt * 2.0).max(4.0),
                                        font_size,
                                        align,
                                        color: row.text_color,
                                    },
                                );
                                text_y += line_h;
                            }
                        }
                        x += w;
                    }
                }
                DrawCmd::Heading { .. } => {}
            }
        }
        if let Some(tpl) = &spec.footer_template {
            let rendered = tpl
                .replace("{page}", &(page_idx + 1).to_string())
                .replace("{total}", &total_pages.to_string());
            draw_aligned_text(
                &mut surface,
                regular,
                &rendered,
                TextDrawStyle {
                    x: margin_pt,
                    y: page_h - 10.0 * MM_TO_PT,
                    width: content_w,
                    font_size: 8.0,
                    align: TextAlign::Left,
                    color: [130, 136, 142],
                },
            );
        }
        surface.finish();
        page.finish();
    }

    doc.finish()
        .map_err(|e| format!("failed to finalize folio PDF: {e:?}"))
}

pub fn render_folio_pdf_cached(
    spec_json: &str,
    regular_key: &str,
    bold_key: Option<&str>,
) -> Result<Vec<u8>, String> {
    let regular =
        get_cached_font(regular_key).ok_or_else(|| format!("font not cached: {regular_key}"))?;
    let bold = bold_key
        .and_then(get_cached_font)
        .unwrap_or_else(|| regular.clone());
    render_folio_pdf_with_fonts(spec_json, &regular, &bold)
}

pub fn render_folio_pdf(
    spec_json: &str,
    regular_font: &[u8],
    bold_font: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let regular = CachedPdfFont::from_bytes(regular_font.to_vec())?;
    let bold = match bold_font {
        Some(b) if !b.is_empty() => CachedPdfFont::from_bytes(b.to_vec())?,
        _ => regular.clone(),
    };
    render_folio_pdf_with_fonts(spec_json, &regular, &bold)
}

pub fn render_image_pdf(image_bytes: &[u8], mime_type: &str) -> Result<Vec<u8>, String> {
    let lower = mime_type.to_ascii_lowercase();
    let data: krilla::Data = Arc::new(image_bytes.to_vec()).into();

    let image = if lower.contains("png") || image_bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Image::from_png(data, true)
    } else if lower.contains("webp")
        || (image_bytes.len() >= 12
            && &image_bytes[0..4] == b"RIFF"
            && &image_bytes[8..12] == b"WEBP")
    {
        Image::from_webp(data, true)
    } else if lower.contains("gif") || image_bytes.starts_with(b"GIF8") {
        Image::from_gif(data, true)
    } else {
        Image::from_jpeg(data, true)
    }
    .map_err(|e| format!("invalid image payload: {e}"))?;

    let (nat_w, nat_h) = image.size();
    if nat_w == 0 || nat_h == 0 {
        return Err("image has zero dimensions".to_string());
    }

    let (page_w, page_h) = if nat_w > nat_h {
        (A4_LONG_PT, A4_SHORT_PT)
    } else {
        (A4_SHORT_PT, A4_LONG_PT)
    };
    let margin_pt = 12.0 * MM_TO_PT;
    let max_w = page_w - margin_pt * 2.0;
    let max_h = page_h - margin_pt * 2.0;
    let scale = (max_w / (nat_w as f32)).min(max_h / (nat_h as f32));
    let draw_w = (nat_w as f32) * scale;
    let draw_h = (nat_h as f32) * scale;
    let x = (page_w - draw_w) * 0.5;
    let y = (page_h - draw_h) * 0.5;

    let settings =
        PageSettings::from_wh(page_w, page_h).ok_or_else(|| "invalid A4 image page".to_string())?;
    let mut doc = Document::new();
    let mut page = doc.start_page_with(settings);
    let mut surface = page.surface();
    let size = Size::from_wh(draw_w, draw_h).ok_or_else(|| "invalid draw size".to_string())?;
    surface.push_transform(&Transform::from_translate(x, y));
    surface.draw_image(image, size);
    surface.pop();
    surface.finish();
    page.finish();

    doc.finish()
        .map_err(|e| format!("failed to build image PDF: {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn latin_font_bytes() -> Vec<u8> {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../hotel-web-fe/src/assets/fonts/Inter-Regular.ttf");
        std::fs::read(&p).expect("Inter-Regular.ttf present")
    }

    #[test]
    fn renders_multipage_audit_report() {
        let mut body = Vec::new();
        for i in 0..90 {
            body.push(vec![
                format!("2026-12-06 08:{:02}", i % 60),
                "admin.desk".to_string(),
                "CREATE_BOOKING".to_string(),
                "bookings".to_string(),
                format!("BK-{i:04}"),
            ]);
        }
        let spec = serde_json::json!({
            "orientation": "portrait",
            "margin_mm": 14,
            "title": "Audit Logs Report",
            "subtitle_lines": [
                { "text": "Generated at: 2026-12-06 10:00 +08", "size": 10 },
                { "text": "Exported by: admin", "size": 10 }
            ],
            "footer_template": "Page {page} / {total}",
            "sections": [{
                "show_head": true,
                "head": ["Timestamp", "User", "Action", "Category", "ID"],
                "head_fill": [16, 164, 124],
                "head_text_color": [255, 255, 255],
                "body": body,
                "columns": [
                    { "width_mm": 35 },
                    { "width_mm": 30 },
                    { "width_mm": 40 },
                    { "width_mm": 30 },
                    { "align": "right" }
                ]
            }]
        });
        let font = latin_font_bytes();
        let pdf = render_table_report_pdf(&spec.to_string(), &font, None).expect("valid PDF");
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            pdf.len() > 1000 && pdf.len() < 150_000,
            "unexpected size {}",
            pdf.len()
        );
    }

    #[test]
    fn renders_cjk_report_with_font_subsetting_under_200kb() {
        let cjk_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../hotel-web-fe/src/assets/fonts/NotoSansCJKsc-Regular.ttf");
        let font = std::fs::read(&cjk_path).expect("NotoSansCJKsc-Regular.ttf present");
        let spec = serde_json::json!({
            "orientation": "portrait",
            "title": "审计日志报告",
            "subtitle_lines": [{ "text": "生成时间：2026-12-06", "size": 10 }],
            "footer_template": "第 {page} 页 / 共 {total} 页",
            "sections": [{
                "show_head": true,
                "head": ["时间", "操作人", "动作"],
                "body": [["2026-12-06 10:00", "张三", "创建预订"]]
            }]
        });
        let pdf = render_table_report_pdf(&spec.to_string(), &font, None).expect("valid CJK PDF");
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            pdf.len() < 200 * 1024,
            "expected krilla to subset NotoSansCJKsc under 200 KiB, got {} bytes",
            pdf.len()
        );
    }

    #[test]
    fn renders_png_image_to_pdf() {
        // Minimal valid 1x1 RGBA PNG
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let pdf = render_image_pdf(png_bytes, "image/png").expect("valid PNG PDF");
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn renders_cjk_folio_pdf_subsetted_under_200kb() {
        let cjk_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../hotel-web-fe/src/assets/fonts/NotoSansCJKsc-Regular.ttf");
        let font = std::fs::read(&cjk_path).expect("NotoSansCJKsc-Regular.ttf present");
        let spec = serde_json::json!({
            "hotel_name": "Salim Inn Sibu",
            "hotel_subtitle": "Farley Commercial Centre, Sibu, Sarawak",
            "document_title": "结账账单",
            "document_badge": "INV-2026-0088",
            "meta_columns": [
                {
                    "heading": "宾客信息",
                    "rows": [
                        { "label": "姓名", "value": "陈大文" },
                        { "label": "房号", "value": "302 - 豪华双床房" }
                    ]
                },
                {
                    "heading": "住宿日期",
                    "rows": [
                        { "label": "入住", "value": "2026-12-06" },
                        { "label": "退房", "value": "2026-12-08" }
                    ]
                }
            ],
            "sections": [{
                "heading": "费用明细",
                "head": ["项目", "金额"],
                "columns": [{}, { "width_mm": 40, "align": "right" }],
                "body": [
                    ["房费 (2 晚)", "MYR 216.00"],
                    ["服务税 (8%)", "MYR 16.00"]
                ]
            }],
            "totals": [
                { "label": "总计", "value": "MYR 232.00", "bold": true }
            ],
            "footer_template": "第 {page} 页 / 共 {total} 页",
            "qr_code": {
                "payload": "https://hotel.example.test/portal/booking/INV-2026-0088",
                "caption": "扫码查看电子账单",
                "size_mm": 22
            }
        });
        let pdf =
            render_folio_pdf(&spec.to_string(), &font, None).expect("valid CJK folio PDF with QR");
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            pdf.len() < 200 * 1024,
            "expected krilla to subset folio CJK font + vector QR under 200 KiB, got {} bytes",
            pdf.len()
        );
    }

    #[test]
    fn wrap_text_handles_50kb_input_in_linear_time() {
        let cjk_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../hotel-web-fe/src/assets/fonts/NotoSansCJKsc-Regular.ttf");
        let font = CachedPdfFont::from_bytes(std::fs::read(&cjk_path).expect("font present"))
            .expect("valid font");
        let text = "Deluxe Room 302 Check-in Summary ".repeat(1600);
        let start = std::time::Instant::now();
        let wrapped = wrap_text(&font, &text, 9.0, 120.0);
        let elapsed = start.elapsed();
        assert!(wrapped.len() > 100);
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "expected O(L) wrap_text on ~52KB to finish quickly, took {elapsed:?}"
        );
    }

    #[test]
    fn prop_wrap_text_preserves_tokens() {
        let cjk_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../hotel-web-fe/src/assets/fonts/NotoSansCJKsc-Regular.ttf");
        let font = CachedPdfFont::from_bytes(std::fs::read(&cjk_path).expect("font present"))
            .expect("valid font");
        proptest::proptest!(|(words in proptest::collection::vec("[A-Za-z0-9]{1,12}", 1..40))| {
            let input = words.join(" ");
            let wrapped = wrap_text(&font, &input, 9.0, 140.0);
            proptest::prop_assert!(!wrapped.is_empty());
            let rejoined: String = wrapped
                .iter()
                .flat_map(|line| line.chars())
                .filter(|c| !c.is_whitespace())
                .collect();
            let orig_compact: String = input.chars().filter(|c| !c.is_whitespace()).collect();
            proptest::prop_assert_eq!(rejoined, orig_compact);
        });
    }
}
