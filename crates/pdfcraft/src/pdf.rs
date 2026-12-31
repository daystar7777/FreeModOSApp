//! Pure `no_std + alloc` zero-float PDF 1.4 writer, tolerant parser, and xref verifier.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::fmt::Write as _;

pub const MAX_PARSED_PAGES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSize {
    A4,
    Letter,
    Slide16x9,
    Legal,
    Square,
    Custom(u16, u16),
}

impl PageSize {
    /// Unrotated MediaBox `(width_pt, height_pt)` in PDF points (1/72 inch).
    pub const fn points(self) -> (u16, u16) {
        match self {
            Self::A4 => (595, 842),
            Self::Letter => (612, 792),
            Self::Slide16x9 => (960, 540),
            Self::Legal => (612, 1008),
            Self::Square => (600, 600),
            Self::Custom(w, h) => (w, h),
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::Letter => "LTR",
            Self::Slide16x9 => "16:9",
            Self::Legal => "LGL",
            Self::Square => "SQ",
            Self::Custom(_, _) => "CUST",
        }
    }

    pub fn from_points(w: u16, h: u16) -> Self {
        let near = |a: u16, b: u16| a.abs_diff(b) <= 6;
        if near(w, 595) && near(h, 842) {
            Self::A4
        } else if near(w, 612) && near(h, 792) {
            Self::Letter
        } else if near(w, 960) && near(h, 540) {
            Self::Slide16x9
        } else if near(w, 612) && near(h, 1008) {
            Self::Legal
        } else if near(w, 600) && near(h, 600) {
            Self::Square
        } else {
            Self::Custom(w.clamp(144, 2400), h.clamp(144, 2400))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub const fn degrees(self) -> u16 {
        match self {
            Self::Deg0 => 0,
            Self::Deg90 => 90,
            Self::Deg180 => 180,
            Self::Deg270 => 270,
        }
    }

    pub const fn cw(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg90,
            Self::Deg90 => Self::Deg180,
            Self::Deg180 => Self::Deg270,
            Self::Deg270 => Self::Deg0,
        }
    }

    pub const fn ccw(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg270,
            Self::Deg90 => Self::Deg0,
            Self::Deg180 => Self::Deg90,
            Self::Deg270 => Self::Deg180,
        }
    }

    pub const fn flip180(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg180,
            Self::Deg90 => Self::Deg270,
            Self::Deg180 => Self::Deg0,
            Self::Deg270 => Self::Deg90,
        }
    }

    pub const fn swaps_axes(self) -> bool {
        matches!(self, Self::Deg90 | Self::Deg270)
    }

    pub const fn from_degrees(deg: i32) -> Self {
        let norm = ((deg % 360) + 360) % 360;
        match norm {
            45..=134 => Self::Deg90,
            135..=224 => Self::Deg180,
            225..=314 => Self::Deg270,
            _ => Self::Deg0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Cover,
    Report,
    Chart,
    Table,
    Invoice,
    Notes,
    Blank,
    Imported,
}

impl PageKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cover => "Cover",
            Self::Report => "Report",
            Self::Chart => "Chart",
            Self::Table => "Table",
            Self::Invoice => "Invoice",
            Self::Notes => "Notes",
            Self::Blank => "Blank",
            Self::Imported => "Imported",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Report => "report",
            Self::Chart => "chart",
            Self::Table => "table",
            Self::Invoice => "invoice",
            Self::Notes => "notes",
            Self::Blank => "blank",
            Self::Imported => "imported",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "cover" => Self::Cover,
            "report" => Self::Report,
            "chart" => Self::Chart,
            "table" => Self::Table,
            "invoice" => Self::Invoice,
            "notes" => Self::Notes,
            "blank" => Self::Blank,
            _ => Self::Imported,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Cover => Self::Report,
            Self::Report => Self::Chart,
            Self::Chart => Self::Table,
            Self::Table => Self::Invoice,
            Self::Invoice => Self::Notes,
            Self::Notes => Self::Blank,
            Self::Blank => Self::Cover,
            Self::Imported => Self::Report,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPageSpec {
    pub title: String,
    pub subtitle: String,
    pub body_lines: Vec<String>,
    pub source_doc: String,
    pub source_page: u16,
    pub size: PageSize,
    pub rotation: Rotation,
    pub kind: PageKind,
    pub accent_idx: u8,
    pub crop_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDocumentMeta {
    pub title: String,
    pub author: String,
    pub watermark: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPdf {
    pub meta: PdfDocumentMeta,
    pub pages: Vec<PdfPageSpec>,
    pub version_minor: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfStats {
    pub byte_len: usize,
    pub object_count: usize,
    pub page_count: usize,
    pub xref_offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    NotPdf,
    EmptyDocument,
    InvalidXref,
    InvalidObjectOffset(usize),
    NoPages,
}

/// Accent RGB triplets formatted as fixed-point decimal strings (zero floats!).
fn accent_rgb_pdf(idx: u8) -> (&'static str, &'static str) {
    match idx % 5 {
        0 => ("0.73 0.11 0.11", "0.96 0.90 0.90"), // Crimson
        1 => ("0.09 0.44 0.72", "0.90 0.95 0.99"), // Sky
        2 => ("0.06 0.55 0.39", "0.90 0.97 0.94"), // Emerald
        3 => ("0.78 0.48 0.05", "0.99 0.95 0.88"), // Amber
        _ => ("0.45 0.25 0.75", "0.94 0.91 0.99"), // Violet
    }
}

fn escape_pdf_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        let b = if ch.is_ascii() { ch as u8 } else { b'?' };
        match b {
            b'\\' => out.push_str("\\\\"),
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            0x20..=0x7E => out.push(b as char),
            _ => out.push(' '),
        }
    }
    out
}

fn sanitize_meta_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars().take(48) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("doc.pdf");
    }
    out
}

