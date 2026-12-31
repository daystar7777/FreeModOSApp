//! InkStudio Pro — Standards-compliant PNG, BMP, Print-Ready PDF 1.4 Manga Page,
//! lossless `.ink.json` multi-layer project round-trip, and PNG/BMP image import.

use alloc::{format, string::String, vec::Vec};
use studio_io::{
    decode_image, encode_bmp, encode_png, FsBackend, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage,
};

use crate::model::{
    rle_decode, rle_encode, BlendMode, BrushKind, Layer, PanelPreset, SymmetryMode, CANVAS_H,
    CANVAS_LEN, CANVAS_W, LAYER_COUNT,
};

pub const DEFAULT_PNG_PATH: &str = "/home/illustration.png";
pub const DEFAULT_BMP_PATH: &str = "/home/illustration.bmp";
pub const DEFAULT_PDF_PATH: &str = "/home/manga_page.pdf";
pub const DEFAULT_SVG_PATH: &str = "/home/illustration.svg";
pub const DEFAULT_PROJECT_PATH: &str = "/home/skyward_ch01.ink.json";

#[derive(Debug, Clone)]
pub struct InkProjectSnapshot {
    pub title: String,
    pub panel_preset: PanelPreset,
    pub active_layer: usize,
    pub brush: BrushKind,
    pub brush_size: u8,
    pub brush_opacity: u8,
    pub stabilizer: u8,
    pub symmetry: SymmetryMode,
    pub fg_color: u32,
    pub bg_color: u32,
    pub flipped_h: bool,
    pub layers: [Layer; LAYER_COUNT],
}

/// Export composited RGBA image as standard 8-bit PNG.
pub fn export_png_file(img: &RgbaImage, fs: &mut dyn FsBackend, path: &str) -> Result<usize, String> {
    let bytes = encode_png(img);
    fs.write_file(path, &bytes)?;
    Ok(bytes.len())
}

/// Export composited RGBA image as standard BMP.
pub fn export_bmp_file(img: &RgbaImage, fs: &mut dyn FsBackend, path: &str) -> Result<usize, String> {
    let bytes = encode_bmp(img);
    fs.write_file(path, &bytes)?;
    Ok(bytes.len())
}

/// Build a print-ready A4 PDF 1.4 Manga Page with crop marks, artwork frame,
/// embedded FlateDecode raster illustration, and studio metadata.
pub fn build_manga_pdf(
    img: &RgbaImage,
    title: &str,
    panel_preset: PanelPreset,
    layers: &[Layer; LAYER_COUNT],
) -> Vec<u8> {
    let mut pdf = PdfDoc::new(&format!("InkStudio Pro - {title}"));
    pdf.author = String::from("InkStudio Pro (FreeModOS)");
    let mut page = PdfPage::a4(); // 595 x 842 pt

    // Subtle paper sheet tint & clean dark studio header bar
    page.fill_rect(0, 0, 595, 842, PdfColor::rgb(252, 250, 246));
    page.fill_rect(36, 34, 523, 46, PdfColor::rgb(20, 22, 32));
    page.draw_text(
        52,
        62,
        16,
        PdfFont::HelveticaBold,
        PdfColor::rgb(255, 255, 255),
        &format!("INKSTUDIO PRO  |  {title}"),
    );
    page.draw_text(
        408,
        61,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(186, 200, 226),
        &format!("Layout: {}", panel_preset.name()),
    );

    // Artwork print frame: 495 x 396 pt (exact 5:4 aspect ratio matching 400x320)
    let ax = 50;
    let ay = 132;
    let aw = 495;
    let ah = 396;

    // Authentic manga print registration crop marks around the bleed/trim corners
    let mark = PdfColor::rgb(64, 72, 92);
    // Top-left crop mark
    page.draw_line(ax - 16, ay, ax - 4, ay, mark, 8);
    page.draw_line(ax, ay - 16, ax, ay - 4, mark, 8);
    // Top-right crop mark
    page.draw_line(ax + aw + 4, ay, ax + aw + 16, ay, mark, 8);
    page.draw_line(ax + aw, ay - 16, ax + aw, ay - 4, mark, 8);
    // Bottom-left crop mark
    page.draw_line(ax - 16, ay + ah, ax - 4, ay + ah, mark, 8);
    page.draw_line(ax, ay + ah + 4, ax, ay + ah + 16, mark, 8);
    // Bottom-right crop mark
    page.draw_line(ax + aw + 4, ay + ah, ax + aw + 16, ay + ah, mark, 8);
    page.draw_line(ax + aw, ay + ah + 4, ax + aw, ay + ah + 16, mark, 8);

    // Embed full-color / manga halftone composited illustration
    page.draw_image(ax, ay, aw, ah, img);
    page.stroke_rect(ax, ay, aw, ah, PdfColor::rgb(20, 21, 28), 18);

    // Print specification & multi-layer breakdown table below artwork
    page.fill_rect(50, 560, 495, 1, PdfColor::rgb(190, 196, 210));
    page.draw_text(
        50,
        584,
        11,
        PdfFont::HelveticaBold,
        PdfColor::rgb(24, 28, 42),
        "MANGA PRINT SHEET SPECIFICATION",
    );
    page.draw_text(
        50,
        604,
        10,
        PdfFont::Courier,
        PdfColor::rgb(52, 60, 78),
        &format!(
            "Canvas: {}x{} px  |  Panel Preset: {}  |  Format: PDF 1.4 Print Sheet",
            CANVAS_W,
            CANVAS_H,
            panel_preset.name()
        ),
    );

    for (idx, layer) in layers.iter().rev().enumerate() {
        let y = 632 + (idx as i32) * 20;
        let vis = if layer.visible { "VISIBLE" } else { "HIDDEN " };
        let line = format!(
            "L{}  {:14}  {}  Blend: {:8}  Opacity: {:3}%",
            LAYER_COUNT - idx,
            layer.name,
            vis,
            layer.blend.name(),
            layer.opacity
        );
        page.draw_text(50, y, 10, PdfFont::Courier, PdfColor::rgb(42, 48, 66), &line);
    }

    page.draw_text(
        50,
        796,
        9,
        PdfFont::HelveticaOblique,
        PdfColor::rgb(110, 118, 136),
        "Generated natively by InkStudio Pro on FreeModOS (pure-integer studio-io PDF 1.4 engine)",
    );

    pdf.add_page(page);
    pdf.finish()
}

