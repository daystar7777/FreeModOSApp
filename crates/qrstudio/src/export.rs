//! Industry-standard exports for QRStudio (`no_std + alloc`, pure integer):
//! - Crisp Vector SVG (`/home/qrcode.svg`)
//! - High-Res PNG (`/home/qrcode.png`) via `studio_io::encode_png`
//! - Printable A4 2x4 Label Sheet PDF 1.4 (`/home/qr_labels.pdf`) via `studio_io::PdfDoc`
//! - `.qr.json` project save/load round-trip.

use alloc::{format, string::String, vec::Vec};
use gui_core::{Font8x16, FONT_H, FONT_W};
use studio_io::{encode_png, escape_xml, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage};

use crate::barcode::{LinearBarcode, LinearKind};
use crate::engine::RenderedCode;
use crate::model::{
    contrast_badge_text, hex_color_str, CodeMode, ColorTheme, ModuleStyle, PayloadTemplate,
    ProjectSnapshot, WifiSecurity,
};
use crate::qr::{QrEcc, QrMatrix};

#[inline]
fn rgb_to_rgba(rgb: u32) -> u32 {
    RgbaImage::pack(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        255,
    )
}

fn fill_img_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, rgba: u32) {
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = (x + w).max(0).min(img.width as i32) as u32;
    let y1 = (y + h).max(0).min(img.height as i32) as u32;
    for py in y0..y1 {
        let row = (py * img.width) as usize;
        for px in x0..x1 {
            img.pixels[row + px as usize] = rgba;
        }
    }
}

fn fill_img_rounded_cell(img: &mut RgbaImage, x: i32, y: i32, size: i32, rgba: u32) {
    let inset = (size / 6).max(1);
    if size <= 4 {
        fill_img_rect(img, x, y, size, size, rgba);
        return;
    }
    // Cross-clipped rounded square (pure integer, zero float)
    fill_img_rect(img, x + inset, y, size - inset * 2, size, rgba);
    fill_img_rect(img, x, y + inset, size, size - inset * 2, rgba);
    if inset >= 2 {
        fill_img_rect(img, x + 1, y + 1, size - 2, size - 2, rgba);
    }
}

fn draw_ascii_centered(img: &mut RgbaImage, text: &str, y: i32, fg: u32) {
    if text.is_empty() {
        return;
    }
    let font = Font8x16::embedded();
    let max_chars = ((img.width as i32 - 16).max(8) / FONT_W) as usize;
    let chars: Vec<u8> = text
        .bytes()
        .map(|b| if (0x20..=0x7E).contains(&b) { b } else { b'?' })
        .take(max_chars)
        .collect();
    let total_w = (chars.len() as i32) * FONT_W;
    let start_x = ((img.width as i32) - total_w) / 2;

    for (ci, &ch) in chars.iter().enumerate() {
        let glyph = font.glyph(ch);
        let gx = start_x + (ci as i32) * FONT_W;
        for row in 0..FONT_H {
            let py = y + row;
            if py < 0 || py >= img.height as i32 {
                continue;
            }
            let bits = glyph[row as usize];
            for col in 0..FONT_W {
                let px = gx + col;
                if px < 0 || px >= img.width as i32 {
                    continue;
                }
                if (bits & (1u8 << (7 - col))) != 0 {
                    img.set(px as u32, py as u32, fg);
                }
            }
        }
    }
}

/// Format EAN-13 human-readable digits cleanly (`d0  d1..d6  d7..d12`).
pub fn format_ean13_human(digits: &str) -> String {
    if digits.len() == 13 {
        format!("{}  {}  {}", &digits[0..1], &digits[1..7], &digits[7..13])
    } else {
        String::from(digits)
    }
}

/// Render the current QR code or linear barcode to a crisp high-resolution `RgbaImage`.
pub fn render_code_image(
    code: &RenderedCode,
    snap: &ProjectSnapshot,
    include_caption: bool,
) -> Result<RgbaImage, &'static str> {
    let (fg_rgb, bg_rgb) = snap.theme.colors();
    let fg = rgb_to_rgba(fg_rgb);
    let bg = rgb_to_rgba(bg_rgb);
    let cap_text = if include_caption && snap.show_caption && !snap.caption.trim().is_empty() {
        Some(snap.caption.trim())
    } else {
        None
    };

    match code {
        RenderedCode::Qr(qr) => render_qr_image(qr, snap.module_style, snap.quiet_modules, fg, bg, cap_text),
        RenderedCode::Linear(bc) => render_linear_image(bc, snap.quiet_modules, fg, bg, cap_text),
        RenderedCode::Error(_) => Err("Cannot export while barcode has an encoding error"),
    }
}

