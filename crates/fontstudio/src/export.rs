//! Industry-standard specimen exporters for FontStudio Pro:
//! - PDF 1.4 Type Specimen Sheet (`.pdf`) via `studio_io::PdfDoc`
//! - SVG 1.1 Type Specimen Poster (`.svg`) via `studio_io::XmlWriter`
//! - CSS `@font-face` Stylesheet (`.css`)
//! - PNG Type Specimen Card (`.png`) via `studio_io::RgbaImage` + `encode_png`
//!
//! Pure `no_std + alloc`, zero floating-point arithmetic, 64 KiB bare-metal stack safe.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use gui_core::Font8x16;
use studio_io::{encode_png, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage, XmlWriter};

use crate::sfnt::{FontCategory, ParsedSfnt, UnicodeBlock};

#[derive(Debug, Clone)]
pub struct SpecimenSettings {
    pub sample_text: String,
    pub base_size_px: u16,
    pub tracking_px: i8,
    pub line_height_pct: u16,
    pub dark_preview: bool,
}

impl Default for SpecimenSettings {
    fn default() -> Self {
        Self {
            sample_text: String::from("The quick brown fox jumps over the lazy dog 0123456789"),
            base_size_px: 16,
            tracking_px: 0,
            line_height_pct: 140,
            dark_preview: true,
        }
    }
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    if out.is_empty() {
        String::from("specimen-font")
    } else {
        out
    }
}

fn ascii_safe_specimen(text: &str) -> String {
    let mut has_ascii_alnum = false;
    let mut out = String::new();
    for ch in text.chars() {
        if (0x20..=0x7E).contains(&(ch as u32)) {
            if ch.is_ascii_alphanumeric() {
                has_ascii_alnum = true;
            }
            out.push(ch);
        }
    }
    let trimmed = out.trim();
    if has_ascii_alnum && trimmed.len() >= 4 {
        String::from(trimmed)
    } else {
        String::from("The quick brown fox jumps over the lazy dog 0123456789")
    }
}

fn choose_pdf_font(font: &ParsedSfnt, cat: FontCategory) -> PdfFont {
    if font.is_monospace || cat == FontCategory::Mono {
        PdfFont::Courier
    } else if font.is_italic {
        PdfFont::HelveticaOblique
    } else if font.is_bold || font.weight_class >= 600 || cat == FontCategory::Display {
        PdfFont::HelveticaBold
    } else {
        PdfFont::Helvetica
    }
}

// ============================================================================
// 1. PNG Specimen Renderer (640 x 420 RGBA -> studio_io::encode_png)
// ============================================================================

fn fill_rect_img(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, px: u32) {
    let x0 = x.max(0).min(img.width as i32);
    let y0 = y.max(0).min(img.height as i32);
    let x1 = (x + w).max(0).min(img.width as i32);
    let y1 = (y + h).max(0).min(img.height as i32);
    for py in y0..y1 {
        let row = (py as u32 * img.width) as usize;
        for px_i in x0..x1 {
            img.pixels[row + px_i as usize] = px;
        }
    }
}

fn draw_rect_border_img(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, px: u32) {
    fill_rect_img(img, x, y, w, 1, px);
    fill_rect_img(img, x, y + h - 1, w, 1, px);
    fill_rect_img(img, x, y, 1, h, px);
    fill_rect_img(img, x + w - 1, y, 1, h, px);
}

#[allow(clippy::too_many_arguments)]
fn draw_scaled_text_img(
    img: &mut RgbaImage,
    bm: &Font8x16<'_>,
    mut x: i32,
    y: i32,
    scale: i32,
    tracking: i32,
    bold: bool,
    italic: bool,
    color: u32,
    max_x: i32,
    text: &str,
) {
    let sc = scale.max(1);
    for ch in text.chars() {
        let code = if (0x20..=0x7E).contains(&(ch as u32)) {
            ch as u8
        } else {
            b'?'
        };
        if x + 8 * sc > max_x {
            break;
        }
        let glyph = bm.glyph(code);
        for (gy, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let slant = if italic { ((15 - gy as i32) * sc) / 6 } else { 0 };
            for gx in 0..8 {
                if (bits & (0x80 >> gx)) != 0 {
                    let px = x + gx * sc + slant;
                    let py = y + gy as i32 * sc;
                    fill_rect_img(img, px, py, sc + if bold { 1 } else { 0 }, sc, color);
                }
            }
        }
        x += 8 * sc + tracking;
    }
}