pub fn export_pdf_file(
    img: &RgbaImage,
    title: &str,
    panel_preset: PanelPreset,
    layers: &[Layer; LAYER_COUNT],
    fs: &mut dyn FsBackend,
    path: &str,
) -> Result<usize, String> {
    let bytes = build_manga_pdf(img, title, panel_preset, layers);
    fs.write_file(path, &bytes)?;
    Ok(bytes.len())
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < data.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Build a self-contained SVG 1.1 document containing the composited raster illustration
/// plus crisp vector manga panel frames.
pub fn build_manga_svg(img: &RgbaImage, title: &str, panel_preset: PanelPreset) -> String {
    let png = encode_png(img);
    let b64 = base64_encode(&png);
    let mut out = String::with_capacity(b64.len() + 512);
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
        CANVAS_W, CANVAS_H, CANVAS_W, CANVAS_H
    ));
    out.push_str(&format!(
        "  <title>InkStudio Pro - {}</title>\n",
        escape_xml_text(title)
    ));
    out.push_str(&format!(
        "  <image x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" href=\"data:image/png;base64,{}\"/>\n",
        CANVAS_W, CANVAS_H, b64
    ));
    out.push_str("  <g id=\"manga-panels\" fill=\"none\" stroke=\"#14151C\" stroke-width=\"3\">\n");
    for p in panel_preset.panels() {
        out.push_str(&format!(
            "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>\n",
            p.x, p.y, p.w, p.h
        ));
    }
    out.push_str("  </g>\n</svg>\n");
    out
}

pub fn export_svg_file(
    img: &RgbaImage,
    title: &str,
    panel_preset: PanelPreset,
    fs: &mut dyn FsBackend,
    path: &str,
) -> Result<usize, String> {
    let svg = build_manga_svg(img, title, panel_preset);
    let bytes = svg.as_bytes();
    fs.write_file(path, bytes)?;
    Ok(bytes.len())
}

/// Decode a PNG/BMP/PPM/JPEG file via `studio_io::decode_image` and scale/fit to `400x320`.
pub fn import_image_resized(fs: &dyn FsBackend, path: &str) -> Result<Vec<u32>, String> {
    let raw = fs.read_file(path, 8 * 1024 * 1024)?;
    let img = decode_image(&raw)?;
    if img.width as usize == CANVAS_W && img.height as usize == CANVAS_H {
        return Ok(img.pixels);
    }
    let mut out = alloc::vec![0u32; CANVAS_LEN];
    let sw = img.width as usize;
    let sh = img.height as usize;
    if sw == 0 || sh == 0 {
        return Err(String::from("Imported image has zero dimension"));
    }
    for y in 0..CANVAS_H {
        let sy = (y * sh) / CANVAS_H;
        let dst_row = y * CANVAS_W;
        let src_row = sy * sw;
        for x in 0..CANVAS_W {
            let sx = (x * sw) / CANVAS_W;
            out[dst_row + x] = img.pixels[src_row + sx];
        }
    }
    Ok(out)
}