fn build_page_content_stream(
    page: &PdfPageSpec,
    page_num: usize,
    total_pages: usize,
    watermark: &str,
) -> Vec<u8> {
    let (w, h) = page.size.points();
    let wi = w as i32;
    let hi = h as i32;
    let (primary_rgb, soft_rgb) = accent_rgb_pdf(page.accent_idx);
    let mut s = String::with_capacity(1024);

    // Structured PDF comment so PDFCraft round-trips every page's visual metadata losslessly.
    let _ = writeln!(
        s,
        "% PDFCRAFT-META kind={} accent={} crop={} src={} srcp={}",
        page.kind.code(),
        page.accent_idx % 5,
        page.crop_pct.min(25),
        sanitize_meta_token(&page.source_doc),
        page.source_page.max(1)
    );
    if !watermark.trim().is_empty() {
        let _ = writeln!(s, "% PDFCRAFT-WM {}", watermark.trim());
    }

    // Clean white page background.
    let _ = writeln!(s, "1 1 1 rg 0 0 {} {} re f", wi, hi);

    let margin = 44;
    let inner_w = (wi - margin * 2).max(100);

    match page.kind {
        PageKind::Blank => {
            // Subtle border frame only.
            let _ = writeln!(
                s,
                "0.86 0.89 0.93 RG 0.75 w {} {} {} {} re S",
                margin,
                margin,
                inner_w,
                (hi - margin * 2).max(100)
            );
            if !page.title.is_empty() {
                let _ = writeln!(
                    s,
                    "0.55 0.60 0.68 rg BT /F1 11 Tf {} {} Td ({}) Tj ET",
                    margin + 16,
                    hi - margin - 26,
                    escape_pdf_literal(&page.title)
                );
            }
        }
        PageKind::Cover => {
            let band_h = (hi / 4).clamp(110, 210);
            let _ = writeln!(
                s,
                "{} rg 0 {} {} {} re f",
                primary_rgb,
                hi - band_h,
                wi,
                band_h
            );
            let _ = writeln!(
                s,
                "{} rg {} {} {} 8 re f",
                soft_rgb,
                margin,
                hi - band_h - 24,
                inner_w
            );
            let _ = writeln!(
                s,
                "1 1 1 rg BT /F2 24 Tf {} {} Td ({}) Tj ET",
                margin,
                hi - band_h + 62,
                escape_pdf_literal(&page.title)
            );
            let _ = writeln!(
                s,
                "0.95 0.96 0.98 rg BT /F1 13 Tf {} {} Td ({}) Tj ET",
                margin,
                hi - band_h + 32,
                escape_pdf_literal(&page.subtitle)
            );
            let mut y = hi - band_h - 68;
            for line in &page.body_lines {
                if y < 72 {
                    break;
                }
                let _ = writeln!(
                    s,
                    "0.16 0.20 0.28 rg BT /F1 12 Tf {} {} Td ({}) Tj ET",
                    margin,
                    y,
                    escape_pdf_literal(line)
                );
                y -= 22;
            }
        }
        PageKind::Chart => {
            let _ = writeln!(s, "{} rg {} {} {} 52 re f", primary_rgb, margin, hi - 92, inner_w);
            let _ = writeln!(
                s,
                "1 1 1 rg BT /F2 17 Tf {} {} Td ({}) Tj ET",
                margin + 14,
                hi - 64,
                escape_pdf_literal(&page.title)
            );
            let _ = writeln!(
                s,
                "0.92 0.94 0.98 rg BT /F1 10 Tf {} {} Td ({}) Tj ET",
                margin + 14,
                hi - 82,
                escape_pdf_literal(&page.subtitle)
            );
            // Vector bar chart box.
            let chart_y = hi - 310;
            let chart_h = 180;
            let _ = writeln!(
                s,
                "{} rg {} {} {} {} re f",
                soft_rgb, margin, chart_y, inner_w, chart_h
            );
            let _ = writeln!(
                s,
                "0.75 0.80 0.88 RG 1 w {} {} {} {} re S",
                margin, chart_y, inner_w, chart_h
            );
            let heights = [64, 112, 92, 142, 124, 156];
            let bar_w = ((inner_w - 48) / 6).max(16);
            for (idx, &bh) in heights.iter().enumerate() {
                let bx = margin + 20 + (idx as i32) * bar_w;
                let bw = (bar_w - 14).max(8);
                let _ = writeln!(
                    s,
                    "{} rg {} {} {} {} re f",
                    primary_rgb,
                    bx,
                    chart_y + 14,
                    bw,
                    bh.min(chart_h - 24)
                );
            }
            let mut y = chart_y - 34;
            for line in &page.body_lines {
                if y < 68 {
                    break;
                }
                let _ = writeln!(
                    s,
                    "0.16 0.20 0.28 rg BT /F1 11 Tf {} {} Td ({}) Tj ET",
                    margin,
                    y,
                    escape_pdf_literal(line)
                );
                y -= 19;
            }
        }
        PageKind::Table | PageKind::Invoice => {
            let _ = writeln!(s, "{} rg {} {} {} 48 re f", primary_rgb, margin, hi - 88, inner_w);
            let _ = writeln!(
                s,
                "1 1 1 rg BT /F2 17 Tf {} {} Td ({}) Tj ET",
                margin + 14,
                hi - 62,
                escape_pdf_literal(&page.title)
            );
            let _ = writeln!(
                s,
                "0.93 0.95 0.98 rg BT /F1 10 Tf {} {} Td ({}) Tj ET",
                margin + 14,
                hi - 79,
                escape_pdf_literal(&page.subtitle)
            );
            // Striped table rows.
            let mut y = hi - 122;
            for (idx, line) in page.body_lines.iter().enumerate() {
                if y < 84 {
                    break;
                }
                if idx % 2 == 0 {
                    let _ = writeln!(s, "{} rg {} {} {} 22 re f", soft_rgb, margin, y - 6, inner_w);
                }
                let _ = writeln!(
                    s,
                    "0.80 0.84 0.90 RG 0.5 w {} {} m {} {} l S",
                    margin,
                    y - 6,
                    margin + inner_w,
                    y - 6
                );
                let _ = writeln!(
                    s,
                    "0.14 0.18 0.25 rg BT /F3 10 Tf {} {} Td ({}) Tj ET",
                    margin + 10,
                    y + 2,
                    escape_pdf_literal(line)
                );
                y -= 24;
            }
        }
        PageKind::Report | PageKind::Notes | PageKind::Imported => {
            let _ = writeln!(s, "{} rg {} {} {} 6 re f", primary_rgb, margin, hi - 52, inner_w);
            let _ = writeln!(
                s,
                "0.10 0.14 0.22 rg BT /F2 19 Tf {} {} Td ({}) Tj ET",
                margin,
                hi - 82,
                escape_pdf_literal(&page.title)
            );
            let _ = writeln!(
                s,
                "0.38 0.45 0.56 rg BT /F1 11 Tf {} {} Td ({}) Tj ET",
                margin,
                hi - 102,
                escape_pdf_literal(&page.subtitle)
            );
            let _ = writeln!(
                s,
                "0.84 0.88 0.93 RG 0.75 w {} {} m {} {} l S",
                margin,
                hi - 114,
                margin + inner_w,
                hi - 114
            );
            let mut y = hi - 142;
            for line in &page.body_lines {
                if y < 70 {
                    break;
                }
                if page.kind == PageKind::Notes {
                    let _ = writeln!(
                        s,
                        "0.90 0.92 0.96 RG 0.5 w {} {} m {} {} l S",
                        margin,
                        y - 5,
                        margin + inner_w,
                        y - 5
                    );
                }
                let _ = writeln!(
                    s,
                    "0.16 0.20 0.28 rg BT /F1 11 Tf {} {} Td ({}) Tj ET",
                    margin,
                    y,
                    escape_pdf_literal(line)
                );
                y -= 21;
            }
        }
    }

    // Standard footer line on non-blank pages.
    if page.kind != PageKind::Blank {
        let _ = writeln!(
            s,
            "0.82 0.86 0.91 RG 0.5 w {} 46 m {} 46 l S",
            margin,
            margin + inner_w
        );
        let footer = format!(
            "PDFCraft | Page {} of {} | Source: {} (p.{})",
            page_num, total_pages, page.source_doc, page.source_page
        );
        let _ = writeln!(
            s,
            "0.46 0.52 0.62 rg BT /F1 9 Tf {} 32 Td ({}) Tj ET",
            margin,
            escape_pdf_literal(&footer)
        );
    }

    // Optional centered watermark stamp rendered in light slate so text remains crisp.
    let wm = watermark.trim();
    if !wm.is_empty() {
        let wm_label = format!("WM: {}", wm);
        let wm_x = (wi / 4).max(margin);
        let wm_y = (hi / 2).max(96);
        let _ = writeln!(
            s,
            "0.84 0.87 0.92 rg BT /F2 22 Tf {} {} Td ({}) Tj ET",
            wm_x,
            wm_y,
            escape_pdf_literal(&wm_label)
        );
    }

    s.into_bytes()
}