fn render_qr_image(
    qr: &QrMatrix,
    style: ModuleStyle,
    quiet_modules: u8,
    fg: u32,
    bg: u32,
    caption: Option<&str>,
) -> Result<RgbaImage, &'static str> {
    let q = quiet_modules.max(2) as usize;
    let total_mod = qr.size + q * 2;
    let cell: usize = if total_mod <= 37 { 12 } else if total_mod <= 49 { 10 } else { 8 };
    let img_w = (total_mod * cell) as u32;
    let cap_h: u32 = if caption.is_some() { 32 } else { 0 };
    let img_h = img_w + cap_h;

    let mut img = RgbaImage::new(img_w, img_h, bg).ok_or("Image allocation failed")?;
    for r in 0..qr.size {
        for c in 0..qr.size {
            if qr.get(r, c) {
                let px = ((c + q) * cell) as i32;
                let py = ((r + q) * cell) as i32;
                if style == ModuleStyle::Rounded && !qr.is_finder_module(r, c) {
                    fill_img_rounded_cell(&mut img, px, py, cell as i32, fg);
                } else {
                    fill_img_rect(&mut img, px, py, cell as i32, cell as i32, fg);
                }
            }
        }
    }
    if let Some(cap) = caption {
        draw_ascii_centered(&mut img, cap, img_w as i32 + 6, fg);
    }
    Ok(img)
}

fn render_linear_image(
    bc: &LinearBarcode,
    quiet_modules: u8,
    fg: u32,
    bg: u32,
    caption: Option<&str>,
) -> Result<RgbaImage, &'static str> {
    let q: usize = if quiet_modules <= 2 { 7 } else { 10 };
    let total_mod = bc.modules.len() + q * 2;
    let bar_w: usize = if total_mod <= 150 { 4 } else if total_mod <= 260 { 3 } else { 2 };
    let img_w = (total_mod * bar_w).max(240) as u32;
    let pad_top: i32 = 20;
    let bar_h: i32 = 120;
    let guard_extra: i32 = if bc.kind == LinearKind::Ean13 { 14 } else { 0 };
    let cap_extra: u32 = if caption.is_some() { 26 } else { 0 };
    let img_h = (pad_top + bar_h + guard_extra + 34) as u32 + cap_extra;

    let mut img = RgbaImage::new(img_w, img_h, bg).ok_or("Image allocation failed")?;
    let content_w = (total_mod * bar_w) as i32;
    let x_off = ((img_w as i32) - content_w) / 2 + (q * bar_w) as i32;

    for (i, &dark) in bc.modules.iter().enumerate() {
        if dark {
            let h = if bc.is_guard[i] {
                bar_h + guard_extra
            } else {
                bar_h
            };
            fill_img_rect(&mut img, x_off + (i * bar_w) as i32, pad_top, bar_w as i32, h, fg);
        }
    }

    let human = if bc.kind == LinearKind::Ean13 {
        format_ean13_human(&bc.human_text)
    } else {
        bc.human_text.clone()
    };
    draw_ascii_centered(&mut img, &human, pad_top + bar_h + guard_extra + 8, fg);
    if let Some(cap) = caption {
        draw_ascii_centered(&mut img, cap, pad_top + bar_h + guard_extra + 30, fg);
    }
    Ok(img)
}