/// Render a crisp 640x420 PNG Type Specimen image using embedded bitmap typography & metrics bars.
pub fn render_specimen_image(
    font: &ParsedSfnt,
    cat: FontCategory,
    settings: &SpecimenSettings,
) -> RgbaImage {
    let w = 640u32;
    let h = 420u32;
    let (bg, card_bg, border, fg, muted, accent, guide) = if settings.dark_preview {
        (
            RgbaImage::pack(14, 19, 32, 255),
            RgbaImage::pack(22, 30, 48, 255),
            RgbaImage::pack(54, 72, 104, 255),
            RgbaImage::pack(241, 246, 252, 255),
            RgbaImage::pack(148, 168, 196, 255),
            RgbaImage::pack(56, 189, 248, 255),
            RgbaImage::pack(52, 211, 153, 255),
        )
    } else {
        (
            RgbaImage::pack(244, 247, 252, 255),
            RgbaImage::pack(255, 255, 255, 255),
            RgbaImage::pack(200, 212, 228, 255),
            RgbaImage::pack(20, 28, 44, 255),
            RgbaImage::pack(90, 106, 130, 255),
            RgbaImage::pack(24, 100, 196, 255),
            RgbaImage::pack(16, 148, 108, 255),
        )
    };

    let mut img = RgbaImage::new(w, h, bg).expect("640x420 fits memory");
    let bm = Font8x16::embedded();

    // Header band
    fill_rect_img(&mut img, 12, 12, 616, 62, card_bg);
    draw_rect_border_img(&mut img, 12, 12, 616, 62, border);
    fill_rect_img(&mut img, 12, 12, 6, 62, accent);

    draw_scaled_text_img(
        &mut img,
        &bm,
        28,
        20,
        2,
        1,
        true,
        font.is_italic,
        fg,
        460,
        &font.family,
    );
    let badge = format!(
        "{} | {} | W{} | UPM {}",
        font.flavor.badge(),
        cat.label(),
        font.weight_class,
        font.units_per_em
    );
    draw_scaled_text_img(&mut img, &bm, 28, 54, 1, 0, false, false, muted, 616, &badge);
    let gcount = format!("{} glyphs", font.num_glyphs);
    draw_scaled_text_img(&mut img, &bm, 500, 24, 1, 0, true, false, accent, 618, &gcount);

    // Waterfall specimen card
    fill_rect_img(&mut img, 12, 84, 616, 196, card_bg);
    draw_rect_border_img(&mut img, 12, 84, 616, 196, border);

    let ascii_text = ascii_safe_specimen(&settings.sample_text);
    let trk = settings.tracking_px as i32;
    let is_bold = font.is_bold || font.weight_class >= 600;

    // 3x display hero
    fill_rect_img(&mut img, 24, 140, 592, 1, guide); // baseline guide
    draw_scaled_text_img(
        &mut img,
        &bm,
        26,
        96,
        3,
        trk,
        is_bold,
        font.is_italic,
        fg,
        616,
        &ascii_text,
    );
    draw_scaled_text_img(&mut img, &bm, 26, 152, 1, 0, false, false, muted, 616, "48px / 24px / 16px WATERFALL");

    // 2x mid line
    draw_scaled_text_img(
        &mut img,
        &bm,
        26,
        172,
        2,
        trk,
        is_bold,
        font.is_italic,
        fg,
        616,
        &ascii_text,
    );

    // 1x regular + alphabet + numerals
    draw_scaled_text_img(
        &mut img,
        &bm,
        26,
        214,
        1,
        trk,
        is_bold,
        font.is_italic,
        fg,
        616,
        &ascii_text,
    );
    draw_scaled_text_img(
        &mut img,
        &bm,
        26,
        236,
        1,
        1,
        false,
        false,
        muted,
        616,
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ  abcdefghijklmnopqrstuvwxyz",
    );
    draw_scaled_text_img(
        &mut img,
        &bm,
        26,
        256,
        1,
        1,
        false,
        false,
        accent,
        616,
        "0123456789  !@#$%^&*()_+-=[]{}|;:',.<>/?",
    );

    // Bottom Left: SFNT Metrics Card
    fill_rect_img(&mut img, 12, 290, 302, 118, card_bg);
    draw_rect_border_img(&mut img, 12, 290, 302, 118, border);
    draw_scaled_text_img(&mut img, &bm, 24, 298, 1, 0, true, false, accent, 306, "SFNT METRICS");
    let m1 = format!("Ascender: {:+}   Descender: {:+}", font.ascender, font.descender);
    let m2 = format!("LineGap: {}   x-H: {}   Cap: {}", font.line_gap, font.x_height, font.cap_height);
    let m3 = format!(
        "Mono:{}  cmap:f{}  Ctr:{}",
        if font.is_monospace { "Yes" } else { "No" },
        font.cmap_format,
        font.total_glyf_contours
    );
    let m4 = format!("Version: {}", font.version);
    draw_scaled_text_img(&mut img, &bm, 24, 320, 1, 0, false, false, fg, 306, &m1);
    draw_scaled_text_img(&mut img, &bm, 24, 340, 1, 0, false, false, fg, 306, &m2);
    draw_scaled_text_img(&mut img, &bm, 24, 360, 1, 0, false, false, fg, 306, &m3);
    draw_scaled_text_img(&mut img, &bm, 24, 382, 1, 0, false, false, muted, 306, &m4);

    // Bottom Right: Unicode Script Coverage Bars
    fill_rect_img(&mut img, 326, 290, 302, 118, card_bg);
    draw_rect_border_img(&mut img, 326, 290, 302, 118, border);
    draw_scaled_text_img(&mut img, &bm, 338, 298, 1, 0, true, false, accent, 620, "UNICODE COVERAGE");

    for (idx, block) in UnicodeBlock::ALL.iter().enumerate() {
        let row_y = 318 + (idx as i32) * 12;
        let pct = font.coverage.pct(*block) as i32;
        draw_scaled_text_img(&mut img, &bm, 338, row_y - 2, 1, 0, false, false, muted, 405, block.short_label());
        fill_rect_img(&mut img, 412, row_y + 1, 160, 8, bg);
        let fill_w = (160 * pct) / 100;
        if fill_w > 0 {
            fill_rect_img(&mut img, 412, row_y + 1, fill_w, 8, if pct >= 80 { guide } else { accent });
        }
        let p_lbl = format!("{:3}%", pct);
        draw_scaled_text_img(&mut img, &bm, 578, row_y - 2, 1, 0, false, false, fg, 624, &p_lbl);
    }

    img
}