/// Write a standards-compliant PDF 1.4 binary with exact byte-offset xref table.
pub fn write_pdf(meta: &PdfDocumentMeta, pages: &[PdfPageSpec]) -> Result<(Vec<u8>, PdfStats), PdfError> {
    if pages.is_empty() {
        return Err(PdfError::EmptyDocument);
    }

    let page_count = pages.len();
    let info_obj = 6 + page_count * 2;
    let total_objects = info_obj; // IDs 1..=info_obj

    let mut out = Vec::with_capacity(1024 + page_count * 1024);
    out.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");

    let mut offsets: Vec<usize> = vec![0; total_objects + 1];

    // 1 0 obj: Catalog
    offsets[1] = out.len();
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2 0 obj: Pages tree
    offsets[2] = out.len();
    let mut kids = String::new();
    for i in 0..page_count {
        let obj_id = 6 + i * 2;
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{} 0 R", obj_id);
    }
    let pages_dict = format!(
        "2 0 obj\n<< /Type /Pages /Kids [ {} ] /Count {} >>\nendobj\n",
        kids, page_count
    );
    out.extend_from_slice(pages_dict.as_bytes());

    // 3..=5: Standard Type1 Fonts
    offsets[3] = out.len();
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );
    offsets[4] = out.len();
    out.extend_from_slice(
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>\nendobj\n",
    );
    offsets[5] = out.len();
    out.extend_from_slice(
        b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>\nendobj\n",
    );

    // Per-page dict + content stream objects
    for (idx, page) in pages.iter().enumerate() {
        let page_obj = 6 + idx * 2;
        let stream_obj = page_obj + 1;
        let (w, h) = page.size.points();
        let crop_clause = if page.crop_pct > 0 {
            let pct = page.crop_pct.min(25) as u32;
            let dx = ((w as u32) * pct / 100) as u16;
            let dy = ((h as u32) * pct / 100) as u16;
            let x1 = w.saturating_sub(dx).max(dx + 36);
            let y1 = h.saturating_sub(dy).max(dy + 36);
            format!(" /CropBox [ {} {} {} {} ]", dx, dy, x1, y1)
        } else {
            String::new()
        };

        offsets[page_obj] = out.len();
        let page_str = format!(
            "{} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [ 0 0 {} {} ]{} /Rotate {} /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>\nendobj\n",
            page_obj,
            w,
            h,
            crop_clause,
            page.rotation.degrees(),
            stream_obj
        );
        out.extend_from_slice(page_str.as_bytes());

        let stream = build_page_content_stream(page, idx + 1, page_count, &meta.watermark);
        offsets[stream_obj] = out.len();
        let head = format!("{} 0 obj\n<< /Length {} >>\nstream\n", stream_obj, stream.len());
        out.extend_from_slice(head.as_bytes());
        out.extend_from_slice(&stream);
        out.extend_from_slice(b"endstream\nendobj\n");
    }

    // Info dictionary
    offsets[info_obj] = out.len();
    let wm_clause = if meta.watermark.trim().is_empty() {
        String::new()
    } else {
        format!(
            " /Keywords (Watermark: {})",
            escape_pdf_literal(meta.watermark.trim())
        )
    };
    let info_str = format!(
        "{} 0 obj\n<< /Title ({}) /Author ({}){} /Creator (PDFCraft 0.2.0 for FreeModOS) /Producer (PDFCraft Native PDF 1.4 Engine) >>\nendobj\n",
        info_obj,
        escape_pdf_literal(&meta.title),
        escape_pdf_literal(&meta.author),
        wm_clause,
    );
    out.extend_from_slice(info_str.as_bytes());

    // Cross-reference table (exact 20-byte entries per ISO 32000-1 / PDF 1.4)
    let xref_offset = out.len();
    let xref_head = format!("xref\n0 {}\n0000000000 65535 f \n", total_objects + 1);
    out.extend_from_slice(xref_head.as_bytes());
    for &off in offsets.iter().skip(1) {
        let entry = format!("{:010} 00000 n \n", off);
        out.extend_from_slice(entry.as_bytes());
    }

    let trailer = format!(
        "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{}\n%%EOF\n",
        total_objects + 1,
        info_obj,
        xref_offset
    );
    out.extend_from_slice(trailer.as_bytes());

    let stats = PdfStats {
        byte_len: out.len(),
        object_count: total_objects,
        page_count,
        xref_offset,
    };
    Ok((out, stats))
}