/// Export crisp Vector SVG string (pure integer coordinates, run-length merged rects).
pub fn export_svg(code: &RenderedCode, snap: &ProjectSnapshot) -> Result<String, &'static str> {
    let (fg_rgb, bg_rgb) = snap.theme.colors();
    let fg_hex = hex_color_str(fg_rgb);
    let bg_hex = hex_color_str(bg_rgb);
    let cap = if snap.show_caption && !snap.caption.trim().is_empty() {
        Some(snap.caption.trim())
    } else {
        None
    };

    match code {
        RenderedCode::Qr(qr) => {
            let q = snap.quiet_modules.max(2) as usize;
            let cell = 10usize;
            let total_mod = qr.size + q * 2;
            let svg_w = total_mod * cell;
            let cap_h = if cap.is_some() { 30 } else { 0 };
            let svg_h = svg_w + cap_h;

            let mut s = String::with_capacity(4096);
            s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
            s.push_str(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {svg_w} {svg_h}\" width=\"{svg_w}\" height=\"{svg_h}\" shape-rendering=\"crispEdges\">\n"
            ));
            s.push_str(&format!(
                "  <title>QRStudio V{} ECC {} ({}x{})</title>\n",
                qr.version,
                qr.ecc.short_code(),
                qr.size,
                qr.size
            ));
            s.push_str(&format!(
                "  <rect x=\"0\" y=\"0\" width=\"{svg_w}\" height=\"{svg_h}\" fill=\"{bg_hex}\"/>\n"
            ));
            s.push_str(&format!("  <g fill=\"{fg_hex}\">\n"));

            if snap.module_style == ModuleStyle::Square {
                for r in 0..qr.size {
                    let mut c = 0usize;
                    while c < qr.size {
                        if !qr.get(r, c) {
                            c += 1;
                            continue;
                        }
                        let start = c;
                        while c < qr.size && qr.get(r, c) {
                            c += 1;
                        }
                        let rx = (start + q) * cell;
                        let ry = (r + q) * cell;
                        let rw = (c - start) * cell;
                        s.push_str(&format!(
                            "    <rect x=\"{rx}\" y=\"{ry}\" width=\"{rw}\" height=\"{cell}\"/>\n"
                        ));
                    }
                }
            } else {
                for r in 0..qr.size {
                    for c in 0..qr.size {
                        if qr.get(r, c) {
                            let rx = (c + q) * cell;
                            let ry = (r + q) * cell;
                            if qr.is_finder_module(r, c) {
                                s.push_str(&format!(
                                    "    <rect x=\"{rx}\" y=\"{ry}\" width=\"{cell}\" height=\"{cell}\"/>\n"
                                ));
                            } else {
                                s.push_str(&format!(
                                    "    <rect x=\"{rx}\" y=\"{ry}\" width=\"{cell}\" height=\"{cell}\" rx=\"3\" ry=\"3\"/>\n"
                                ));
                            }
                        }
                    }
                }
            }
            s.push_str("  </g>\n");

            if let Some(text) = cap {
                let cx = svg_w / 2;
                let cy = svg_w + 18;
                s.push_str(&format!(
                    "  <text x=\"{cx}\" y=\"{cy}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\" fill=\"{fg_hex}\">{}</text>\n",
                    escape_xml(text)
                ));
            }
            s.push_str("</svg>\n");
            Ok(s)
        }
        RenderedCode::Linear(bc) => {
            let q: usize = if snap.quiet_modules <= 2 { 7 } else { 10 };
            let bar_w = 3usize;
            let total_mod = bc.modules.len() + q * 2;
            let svg_w = total_mod * bar_w;
            let top = 16usize;
            let bar_h = 108usize;
            let guard_h = if bc.kind == LinearKind::Ean13 { 122usize } else { 108usize };
            let cap_h = if cap.is_some() { 24usize } else { 0 };
            let svg_h = top + guard_h + 32 + cap_h;

            let mut s = String::with_capacity(2048);
            s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
            s.push_str(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {svg_w} {svg_h}\" width=\"{svg_w}\" height=\"{svg_h}\" shape-rendering=\"crispEdges\">\n"
            ));
            s.push_str(&format!(
                "  <rect x=\"0\" y=\"0\" width=\"{svg_w}\" height=\"{svg_h}\" fill=\"{bg_hex}\"/>\n"
            ));
            s.push_str(&format!("  <g fill=\"{fg_hex}\">\n"));

            let mut i = 0usize;
            while i < bc.modules.len() {
                if !bc.modules[i] {
                    i += 1;
                    continue;
                }
                let start = i;
                let g = bc.is_guard[i];
                while i < bc.modules.len() && bc.modules[i] && bc.is_guard[i] == g {
                    i += 1;
                }
                let rx = (start + q) * bar_w;
                let rw = (i - start) * bar_w;
                let rh = if g { guard_h } else { bar_h };
                s.push_str(&format!(
                    "    <rect x=\"{rx}\" y=\"{top}\" width=\"{rw}\" height=\"{rh}\"/>\n"
                ));
            }
            s.push_str("  </g>\n");

            let human = if bc.kind == LinearKind::Ean13 {
                format_ean13_human(&bc.human_text)
            } else {
                bc.human_text.clone()
            };
            let cx = svg_w / 2;
            let hy = top + guard_h + 18;
            s.push_str(&format!(
                "  <text x=\"{cx}\" y=\"{hy}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"14\" font-weight=\"bold\" fill=\"{fg_hex}\">{}</text>\n",
                escape_xml(&human)
            ));
            if let Some(text) = cap {
                let cy = hy + 20;
                s.push_str(&format!(
                    "  <text x=\"{cx}\" y=\"{cy}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"12\" fill=\"{fg_hex}\">{}</text>\n",
                    escape_xml(text)
                ));
            }
            s.push_str("</svg>\n");
            Ok(s)
        }
        RenderedCode::Error(_) => Err("Cannot export SVG while barcode has an encoding error"),
    }
}