/// Export a PNG Type Specimen card (`.png`).
pub fn export_png_specimen(
    font: &ParsedSfnt,
    cat: FontCategory,
    settings: &SpecimenSettings,
) -> Vec<u8> {
    let img = render_specimen_image(font, cat, settings);
    encode_png(&img)
}

// ============================================================================
// 2. PDF 1.4 Type Specimen Sheet (`.pdf`) via studio_io::PdfDoc
// ============================================================================

/// Export a standards-compliant PDF 1.4 Type Specimen Sheet (A4 `595 x 842 pt`).
pub fn export_pdf_specimen(
    font: &ParsedSfnt,
    cat: FontCategory,
    settings: &SpecimenSettings,
) -> Vec<u8> {
    let title = format!("FontStudio Pro Specimen - {}", font.full_name);
    let mut doc = PdfDoc::new(&title);
    doc.author = String::from("FontStudio Pro (FreeModOS)");
    let mut page = PdfPage::a4();

    let ink = PdfColor::rgb(20, 28, 44);
    let muted = PdfColor::rgb(92, 108, 132);
    let navy = PdfColor::rgb(22, 34, 58);
    let accent = PdfColor::rgb(30, 128, 212);
    let emerald = PdfColor::rgb(16, 152, 108);
    let card = PdfColor::rgb(244, 247, 252);
    let rule = PdfColor::rgb(210, 220, 234);

    // Header Banner
    page.fill_rect(36, 32, 523, 76, navy);
    page.fill_rect(36, 32, 6, 76, accent);
    page.draw_text(
        54,
        62,
        22,
        PdfFont::HelveticaBold,
        PdfColor::rgb(255, 255, 255),
        &font.family,
    );
    let sub_line = format!(
        "{}  |  {}  |  Category: {}  |  Weight {}  |  UPM {}  |  {} Glyphs",
        font.subfamily,
        font.flavor.label(),
        cat.label(),
        font.weight_class,
        font.units_per_em,
        font.num_glyphs
    );
    page.draw_text(54, 86, 10, PdfFont::Helvetica, PdfColor::rgb(194, 214, 238), &sub_line);
    page.draw_text(
        438,
        54,
        9,
        PdfFont::HelveticaBold,
        PdfColor::rgb(112, 206, 255),
        "FONTSTUDIO PRO SPECIMEN",
    );

    // Section 1: Waterfall Specimen
    page.draw_text(36, 132, 11, PdfFont::HelveticaBold, accent, "1. TYPE SPECIMEN WATERFALL");
    page.draw_line(36, 138, 559, 138, rule, 8);

    let pdf_font = choose_pdf_font(font, cat);
    let ascii = ascii_safe_specimen(&settings.sample_text);
    let sizes = [32i32, 24, 18, 14, 11];
    let mut y = 172i32;
    for &sz in &sizes {
        let sz_tag = format!("{:2}pt", sz);
        page.draw_text(36, y, 9, PdfFont::Courier, muted, &sz_tag);
        page.draw_line(72, y + 3, 559, y + 3, PdfColor::rgb(232, 238, 246), 5);
        let max_chars = (480 / (sz * 55 / 100).max(5)).max(16) as usize;
        let truncated: String = ascii.chars().take(max_chars).collect();
        page.draw_text(74, y, sz, pdf_font, ink, &truncated);
        y += (sz * settings.line_height_pct as i32 / 100).max(sz + 8);
    }

    // Character set block
    page.fill_rect(36, y + 2, 523, 56, card);
    page.stroke_rect(36, y + 2, 523, 56, rule, 8);
    page.draw_text(48, y + 22, 11, pdf_font, ink, "ABCDEFGHIJKLMNOPQRSTUVWXYZ  abcdefghijklmnopqrstuvwxyz");
    page.draw_text(48, y + 42, 11, pdf_font, ink, "0123456789   0O1lI  != => {} [] () :: ->  !@#$%^&*()-+=<>?");

    let sec2_y = y + 80;

    // Section 2: SFNT Metrics & Vertical Anatomy
    page.draw_text(36, sec2_y, 11, PdfFont::HelveticaBold, accent, "2. SFNT / OPENTYPE METRICS & ANATOMY");
    page.draw_line(36, sec2_y + 6, 559, sec2_y + 6, rule, 8);

    page.fill_rect(36, sec2_y + 14, 254, 144, card);
    page.stroke_rect(36, sec2_y + 14, 254, 144, rule, 8);

    let rows = [
        format!("Full Name: {}", font.full_name),
        format!("PostScript: {}", font.postscript_name),
        format!("Version: {}", font.version),
        format!("Designer: {}", font.designer),
        format!("UPM: {}   Asc: {:+}   Desc: {:+}", font.units_per_em, font.ascender, font.descender),
        format!("LineGap: {}   x-Height: {}   Cap: {}", font.line_gap, font.x_height, font.cap_height),
        format!(
            "Weight: {}  Mono: {}  cmap: fmt {}",
            font.weight_class,
            if font.is_monospace { "Yes" } else { "No" },
            font.cmap_format
        ),
        format!(
            "Glyphs: {}  Mapped: {}  Contours: {}",
            font.num_glyphs, font.mapped_codepoint_count, font.total_glyf_contours
        ),
    ];
    for (i, line) in rows.iter().enumerate() {
        let short: String = line.chars().take(42).collect();
        page.draw_text(46, sec2_y + 32 + i as i32 * 15, 9, PdfFont::Courier, ink, &short);
    }

    // Unicode Script Coverage Bar Chart (right half)
    page.fill_rect(302, sec2_y + 14, 257, 144, card);
    page.stroke_rect(302, sec2_y + 14, 257, 144, rule, 8);
    page.draw_text(312, sec2_y + 30, 9, PdfFont::HelveticaBold, navy, "Unicode Script Coverage");
    for (i, block) in UnicodeBlock::ALL.iter().enumerate() {
        let ry = sec2_y + 46 + i as i32 * 16;
        let pct = font.coverage.pct(*block) as i32;
        page.draw_text(312, ry, 8, PdfFont::Helvetica, muted, block.label());
        page.fill_rect(390, ry - 7, 120, 8, PdfColor::rgb(224, 232, 244));
        let fw = (120 * pct) / 100;
        if fw > 0 {
            page.fill_rect(390, ry - 7, fw, 8, if pct >= 80 { emerald } else { accent });
        }
        let pl = format!("{}%", pct);
        page.draw_text(518, ry, 8, PdfFont::Courier, ink, &pl);
    }

    // Section 3: Embedded Raster Specimen Preview Card
    let sec3_y = sec2_y + 180;
    if sec3_y + 180 < 820 {
        page.draw_text(36, sec3_y, 11, PdfFont::HelveticaBold, accent, "3. RASTER SPECIMEN CARD PREVIEW");
        page.draw_line(36, sec3_y + 6, 559, sec3_y + 6, rule, 8);
        let preview = render_specimen_image(font, cat, settings);
        let img_h = (800 - (sec3_y + 16)).clamp(120, 210);
        let img_w = (img_h * 640) / 420;
        let img_x = 36 + (523 - img_w) / 2;
        page.draw_image(img_x, sec3_y + 14, img_w, img_h, &preview);
        page.stroke_rect(img_x, sec3_y + 14, img_w, img_h, rule, 8);
    }

    // Footer
    page.draw_line(36, 816, 559, 816, rule, 6);
    page.draw_text(
        36,
        830,
        8,
        PdfFont::Helvetica,
        muted,
        "Generated offline by FontStudio Pro - MIT-licensed Native FreeModOS Typography Inspector",
    );

    doc.add_page(page);
    doc.finish()
}