/// Fast, allocation-free estimate of exported PDF object count and approximate bytes.
pub fn estimate_pdf_stats(pages: &[PdfPageSpec]) -> (usize, usize) {
    let n = pages.len();
    if n == 0 {
        return (0, 0);
    }
    let objs = 6 + n * 2;
    let mut bytes = 620 + objs * 20;
    for p in pages {
        bytes += 460 + p.title.len() + p.subtitle.len();
        for line in &p.body_lines {
            bytes += 54 + line.len();
        }
    }
    (objs, bytes)
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|pos| from + pos)
}

fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00)
}

fn is_pdf_delim(b: u8) -> bool {
    is_pdf_ws(b) || matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

fn skip_ws(data: &[u8], mut i: usize) -> usize {
    while i < data.len() && is_pdf_ws(data[i]) {
        i += 1;
    }
    i
}

fn parse_i32_at(data: &[u8], start: usize) -> Option<(i32, usize)> {
    let mut i = skip_ws(data, start);
    if i >= data.len() {
        return None;
    }
    let neg = if data[i] == b'-' {
        i += 1;
        true
    } else if data[i] == b'+' {
        i += 1;
        false
    } else {
        false
    };
    let mut val: i64 = 0;
    let mut digits = 0usize;
    while i < data.len() && data[i].is_ascii_digit() {
        val = val.saturating_mul(10).saturating_add((data[i] - b'0') as i64);
        digits += 1;
        i += 1;
    }
    // Tolerate fractional decimals like 595.28 by skipping the decimal tail.
    if i < data.len() && data[i] == b'.' {
        i += 1;
        while i < data.len() && data[i].is_ascii_digit() {
            i += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let signed = if neg { -val } else { val };
    Some((signed.clamp(i32::MIN as i64, i32::MAX as i64) as i32, i))
}

fn parse_pdf_literal_at(data: &[u8], open_paren: usize) -> Option<(String, usize)> {
    if open_paren >= data.len() || data[open_paren] != b'(' {
        return None;
    }
    let mut i = open_paren + 1;
    let mut depth = 1i32;
    let mut out = String::new();
    while i < data.len() && depth > 0 {
        let b = data[i];
        i += 1;
        if b == b'\\' && i < data.len() {
            let esc = data[i];
            i += 1;
            match esc {
                b'n' => out.push(' '),
                b'r' => {}
                b't' => out.push(' '),
                b'(' | b')' | b'\\' => out.push(esc as char),
                _ if esc.is_ascii_graphic() => out.push(esc as char),
                _ => {}
            }
        } else if b == b'(' {
            depth += 1;
            out.push('(');
        } else if b == b')' {
            depth -= 1;
            if depth > 0 {
                out.push(')');
            }
        } else if (0x20..=0x7E).contains(&b) {
            out.push(b as char);
        }
    }
    Some((out, i))
}

fn parse_rect_after_key(dict: &[u8], key: &[u8]) -> Option<[i32; 4]> {
    let pos = find_bytes(dict, key, 0)?;
    let bracket = find_bytes(dict, b"[", pos + key.len())?;
    if bracket - (pos + key.len()) > 12 {
        return None;
    }
    let (x0, p1) = parse_i32_at(dict, bracket + 1)?;
    let (y0, p2) = parse_i32_at(dict, p1)?;
    let (x1, p3) = parse_i32_at(dict, p2)?;
    let (y1, _) = parse_i32_at(dict, p3)?;
    Some([x0, y0, x1, y1])
}

fn parse_int_after_key(dict: &[u8], key: &[u8]) -> Option<i32> {
    let pos = find_bytes(dict, key, 0)?;
    let after = pos + key.len();
    if after < dict.len() && !is_pdf_delim(dict[after]) {
        return None;
    }
    parse_i32_at(dict, after).map(|(v, _)| v)
}

fn parse_literal_after_key(dict: &[u8], key: &[u8]) -> Option<String> {
    let pos = find_bytes(dict, key, 0)?;
    let i = skip_ws(dict, pos + key.len());
    parse_pdf_literal_at(dict, i).map(|(s, _)| s)
}

fn parse_ref_after_key(dict: &[u8], key: &[u8]) -> Option<u32> {
    let pos = find_bytes(dict, key, 0)?;
    let (obj_num, p1) = parse_i32_at(dict, pos + key.len())?;
    let (gen_num, p2) = parse_i32_at(dict, p1)?;
    let p3 = skip_ws(dict, p2);
    if obj_num > 0 && gen_num >= 0 && p3 < dict.len() && dict[p3] == b'R' {
        Some(obj_num as u32)
    } else {
        None
    }
}

fn parse_kids_refs(dict: &[u8]) -> Vec<u32> {
    let mut kids = Vec::new();
    let Some(pos) = find_bytes(dict, b"/Kids", 0) else {
        return kids;
    };
    let Some(open) = find_bytes(dict, b"[", pos + 5) else {
        return kids;
    };
    let Some(close) = find_bytes(dict, b"]", open + 1) else {
        return kids;
    };
    let mut i = open + 1;
    while i < close && kids.len() < MAX_PARSED_PAGES {
        let Some((obj, p1)) = parse_i32_at(dict, i) else {
            break;
        };
        let Some((_gen, p2)) = parse_i32_at(dict, p1) else {
            break;
        };
        let p3 = skip_ws(dict, p2);
        if p3 < close && dict[p3] == b'R' && obj > 0 {
            kids.push(obj as u32);
            i = p3 + 1;
        } else {
            i = p2.max(i + 1);
        }
    }
    kids
}

fn has_exact_type(dict: &[u8], expected: &[u8]) -> bool {
    let mut search = 0;
    while let Some(pos) = find_bytes(dict, b"/Type", search) {
        let after_key = pos + 5;
        if after_key < dict.len() && is_pdf_delim(dict[after_key]) {
            let i = skip_ws(dict, after_key);
            if dict.len() >= i + expected.len() && &dict[i..i + expected.len()] == expected {
                let end = i + expected.len();
                if end >= dict.len() || is_pdf_delim(dict[end]) {
                    return true;
                }
            }
        }
        search = after_key;
    }
    false
}

struct RawObject<'a> {
    id: u32,
    body: &'a [u8],
}

fn scan_objects(data: &[u8]) -> Vec<RawObject<'_>> {
    let mut objects = Vec::new();
    let mut i = 0usize;
    while i < data.len() && objects.len() < 1024 {
        let Some(obj_kw) = find_bytes(data, b" obj", i) else {
            break;
        };
        // Walk back to start of line to parse `<id> <gen>`.
        let line_start = data[..obj_kw]
            .iter()
            .rposition(|&b| b == b'\n' || b == b'\r')
            .map(|p| p + 1)
            .unwrap_or(0);
        let parsed_header = parse_i32_at(data, line_start).and_then(|(id, p1)| {
            let (gen, p2) = parse_i32_at(data, p1)?;
            if id > 0 && gen >= 0 && skip_ws(data, p2) == skip_ws(data, obj_kw) {
                Some(id as u32)
            } else {
                None
            }
        });
        let body_start = obj_kw + 4;
        if let (Some(id), Some(end_kw)) = (parsed_header, find_bytes(data, b"endobj", body_start)) {
            objects.push(RawObject {
                id,
                body: &data[body_start..end_kw],
            });
            i = end_kw + 6;
        } else {
            i = body_start;
        }
    }
    objects
}

fn extract_stream_bytes(body: &[u8]) -> Option<&[u8]> {
    let s_pos = find_bytes(body, b"stream", 0)?;
    let mut start = s_pos + 6;
    if start < body.len() && body[start] == b'\r' {
        start += 1;
    }
    if start < body.len() && body[start] == b'\n' {
        start += 1;
    }
    let end = find_bytes(body, b"endstream", start)?;
    Some(&body[start..end])
}

fn extract_stream_text_lines(stream: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut i = 0usize;
    while i < stream.len() && lines.len() < 24 {
        if stream[i] == b'(' {
            if let Some((text, next)) = parse_pdf_literal_at(stream, i) {
                let after = skip_ws(stream, next);
                // Accept text followed by Tj or inside a TJ array.
                let is_text_op = (after + 1 < stream.len() && &stream[after..after + 2] == b"Tj")
                    || stream[after..stream.len().min(after + 48)]
                        .windows(2)
                        .any(|w| w == b"TJ");
                let trimmed = text.trim();
                if is_text_op
                    && !trimmed.is_empty()
                    && !trimmed.starts_with("PDFCraft | Page ")
                    && !trimmed.starts_with("WM: ")
                {
                    lines.push(trimmed.to_string());
                }
                i = next;
                continue;
            }
        }
        i += 1;
    }
    lines
}

fn parse_pdfcraft_meta(stream: &[u8]) -> Option<(PageKind, u8, u8, String, u16)> {
    let pos = find_bytes(stream, b"% PDFCRAFT-META ", 0)?;
    let line_end = stream[pos..]
        .iter()
        .position(|&b| b == b'\n' || b == b'\r')
        .map(|off| pos + off)
        .unwrap_or(stream.len());
    let line = core::str::from_utf8(&stream[pos + 16..line_end]).ok()?;
    let mut kind = PageKind::Imported;
    let mut accent = 0u8;
    let mut crop = 0u8;
    let mut src = String::new();
    let mut srcp = 1u16;
    for tok in line.split_ascii_whitespace() {
        if let Some(v) = tok.strip_prefix("kind=") {
            kind = PageKind::from_code(v);
        } else if let Some(v) = tok.strip_prefix("accent=") {
            accent = v.parse::<u8>().unwrap_or(0) % 5;
        } else if let Some(v) = tok.strip_prefix("crop=") {
            crop = v.parse::<u8>().unwrap_or(0).min(25);
        } else if let Some(v) = tok.strip_prefix("src=") {
            src = v.to_string();
        } else if let Some(v) = tok.strip_prefix("srcp=") {
            srcp = v.parse::<u16>().unwrap_or(1).max(1);
        }
    }
    Some((kind, accent, crop, src, srcp))
}

/// Tolerantly parse a PDF 1.x byte slice into pages and document metadata.
pub fn parse_pdf(data: &[u8], fallback_name: &str) -> Result<ParsedPdf, PdfError> {
    let header_window = &data[..data.len().min(1024)];
    let hdr_pos = find_bytes(header_window, b"%PDF-1.", 0).ok_or(PdfError::NotPdf)?;
    let version_minor = header_window
        .get(hdr_pos + 7)
        .and_then(|&b| b.checked_sub(b'0'))
        .unwrap_or(4);

    let objects = scan_objects(data);
    let mut doc_title = fallback_name.to_string();
    let mut doc_author = String::from("PDF Import");
    let mut doc_watermark = String::new();
    let mut inherited_media = [0, 0, 595, 842];
    let mut kids_order: Vec<u32> = Vec::new();

    for obj in &objects {
        if has_exact_type(obj.body, b"/Pages") {
            if let Some(mb) = parse_rect_after_key(obj.body, b"/MediaBox") {
                inherited_media = mb;
            }
            if kids_order.is_empty() {
                kids_order = parse_kids_refs(obj.body);
            }
        }
        if let Some(t) = parse_literal_after_key(obj.body, b"/Title") {
            if !t.is_empty() {
                doc_title = t;
            }
        }
        if let Some(a) = parse_literal_after_key(obj.body, b"/Author") {
            if !a.is_empty() {
                doc_author = a;
            }
        }
        if let Some(kw) = parse_literal_after_key(obj.body, b"/Keywords") {
            if let Some(wm) = kw.strip_prefix("Watermark:") {
                let w = wm.trim();
                if !w.is_empty() {
                    doc_watermark = w.to_string();
                }
            }
        }
    }

    let mut page_objs: Vec<&RawObject<'_>> = objects
        .iter()
        .filter(|o| has_exact_type(o.body, b"/Page"))
        .collect();

    if page_objs.is_empty() {
        return Err(PdfError::NoPages);
    }

    // Order pages according to `/Pages /Kids` when available.
    if !kids_order.is_empty() {
        let mut ordered = Vec::with_capacity(page_objs.len());
        for kid_id in &kids_order {
            if let Some(found) = page_objs.iter().find(|o| o.id == *kid_id) {
                ordered.push(*found);
            }
        }
        for o in &page_objs {
            if !ordered.iter().any(|x| x.id == o.id) {
                ordered.push(*o);
            }
        }
        page_objs = ordered;
    }

    let mut pages = Vec::new();
    for (idx, pobj) in page_objs.into_iter().take(MAX_PARSED_PAGES).enumerate() {
        let mb = parse_rect_after_key(pobj.body, b"/MediaBox").unwrap_or(inherited_media);
        let w = (mb[2] - mb[0]).unsigned_abs().clamp(144, 2400) as u16;
        let h = (mb[3] - mb[1]).unsigned_abs().clamp(144, 2400) as u16;
        let size = PageSize::from_points(w, h);
        let rotation = parse_int_after_key(pobj.body, b"/Rotate")
            .map(Rotation::from_degrees)
            .unwrap_or(Rotation::Deg0);

        let mut crop_pct = 0u8;
        if let Some(cb) = parse_rect_after_key(pobj.body, b"/CropBox") {
            let inset_x = (cb[0] - mb[0]).max(0) as u32;
            if w > 0 && inset_x > 0 {
                crop_pct = ((inset_x * 100 + (w as u32 / 2)) / (w as u32)).min(25) as u8;
            }
        }

        let mut kind = PageKind::Imported;
        let mut accent_idx = 1u8;
        let mut source_doc = fallback_name.to_string();
        let mut source_page = (idx + 1) as u16;
        let mut extracted_lines = Vec::new();

        if let Some(cid) = parse_ref_after_key(pobj.body, b"/Contents") {
            if let Some(cobj) = objects.iter().find(|o| o.id == cid) {
                let is_compressed = find_bytes(cobj.body, b"/FlateDecode", 0).is_some();
                if !is_compressed {
                    if let Some(stream) = extract_stream_bytes(cobj.body) {
                        if let Some((k, a, c, sdoc, sp)) = parse_pdfcraft_meta(stream) {
                            kind = k;
                            accent_idx = a;
                            if crop_pct == 0 {
                                crop_pct = c;
                            }
                            if !sdoc.is_empty() {
                                source_doc = sdoc;
                            }
                            source_page = sp;
                        }
                        extracted_lines = extract_stream_text_lines(stream);
                    }
                }
            }
        }

        let (title, subtitle, body_lines) = if extracted_lines.is_empty() {
            (
                format!("Page {}", idx + 1),
                format!("Imported from {}", fallback_name),
                vec![format!(
                    "MediaBox {}x{} pt | Rotate {} deg",
                    w,
                    h,
                    rotation.degrees()
                )],
            )
        } else {
            let t = extracted_lines.remove(0);
            let sub = if !extracted_lines.is_empty() && kind != PageKind::Blank {
                extracted_lines.remove(0)
            } else {
                format!("Source: {}", source_doc)
            };
            (t, sub, extracted_lines)
        };

        pages.push(PdfPageSpec {
            title,
            subtitle,
            body_lines,
            source_doc,
            source_page,
            size,
            rotation,
            kind,
            accent_idx,
            crop_pct,
        });
    }

    Ok(ParsedPdf {
        meta: PdfDocumentMeta {
            title: doc_title,
            author: doc_author,
            watermark: doc_watermark,
        },
        pages,
        version_minor,
    })
}

/// Strictly verify PDF 1.4 header, startxref pointer, xref table entries, object offsets, and %%EOF.
pub fn verify_pdf_structure(data: &[u8]) -> Result<PdfStats, PdfError> {
    if !data.starts_with(b"%PDF-1.") {
        return Err(PdfError::NotPdf);
    }
    let sxref_pos = find_bytes(data, b"startxref", data.len().saturating_sub(128))
        .ok_or(PdfError::InvalidXref)?;
    let (xref_off_i32, after_off) =
        parse_i32_at(data, sxref_pos + 9).ok_or(PdfError::InvalidXref)?;
    if xref_off_i32 <= 0 {
        return Err(PdfError::InvalidXref);
    }
    let xref_offset = xref_off_i32 as usize;
    if find_bytes(data, b"%%EOF", after_off).is_none() {
        return Err(PdfError::InvalidXref);
    }
    if xref_offset + 4 > data.len() || &data[xref_offset..xref_offset + 4] != b"xref" {
        return Err(PdfError::InvalidXref);
    }

    // Parse subsection `0 <count>`
    let (_first, p1) = parse_i32_at(data, xref_offset + 4).ok_or(PdfError::InvalidXref)?;
    let (count, mut cursor) = parse_i32_at(data, p1).ok_or(PdfError::InvalidXref)?;
    if count < 2 {
        return Err(PdfError::InvalidXref);
    }
    let mut page_count = 0usize;
    let mut live_objs = 0usize;

    for obj_id in 0..(count as usize) {
        cursor = skip_ws(data, cursor);
        if cursor + 18 > data.len() {
            return Err(PdfError::InvalidXref);
        }
        let line = &data[cursor..cursor + 18];
        let off_str = core::str::from_utf8(&line[0..10]).map_err(|_| PdfError::InvalidXref)?;
        let off = off_str.parse::<usize>().map_err(|_| PdfError::InvalidXref)?;
        let flag = line[17];
        cursor += 18;
        while cursor < data.len() && matches!(data[cursor], b' ' | b'\r' | b'\n') {
            cursor += 1;
        }
        if obj_id == 0 {
            if flag != b'f' {
                return Err(PdfError::InvalidXref);
            }
            continue;
        }
        if flag == b'n' {
            live_objs += 1;
            let expected = format!("{} 0 obj", obj_id);
            if off + expected.len() > data.len()
                || &data[off..off + expected.len()] != expected.as_bytes()
            {
                return Err(PdfError::InvalidObjectOffset(obj_id));
            }
            let obj_end = find_bytes(data, b"endobj", off)
                .unwrap_or_else(|| (off + 256).min(data.len()));
            if has_exact_type(&data[off..obj_end], b"/Page") {
                page_count += 1;
            }
        }
    }

    if page_count == 0 {
        return Err(PdfError::NoPages);
    }

    Ok(PdfStats {
        byte_len: data.len(),
        object_count: live_objs,
        page_count,
        xref_offset,
    })
}