/// Export High-Resolution PNG bytes via `studio_io::encode_png`.
pub fn export_png_bytes(code: &RenderedCode, snap: &ProjectSnapshot) -> Result<Vec<u8>, &'static str> {
    let img = render_code_image(code, snap, true)?;
    Ok(encode_png(&img))
}

fn truncate_ascii(s: &str, max_len: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) >= 0x20 && (c as u32) <= 0x7E => c,
            _ => '?',
        };
        if out.len() >= max_len {
            if max_len >= 3 {
                out.truncate(max_len - 3);
                out.push_str("...");
            }
            break;
        }
        out.push(mapped);
    }
    out
}

/// Export Printable A4 2x4 Label Sheet PDF 1.4 (`/home/qr_labels.pdf`) via `studio_io::PdfDoc`.
pub fn export_a4_label_pdf(
    code: &RenderedCode,
    snap: &ProjectSnapshot,
    payload: &str,
) -> Result<Vec<u8>, &'static str> {
    let code_img = render_code_image(code, snap, false)?;
    let (fg_rgb, bg_rgb) = snap.theme.colors();
    let contrast = contrast_badge_text(fg_rgb, bg_rgb);

    let spec_line = match code {
        RenderedCode::Qr(qr) => format!(
            "QR Code | Version {} ({}x{}) | ECC {} | Mask {} | QZ {} | {}",
            qr.version,
            qr.size,
            qr.size,
            qr.ecc.short_code(),
            qr.mask,
            snap.quiet_modules,
            contrast
        ),
        RenderedCode::Linear(bc) => match bc.kind {
            LinearKind::Code128B => format!(
                "Code 128B | {} modules | Mod-103 Check {} | {}",
                bc.modules.len(),
                bc.checksum,
                contrast
            ),
            LinearKind::Ean13 => format!(
                "EAN-13 | 95 modules | GTIN {} | Check {} | {}",
                bc.human_text, bc.checksum, contrast
            ),
        },
        RenderedCode::Error(_) => return Err("Cannot export PDF while barcode has an error"),
    };

    let mut doc = PdfDoc::new("QRStudio A4 2x4 Label Sheet");
    let mut page = PdfPage::a4();

    // Header band
    page.fill_rect(28, 18, 539, 34, PdfColor::rgb(15, 23, 42));
    page.draw_text(
        40,
        35,
        13,
        PdfFont::HelveticaBold,
        PdfColor::rgb(248, 250, 252),
        "QRStudio - Printable A4 2x4 Label Sheet",
    );
    page.draw_text(
        40,
        47,
        8,
        PdfFont::Courier,
        PdfColor::rgb(148, 163, 184),
        &truncate_ascii(&spec_line, 88),
    );

    // 2 columns x 4 rows = 8 printable labels on A4 (595 x 842 pt)
    let margin_x = 28;
    let start_y = 64;
    let cell_w = 262;
    let cell_h = 184;
    let gap_x = 15;
    let gap_y = 10;

    let label_cap = if snap.show_caption && !snap.caption.trim().is_empty() {
        truncate_ascii(snap.caption.trim(), 34)
    } else {
        truncate_ascii(payload, 34)
    };
    let label_sub = truncate_ascii(payload, 40);

    for row in 0..4 {
        for col in 0..2 {
            let lx = margin_x + col * (cell_w + gap_x);
            let ly = start_y + row * (cell_h + gap_y);

            // Cut-line border
            page.stroke_rect(lx, ly, cell_w, cell_h, PdfColor::rgb(203, 213, 225), 7);

            match code {
                RenderedCode::Qr(_) => {
                    let qr_pt = 116;
                    let ix = lx + (cell_w - qr_pt) / 2;
                    let iy = ly + 10;
                    page.draw_image(ix, iy, qr_pt, qr_pt, &code_img);
                    page.draw_text(
                        lx + 14,
                        ly + 144,
                        10,
                        PdfFont::HelveticaBold,
                        PdfColor::rgb(15, 23, 42),
                        &label_cap,
                    );
                    page.draw_text(
                        lx + 14,
                        ly + 158,
                        8,
                        PdfFont::Courier,
                        PdfColor::rgb(71, 85, 105),
                        &label_sub,
                    );
                    page.draw_text(
                        lx + 14,
                        ly + 172,
                        7,
                        PdfFont::Helvetica,
                        PdfColor::rgb(100, 116, 139),
                        &format!("Label #{}  |  {}  |  {}", row * 2 + col + 1, snap.mode.iso_name(), contrast),
                    );
                }
                RenderedCode::Linear(_) => {
                    let bw = 228;
                    let bh = 102;
                    let ix = lx + (cell_w - bw) / 2;
                    let iy = ly + 16;
                    page.draw_image(ix, iy, bw, bh, &code_img);
                    page.draw_text(
                        lx + 14,
                        ly + 138,
                        10,
                        PdfFont::HelveticaBold,
                        PdfColor::rgb(15, 23, 42),
                        &label_cap,
                    );
                    page.draw_text(
                        lx + 14,
                        ly + 154,
                        8,
                        PdfFont::Courier,
                        PdfColor::rgb(71, 85, 105),
                        &label_sub,
                    );
                    page.draw_text(
                        lx + 14,
                        ly + 170,
                        7,
                        PdfFont::Helvetica,
                        PdfColor::rgb(100, 116, 139),
                        &format!("Label #{}  |  {}  |  {}", row * 2 + col + 1, snap.mode.iso_name(), contrast),
                    );
                }
                RenderedCode::Error(_) => {}
            }
        }
    }

    doc.add_page(page);
    Ok(doc.finish())
}