// ============================================================================
// Lossless `.ink.json` Project Serializer & Parser (zero external deps)
// ============================================================================

fn escape_json_str(s: &str) -> String {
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

fn encode_rle_str(pixels: &[u32]) -> String {
    let runs = rle_encode(pixels);
    let mut out = String::with_capacity(runs.len() * 12);
    for (i, &(cnt, px)) in runs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{cnt}:{px:08X}"));
    }
    out
}

fn decode_rle_str(s: &str) -> Result<Vec<u32>, String> {
    if s.is_empty() {
        return Ok(alloc::vec![0u32; CANVAS_LEN]);
    }
    let mut runs = Vec::new();
    for tok in s.split(',') {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        let (cnt_s, hex_s) = tok
            .split_once(':')
            .ok_or_else(|| String::from("Invalid RLE token in .ink.json"))?;
        let cnt = cnt_s
            .parse::<u32>()
            .map_err(|_| String::from("Invalid RLE count in .ink.json"))?;
        let px = u32::from_str_radix(hex_s, 16)
            .map_err(|_| String::from("Invalid RLE pixel hex in .ink.json"))?;
        runs.push((cnt, px));
    }
    Ok(rle_decode(&runs, CANVAS_LEN))
}

pub fn serialize_ink_json(snap: &InkProjectSnapshot) -> String {
    let mut out = String::with_capacity(32 * 1024);
    out.push_str("{\n");
    out.push_str("  \"format\": \"inkstudio-v1\",\n");
    out.push_str(&format!("  \"title\": \"{}\",\n", escape_json_str(&snap.title)));
    out.push_str(&format!("  \"width\": {},\n", CANVAS_W));
    out.push_str(&format!("  \"height\": {},\n", CANVAS_H));
    out.push_str(&format!("  \"panel_preset\": \"{}\",\n", snap.panel_preset.id_str()));
    out.push_str(&format!("  \"active_layer\": {},\n", snap.active_layer));
    out.push_str(&format!("  \"brush\": \"{}\",\n", snap.brush.id_str()));
    out.push_str(&format!("  \"brush_size\": {},\n", snap.brush_size));
    out.push_str(&format!("  \"brush_opacity\": {},\n", snap.brush_opacity));
    out.push_str(&format!("  \"stabilizer\": {},\n", snap.stabilizer));
    out.push_str(&format!("  \"symmetry\": \"{}\",\n", snap.symmetry.id_str()));
    out.push_str(&format!("  \"fg_color\": \"{:08X}\",\n", snap.fg_color));
    out.push_str(&format!("  \"bg_color\": \"{:08X}\",\n", snap.bg_color));
    out.push_str(&format!(
        "  \"flipped_h\": {},\n",
        if snap.flipped_h { "true" } else { "false" }
    ));
    out.push_str("  \"layers\": [\n");
    for (i, layer) in snap.layers.iter().enumerate() {
        let rle = encode_rle_str(&layer.pixels);
        out.push_str("    {\n");
        out.push_str(&format!("      \"name\": \"{}\",\n", escape_json_str(&layer.name)));
        out.push_str(&format!(
            "      \"visible\": {},\n",
            if layer.visible { "true" } else { "false" }
        ));
        out.push_str(&format!("      \"opacity\": {},\n", layer.opacity));
        out.push_str(&format!("      \"blend\": \"{}\",\n", layer.blend.id_str()));
        out.push_str(&format!("      \"rle\": \"{}\"\n", rle));
        if i + 1 < LAYER_COUNT {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n}\n");
    out
}

fn find_json_field<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = src.find(&needle)?;
    let rest = &src[pos + needle.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn parse_json_string_at(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if !s.starts_with('"') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 1usize;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                other => out.push(other as char),
            }
            i += 1;
        } else if b == b'"' {
            return Some((out, &s[i + 1..]));
        } else {
            // Decode UTF-8 char cleanly
            let rest = &s[i..];
            let ch = rest.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn parse_json_str_field(src: &str, key: &str) -> Option<String> {
    let v = find_json_field(src, key)?;
    parse_json_string_at(v).map(|(s, _)| s)
}

fn parse_json_u32_field(src: &str, key: &str) -> Option<u32> {
    let v = find_json_field(src, key)?;
    let end = v
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(v.len());
    v[..end].parse::<u32>().ok()
}

fn parse_json_bool_field(src: &str, key: &str) -> Option<bool> {
    let v = find_json_field(src, key)?;
    if v.starts_with("true") {
        Some(true)
    } else if v.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

pub fn parse_ink_json(raw: &str) -> Result<InkProjectSnapshot, String> {
    let fmt = parse_json_str_field(raw, "format")
        .ok_or_else(|| String::from("Missing format field in .ink.json"))?;
    if fmt != "inkstudio-v1" {
        return Err(format!("Unsupported .ink.json format: {fmt}"));
    }

    let title = parse_json_str_field(raw, "title").unwrap_or_else(|| String::from("Untitled"));
    let panel_preset = parse_json_str_field(raw, "panel_preset")
        .and_then(|s| PanelPreset::from_id_str(&s))
        .unwrap_or(PanelPreset::Action3Panel);
    let active_layer = parse_json_u32_field(raw, "active_layer")
        .map(|v| (v as usize).min(LAYER_COUNT - 1))
        .unwrap_or(3);
    let brush = parse_json_str_field(raw, "brush")
        .and_then(|s| BrushKind::from_id_str(&s))
        .unwrap_or(BrushKind::GPen);
    let brush_size = parse_json_u32_field(raw, "brush_size")
        .map(|v| v.clamp(1, 24) as u8)
        .unwrap_or(4);
    let brush_opacity = parse_json_u32_field(raw, "brush_opacity")
        .map(|v| v.clamp(15, 100) as u8)
        .unwrap_or(100);
    let stabilizer = parse_json_u32_field(raw, "stabilizer")
        .map(|v| v.min(5) as u8)
        .unwrap_or(2);
    let symmetry = parse_json_str_field(raw, "symmetry")
        .and_then(|s| SymmetryMode::from_id_str(&s))
        .unwrap_or(SymmetryMode::Off);
    let fg_color = parse_json_str_field(raw, "fg_color")
        .and_then(|s| u32::from_str_radix(s.trim(), 16).ok())
        .unwrap_or(0xFF14_151C);
    let bg_color = parse_json_str_field(raw, "bg_color")
        .and_then(|s| u32::from_str_radix(s.trim(), 16).ok())
        .unwrap_or(0xFFFC_F9F2);
    let flipped_h = parse_json_bool_field(raw, "flipped_h").unwrap_or(false);

    let layers_pos = raw
        .find("\"layers\"")
        .ok_or_else(|| String::from("Missing layers array in .ink.json"))?;
    let mut cursor = &raw[layers_pos..];
    let mut parsed_layers: Vec<Layer> = Vec::with_capacity(LAYER_COUNT);

    for idx in 0..LAYER_COUNT {
        let obj_start = cursor
            .find('{')
            .ok_or_else(|| format!("Missing layer {idx} object in .ink.json"))?;
        let obj_rest = &cursor[obj_start..];
        let obj_end = obj_rest
            .find('}')
            .ok_or_else(|| format!("Unterminated layer {idx} object in .ink.json"))?;
        let obj = &obj_rest[..=obj_end];
        cursor = &obj_rest[obj_end + 1..];

        let name = parse_json_str_field(obj, "name").unwrap_or_else(|| format!("Layer {}", idx + 1));
        let visible = parse_json_bool_field(obj, "visible").unwrap_or(true);
        let opacity = parse_json_u32_field(obj, "opacity")
            .map(|v| v.clamp(25, 100) as u8)
            .unwrap_or(100);
        let blend = parse_json_str_field(obj, "blend")
            .and_then(|s| BlendMode::from_id_str(&s))
            .unwrap_or(BlendMode::Normal);
        let rle_str = parse_json_str_field(obj, "rle").unwrap_or_default();
        let pixels = decode_rle_str(&rle_str)?;
        parsed_layers.push(Layer {
            name,
            visible,
            opacity,
            blend,
            pixels,
        });
    }

    let layers: [Layer; LAYER_COUNT] = parsed_layers
        .try_into()
        .map_err(|_| String::from("Expected 4 layers in .ink.json"))?;

    Ok(InkProjectSnapshot {
        title,
        panel_preset,
        active_layer,
        brush,
        brush_size,
        brush_opacity,
        stabilizer,
        symmetry,
        fg_color,
        bg_color,
        flipped_h,
        layers,
    })
}