// ============================================================================
// 3. SVG 1.1 Type Specimen Poster (`.svg`) via studio_io::XmlWriter
// ============================================================================

/// Export a clean, UTF-8 preserving SVG 1.1 Type Specimen Poster (`.svg`).
pub fn export_svg_specimen(
    font: &ParsedSfnt,
    cat: FontCategory,
    settings: &SpecimenSettings,
) -> String {
    let (bg, card, stroke, fg, muted, accent, emerald) = if settings.dark_preview {
        ("#0e1320", "#161e30", "#344666", "#f1f6fc", "#94a8c4", "#38bdf8", "#34d399")
    } else {
        ("#f4f7fc", "#ffffff", "#c8d4e4", "#141c2c", "#5a6a82", "#1864c4", "#10946c")
    };

    let mut w = XmlWriter::with_decl();
    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("width", "900"),
            ("height", "1120"),
            ("viewBox", "0 0 900 1120"),
        ],
    );
    w.raw("\n  ");
    w.elem_text("title", &[], &format!("{} — FontStudio Pro Type Specimen", font.full_name));

    let css_family = format!("'{}', {}", font.family.replace('\'', ""), cat.css_fallback());
    let font_style = if font.is_italic { "italic" } else { "normal" };
    let style_body = format!(
        ".spec {{ font-family: {}; font-weight: {}; font-style: {}; letter-spacing: {}px; }} \
         .ui {{ font-family: system-ui, -apple-system, sans-serif; }} \
         .mono {{ font-family: ui-monospace, monospace; }}",
        css_family, font.weight_class, font_style, settings.tracking_px
    );
    w.raw("\n  ");
    w.elem_text("style", &[], &style_body);

    // Background
    w.raw("\n  ");
    w.empty("rect", &[("x", "0"), ("y", "0"), ("width", "900"), ("height", "1120"), ("fill", bg)]);

    // Header banner
    w.raw("\n  ");
    w.empty("rect", &[("x", "32"), ("y", "28"), ("width", "836"), ("height", "124"), ("rx", "12"), ("fill", card), ("stroke", stroke)]);
    w.raw("\n  ");
    w.empty("rect", &[("x", "32"), ("y", "28"), ("width", "10"), ("height", "124"), ("rx", "4"), ("fill", accent)]);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "62"), ("y", "84"), ("fill", fg), ("font-size", "42"), ("class", "spec")], &font.family);
    let meta_sub = format!(
        "{} · {} · Weight {} · UPM {} · {} Glyphs · {}",
        font.subfamily,
        font.flavor.label(),
        font.weight_class,
        font.units_per_em,
        font.num_glyphs,
        if font.is_monospace { "Monospace" } else { "Proportional" }
    );
    w.raw("\n  ");
    w.elem_text("text", &[("x", "62"), ("y", "118"), ("fill", muted), ("font-size", "16"), ("class", "ui")], &meta_sub);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "740"), ("y", "112"), ("fill", accent), ("font-size", "64"), ("class", "spec")], "Aa");

    // Waterfall section
    w.raw("\n  ");
    w.empty("rect", &[("x", "32"), ("y", "174"), ("width", "836"), ("height", "416"), ("rx", "12"), ("fill", card), ("stroke", stroke)]);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "56"), ("y", "206"), ("fill", accent), ("font-size", "14"), ("font-weight", "700"), ("class", "ui")], "TYPE SPECIMEN WATERFALL");

    let sizes = [48u16, 36, 28, 20, 16, 12];
    let mut y = 266i32;
    for &sz in &sizes {
        let lbl = format!("{}px", sz);
        let y_s = format!("{}", y);
        let sz_s = format!("{}", sz);
        let line_y = format!("{}", y + 6);
        w.raw("\n  ");
        w.empty("line", &[("x1", "110"), ("y1", &line_y), ("x2", "844"), ("y2", &line_y), ("stroke", stroke), ("stroke-dasharray", "3 4")]);
        w.raw("\n  ");
        w.elem_text("text", &[("x", "56"), ("y", &y_s), ("fill", muted), ("font-size", "12"), ("class", "mono")], &lbl);
        w.raw("\n  ");
        w.elem_text("text", &[("x", "114"), ("y", &y_s), ("fill", fg), ("font-size", &sz_s), ("class", "spec")], &settings.sample_text);
        y += ((sz as i32) * (settings.line_height_pct as i32) / 100).max(sz as i32 + 14);
    }

    // Metrics & Anatomy box
    w.raw("\n  ");
    w.empty("rect", &[("x", "32"), ("y", "612"), ("width", "408"), ("height", "240"), ("rx", "12"), ("fill", card), ("stroke", stroke)]);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "56"), ("y", "644"), ("fill", accent), ("font-size", "14"), ("font-weight", "700"), ("class", "ui")], "SFNT METRICS & IDENTITY");
    let info_rows = [
        format!("Full Name: {}", font.full_name),
        format!("Version: {}", font.version),
        format!("Designer: {}", font.designer),
        format!("Units/EM: {}  Asc: {:+}  Desc: {:+}", font.units_per_em, font.ascender, font.descender),
        format!("LineGap: {}  x-Height: {}  Cap-Height: {}", font.line_gap, font.x_height, font.cap_height),
        format!("cmap: Format {} ({} codepoints)", font.cmap_format, font.mapped_codepoint_count),
        format!("glyf Contours: {}  Tables: {}", font.total_glyf_contours, font.tables.len()),
    ];
    for (i, line) in info_rows.iter().enumerate() {
        let ly = format!("{}", 674 + i * 24);
        w.raw("\n  ");
        w.elem_text("text", &[("x", "56"), ("y", &ly), ("fill", fg), ("font-size", "13"), ("class", "mono")], line);
    }

    // Unicode Script Coverage card
    w.raw("\n  ");
    w.empty("rect", &[("x", "460"), ("y", "612"), ("width", "408"), ("height", "240"), ("rx", "12"), ("fill", card), ("stroke", stroke)]);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "484"), ("y", "644"), ("fill", accent), ("font-size", "14"), ("font-weight", "700"), ("class", "ui")], "UNICODE SCRIPT COVERAGE");
    for (i, block) in UnicodeBlock::ALL.iter().enumerate() {
        let ry = 674 + i * 25;
        let pct = font.coverage.pct(*block) as usize;
        let bar_w = (180 * pct) / 100;
        let ry_s = format!("{}", ry);
        let by_s = format!("{}", ry - 11);
        let bw_s = format!("{}", bar_w);
        w.raw("\n  ");
        w.elem_text("text", &[("x", "484"), ("y", &ry_s), ("fill", muted), ("font-size", "13"), ("class", "ui")], block.label());
        w.raw("\n  ");
        w.empty("rect", &[("x", "606"), ("y", &by_s), ("width", "180"), ("height", "12"), ("rx", "3"), ("fill", bg)]);
        if bar_w > 0 {
            w.raw("\n  ");
            w.empty(
                "rect",
                &[("x", "606"), ("y", &by_s), ("width", &bw_s), ("height", "12"), ("rx", "3"), ("fill", if pct >= 80 { emerald } else { accent })],
            );
        }
        w.raw("\n  ");
        w.elem_text("text", &[("x", "796"), ("y", &ry_s), ("fill", fg), ("font-size", "12"), ("class", "mono")], &format!("{}%", pct));
    }

    // Sample Glyph Map strip (16 mapped glyphs)
    w.raw("\n  ");
    w.empty("rect", &[("x", "32"), ("y", "874"), ("width", "836"), ("height", "196"), ("rx", "12"), ("fill", card), ("stroke", stroke)]);
    w.raw("\n  ");
    w.elem_text("text", &[("x", "56"), ("y", "904"), ("fill", accent), ("font-size", "14"), ("font-weight", "700"), ("class", "ui")], "MAPPED UNICODE GLYPH SAMPLER");

    let mut sample_cps = font.codepoints_in_block(UnicodeBlock::BasicLatin, 16);
    if sample_cps.is_empty() {
        sample_cps = (0x41..=0x50).collect();
    }
    for (i, &cp) in sample_cps.iter().take(16).enumerate() {
        let col = i % 8;
        let row = i / 8;
        let gx = 56 + col * 100;
        let gy = 920 + row * 68;
        w.raw("\n  ");
        w.empty(
            "rect",
            &[
                ("x", &format!("{}", gx)),
                ("y", &format!("{}", gy)),
                ("width", "90"),
                ("height", "58"),
                ("rx", "6"),
                ("fill", bg),
                ("stroke", stroke),
            ],
        );
        let ch_s: String = char::from_u32(cp).map(|c| format!("{}", c)).unwrap_or_else(|| String::from("?"));
        w.raw("\n  ");
        w.elem_text(
            "text",
            &[
                ("x", &format!("{}", gx + 36)),
                ("y", &format!("{}", gy + 32)),
                ("fill", fg),
                ("font-size", "22"),
                ("class", "spec"),
            ],
            &ch_s,
        );
        w.raw("\n  ");
        w.elem_text(
            "text",
            &[
                ("x", &format!("{}", gx + 20)),
                ("y", &format!("{}", gy + 50)),
                ("fill", muted),
                ("font-size", "10"),
                ("class", "mono"),
            ],
            &format!("U+{:04X}", cp),
        );
    }

    // Footer
    w.raw("\n  ");
    w.elem_text(
        "text",
        &[("x", "32"), ("y", "1098"), ("fill", muted), ("font-size", "12"), ("class", "ui")],
        "Exported by FontStudio Pro (FreeModOS Native Typography Workbench — MIT License)",
    );
    w.raw("\n");
    w.close("svg");
    w.finish()
}