// ============================================================================
// `.qr.json` Project Round-Trip Serializer & Parser
// ============================================================================

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn serialize_project_json(snap: &ProjectSnapshot) -> String {
    let mut s = String::with_capacity(1024);
    s.push_str("{\n");
    s.push_str("  \"format\": \"qrstudio-project-v1\",\n");
    s.push_str(&format!("  \"mode\": \"{}\",\n", snap.mode.id_str()));
    s.push_str(&format!("  \"template\": \"{}\",\n", snap.template.id_str()));
    s.push_str(&format!("  \"ecc\": \"{}\",\n", snap.ecc.short_code()));
    s.push_str(&format!("  \"theme\": \"{}\",\n", snap.theme.id_str()));
    s.push_str(&format!("  \"module_style\": \"{}\",\n", snap.module_style.id_str()));
    s.push_str(&format!("  \"quiet_modules\": {},\n", snap.quiet_modules));
    s.push_str(&format!("  \"show_caption\": {},\n", snap.show_caption));
    s.push_str(&format!("  \"caption\": \"{}\",\n", json_escape(&snap.caption)));
    s.push_str(&format!("  \"url_value\": \"{}\",\n", json_escape(&snap.url_value)));
    s.push_str(&format!("  \"url_ref\": \"{}\",\n", json_escape(&snap.url_ref)));
    s.push_str(&format!("  \"wifi_ssid\": \"{}\",\n", json_escape(&snap.wifi_ssid)));
    s.push_str(&format!("  \"wifi_password\": \"{}\",\n", json_escape(&snap.wifi_password)));
    s.push_str(&format!("  \"wifi_security\": \"{}\",\n", snap.wifi_security.qr_token()));
    s.push_str(&format!("  \"wifi_hidden\": {},\n", snap.wifi_hidden));
    s.push_str(&format!("  \"vcard_name\": \"{}\",\n", json_escape(&snap.vcard_name)));
    s.push_str(&format!("  \"vcard_org\": \"{}\",\n", json_escape(&snap.vcard_org)));
    s.push_str(&format!("  \"vcard_phone\": \"{}\",\n", json_escape(&snap.vcard_phone)));
    s.push_str(&format!("  \"vcard_email\": \"{}\",\n", json_escape(&snap.vcard_email)));
    s.push_str(&format!("  \"email_to\": \"{}\",\n", json_escape(&snap.email_to)));
    s.push_str(&format!("  \"email_subject\": \"{}\",\n", json_escape(&snap.email_subject)));
    s.push_str(&format!("  \"email_body\": \"{}\",\n", json_escape(&snap.email_body)));
    s.push_str(&format!("  \"plain_text_mode\": {},\n", snap.plain_text_mode));
    s.push_str(&format!("  \"ean_digits\": \"{}\",\n", json_escape(&snap.ean_digits)));
    s.push_str(&format!("  \"ean_product\": \"{}\"\n", json_escape(&snap.ean_product)));
    s.push_str("}\n");
    s
}

fn find_json_field<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let after_key = &src[pos + needle.len()..];
    let colon = after_key.find(':')?;
    Some(after_key[colon + 1..].trim_start())
}

fn parse_json_str(src: &str, key: &str) -> Option<String> {
    let rest = find_json_field(src, key)?;
    if !rest.starts_with('"') {
        return None;
    }
    let mut chars = rest[1..].chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('/') => out.push('/'),
                Some(other) => out.push(other),
                None => break,
            },
            c => out.push(c),
        }
    }
    None
}

fn parse_json_bool(src: &str, key: &str) -> Option<bool> {
    let rest = find_json_field(src, key)?;
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_json_u8(src: &str, key: &str) -> Option<u8> {
    let rest = find_json_field(src, key)?;
    let mut digits = String::new();
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else {
            break;
        }
    }
    digits.parse::<u8>().ok()
}

pub fn deserialize_project_json(src: &str) -> Result<ProjectSnapshot, &'static str> {
    let fmt = parse_json_str(src, "format").ok_or("Missing format field in .qr.json")?;
    if fmt != "qrstudio-project-v1" {
        return Err("Unsupported .qr.json format version");
    }

    let mut snap = ProjectSnapshot::default_showcase();
    if let Some(v) = parse_json_str(src, "mode") {
        snap.mode = CodeMode::from_id_str(&v);
    }
    if let Some(v) = parse_json_str(src, "template") {
        snap.template = PayloadTemplate::from_id_str(&v);
    }
    if let Some(v) = parse_json_str(src, "ecc") {
        snap.ecc = match v.as_str() {
            "L" => QrEcc::L,
            "Q" => QrEcc::Q,
            "H" => QrEcc::H,
            _ => QrEcc::M,
        };
    }
    if let Some(v) = parse_json_str(src, "theme") {
        snap.theme = ColorTheme::from_id_str(&v);
    }
    if let Some(v) = parse_json_str(src, "module_style") {
        snap.module_style = ModuleStyle::from_id_str(&v);
    }
    if let Some(q) = parse_json_u8(src, "quiet_modules") {
        snap.quiet_modules = if q <= 2 { 2 } else { 4 };
    }
    if let Some(b) = parse_json_bool(src, "show_caption") {
        snap.show_caption = b;
    }
    if let Some(v) = parse_json_str(src, "caption") {
        snap.caption = v;
    }
    if let Some(v) = parse_json_str(src, "url_value") {
        snap.url_value = v;
    }
    if let Some(v) = parse_json_str(src, "url_ref") {
        snap.url_ref = v;
    }
    if let Some(v) = parse_json_str(src, "wifi_ssid") {
        snap.wifi_ssid = v;
    }
    if let Some(v) = parse_json_str(src, "wifi_password") {
        snap.wifi_password = v;
    }
    if let Some(v) = parse_json_str(src, "wifi_security") {
        snap.wifi_security = WifiSecurity::from_token(&v);
    }
    if let Some(b) = parse_json_bool(src, "wifi_hidden") {
        snap.wifi_hidden = b;
    }
    if let Some(v) = parse_json_str(src, "vcard_name") {
        snap.vcard_name = v;
    }
    if let Some(v) = parse_json_str(src, "vcard_org") {
        snap.vcard_org = v;
    }
    if let Some(v) = parse_json_str(src, "vcard_phone") {
        snap.vcard_phone = v;
    }
    if let Some(v) = parse_json_str(src, "vcard_email") {
        snap.vcard_email = v;
    }
    if let Some(v) = parse_json_str(src, "email_to") {
        snap.email_to = v;
    }
    if let Some(v) = parse_json_str(src, "email_subject") {
        snap.email_subject = v;
    }
    if let Some(v) = parse_json_str(src, "email_body") {
        snap.email_body = v;
    }
    if let Some(b) = parse_json_bool(src, "plain_text_mode") {
        snap.plain_text_mode = b;
    }
    if let Some(v) = parse_json_str(src, "ean_digits") {
        snap.ean_digits = v;
    }
    if let Some(v) = parse_json_str(src, "ean_product") {
        snap.ean_product = v;
    }
    Ok(snap)
}