// ============================================================================
// 4. CSS `@font-face` Stylesheet (`.css`)
// ============================================================================

/// Export a clean CSS `@font-face` + specimen utility stylesheet (`.css`).
pub fn export_css_fontface(
    font: &ParsedSfnt,
    cat: FontCategory,
    source_path: &str,
    settings: &SpecimenSettings,
) -> String {
    let slug = slugify(&font.family);
    let ext = match font.flavor.format_css() {
        "opentype" => "otf",
        _ => "ttf",
    };
    let url_path = if source_path.ends_with(".ttf") || source_path.ends_with(".otf") {
        String::from(source_path)
    } else {
        format!("./fonts/{}.{}", slug, ext)
    };

    let mut ranges = Vec::new();
    for block in UnicodeBlock::ALL {
        if font.coverage.count(block) > 0 {
            ranges.push(block.css_unicode_range());
        }
    }
    if ranges.is_empty() {
        ranges.push("U+0020-007E");
    }
    let unicode_range = ranges.join(", ");
    let style = if font.is_italic { "italic" } else { "normal" };
    let safe_family = font.family.replace('"', "'");
    let safe_ps = font.postscript_name.replace('"', "'");

    format!(
        "/*\n\
         * FontStudio Pro — Generated @font-face Stylesheet\n\
         * Font: {} ({})\n\
         * Version: {} | Designer: {}\n\
         * Metrics: UPM={}, Ascender={}, Descender={}, LineGap={}, Glyphs={}\n\
         * License: {}\n\
         */\n\n\
         @font-face {{\n\
           font-family: \"{}\";\n\
           src:\n\
             local(\"{}\"),\n\
             local(\"{}\"),\n\
             url(\"{}\") format(\"{}\");\n\
           font-weight: {};\n\
           font-style: {};\n\
           font-display: swap;\n\
           unicode-range: {};\n\
         }}\n\n\
         :root {{\n\
           --font-{slug}: \"{}\", {};\n\
           --specimen-size: {}px;\n\
           --specimen-tracking: {}px;\n\
           --specimen-line-height: {}%;\n\
         }}\n\n\
         .specimen-{} {{\n\
           font-family: var(--font-{slug});\n\
           font-size: var(--specimen-size);\n\
           letter-spacing: var(--specimen-tracking);\n\
           line-height: var(--specimen-line-height);\n\
           font-weight: {};\n\
           font-style: {};\n\
         }}\n",
        font.full_name,
        font.flavor.label(),
        font.version,
        font.designer,
        font.units_per_em,
        font.ascender,
        font.descender,
        font.line_gap,
        font.num_glyphs,
        font.license,
        safe_family,
        safe_family,
        safe_ps,
        url_path,
        font.flavor.format_css(),
        font.weight_class,
        style,
        unicode_range,
        safe_family,
        cat.css_fallback(),
        settings.base_size_px,
        settings.tracking_px,
        settings.line_height_pct,
        slug,
        font.weight_class,
        style,
    )
}
