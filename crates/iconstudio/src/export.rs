//! Real industry multi-resolution binary exporters & lossless `.icon.json` codec:
//! - Windows `.ico` (`ICONDIR` + 5 `ICONDIRENTRY` embedded PNG frames: 16/24/32/48/256)
//! - macOS `.icns` (big-endian `icns` + `icp4`/`icp5`/`icp6`/`ic07`/`ic08` PNG chunks)
//! - Scalable SVG 1.1 (`icon.svg` with vector mask/gradient/badge + RLE pixel layer)
//! - High-Res PNG (`icon_256.png`) & 7-size multi-resolution PNG pack
//! - Lossless `.icon.json` project serialization & deserialization (zero-dep, stack-safe)

use alloc::{format, string::String, vec::Vec};
use studio_io::{encode_png, RgbaImage};

use crate::model::{
    rgb_components, BgPreset, Canvas64, MaskShape, CANVAS_PIXELS, CANVAS_SIZE, ICNS_SPECS,
    ICO_SIZES, PALETTE_COUNT, PREVIEW_SIZES,
};
use crate::render_icon::{render_icon_at_size, RenderStyle};

// ============================================================================
// 1. Windows Multi-Resolution `.ico` (Vista+ Embedded PNG Frames)
// ============================================================================

/// Encode a standards-compliant Windows `.ico` / `favicon.ico` containing 5 embedded
/// 32-bit RGBA PNG frames: `16x16`, `24x24`, `32x32`, `48x48`, and `256x256`.
pub fn encode_ico(canvas: &Canvas64, style: &RenderStyle) -> Vec<u8> {
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(ICO_SIZES.len());
    let mut total_payload = 0usize;
    for &sz in &ICO_SIZES {
        let img = render_icon_at_size(canvas, style, sz);
        let png = encode_png(&img);
        total_payload += png.len();
        frames.push((sz, png));
    }

    let count = frames.len() as u16;
    let header_len = 6usize + (frames.len() * 16);
    let mut out = Vec::with_capacity(header_len + total_payload);

    // ICONDIR (6 bytes, little-endian)
    out.extend_from_slice(&0u16.to_le_bytes()); // idReserved = 0
    out.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (ICO)
    out.extend_from_slice(&count.to_le_bytes()); // idCount = 5

    // ICONDIRENTRY array (16 bytes each)
    let mut offset = header_len as u32;
    for (sz, png) in &frames {
        let b_dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(b_dim); // bWidth (0 means 256)
        out.push(b_dim); // bHeight (0 means 256)
        out.push(0); // bColorCount (0 = >=256 colors / truecolor PNG)
        out.push(0); // bReserved
        out.extend_from_slice(&1u16.to_le_bytes()); // wPlanes = 1
        out.extend_from_slice(&32u16.to_le_bytes()); // wBitCount = 32 bpp
        out.extend_from_slice(&(png.len() as u32).to_le_bytes()); // dwBytesInRes
        out.extend_from_slice(&offset.to_le_bytes()); // dwImageOffset
        offset = offset.saturating_add(png.len() as u32);
    }

    // Embedded PNG payloads
    for (_, png) in frames {
        out.extend_from_slice(&png);
    }
    out
}

/// Parsed `.ico` directory entry summary `(width, height, byte_len, offset)`.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcoEntryInfo {
    pub width: u32,
    pub height: u32,
    pub bpp: u16,
    pub size: usize,
    pub offset: usize,
}

/// Validate and parse a binary `.ico` directory header & entries.
#[cfg(test)]
pub fn parse_ico_directory(raw: &[u8]) -> Result<Vec<IcoEntryInfo>, String> {
    if raw.len() < 22 {
        return Err(String::from("ICO truncated"));
    }
    let reserved = u16::from_le_bytes([raw[0], raw[1]]);
    let typ = u16::from_le_bytes([raw[2], raw[3]]);
    let count = u16::from_le_bytes([raw[4], raw[5]]) as usize;
    if reserved != 0 || typ != 1 || count == 0 {
        return Err(format!("Bad ICO header ({reserved}, {typ}, {count})"));
    }
    if raw.len() < 6 + count * 16 {
        return Err(String::from("ICO directory truncated"));
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if raw[base] == 0 { 256 } else { raw[base] as u32 };
        let h = if raw[base + 1] == 0 { 256 } else { raw[base + 1] as u32 };
        let bpp = u16::from_le_bytes([raw[base + 6], raw[base + 7]]);
        let size = u32::from_le_bytes([raw[base + 8], raw[base + 9], raw[base + 10], raw[base + 11]]) as usize;
        let offset = u32::from_le_bytes([raw[base + 12], raw[base + 13], raw[base + 14], raw[base + 15]]) as usize;
        if offset + size > raw.len() || size < 16 {
            return Err(format!("Bad ICO entry {i} bounds"));
        }
        entries.push(IcoEntryInfo {
            width: w,
            height: h,
            bpp,
            size,
            offset,
        });
    }
    Ok(entries)
}

// ============================================================================
// 2. macOS Multi-Resolution `.icns` (Big-Endian Container)
// ============================================================================

/// Encode a standards-compliant macOS `.icns` container with 5 big-endian PNG chunks:
/// `icp4` (16), `icp5` (32), `icp6` (64), `ic07` (128), and `ic08` (256).
pub fn encode_icns(canvas: &Canvas64, style: &RenderStyle) -> Vec<u8> {
    let mut chunks: Vec<(&[u8; 4], Vec<u8>)> = Vec::with_capacity(ICNS_SPECS.len());
    let mut total_len = 8usize;
    for &(tag, sz) in &ICNS_SPECS {
        let img = render_icon_at_size(canvas, style, sz);
        let png = encode_png(&img);
        total_len += 8 + png.len();
        chunks.push((tag, png));
    }

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(total_len as u32).to_be_bytes());
    for (tag, png) in chunks {
        let chunk_len = (8 + png.len()) as u32;
        out.extend_from_slice(tag);
        out.extend_from_slice(&chunk_len.to_be_bytes());
        out.extend_from_slice(&png);
    }
    out
}

/// Parsed `.icns` chunk summary `(tag, payload_offset, payload_len)`.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcnsChunkInfo {
    pub tag: [u8; 4],
    pub payload_offset: usize,
    pub payload_len: usize,
}

/// Validate and parse a big-endian `.icns` binary container.
#[cfg(test)]
pub fn parse_icns_container(raw: &[u8]) -> Result<Vec<IcnsChunkInfo>, String> {
    if raw.len() < 8 || &raw[0..4] != b"icns" {
        return Err(String::from("Invalid ICNS magic"));
    }
    let total_len = u32::from_be_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    if total_len != raw.len() {
        return Err(format!("ICNS length mismatch: header={total_len}, actual={}", raw.len()));
    }
    let mut pos = 8usize;
    let mut out = Vec::new();
    while pos + 8 <= raw.len() {
        let tag = [raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]];
        let clen = u32::from_be_bytes([raw[pos + 4], raw[pos + 5], raw[pos + 6], raw[pos + 7]]) as usize;
        if clen < 8 || pos + clen > raw.len() {
            return Err(String::from("ICNS chunk out of bounds"));
        }
        out.push(IcnsChunkInfo {
            tag,
            payload_offset: pos + 8,
            payload_len: clen - 8,
        });
        pos += clen;
    }
    if pos != raw.len() {
        return Err(String::from("ICNS trailing bytes"));
    }
    Ok(out)
}

// ============================================================================
// 3. High-Res PNG & 7-Size Multi-Resolution PNG Pack
// ============================================================================

pub fn encode_png_256(canvas: &Canvas64, style: &RenderStyle) -> Vec<u8> {
    let img = render_icon_at_size(canvas, style, 256);
    encode_png(&img)
}

pub fn encode_png_pack(canvas: &Canvas64, style: &RenderStyle) -> Vec<(u32, Vec<u8>)> {
    let mut pack = Vec::with_capacity(PREVIEW_SIZES.len());
    for &sz in &PREVIEW_SIZES {
        let img = render_icon_at_size(canvas, style, sz);
        pack.push((sz, encode_png(&img)));
    }
    pack
}

// ============================================================================
// 4. Clean Standards-Compliant SVG 1.1 Vector + RLE Pixel Export
// ============================================================================

fn hex_rgb(rgb: u32) -> String {
    let (r, g, b) = rgb_components(rgb);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn mask_svg_element(mask: MaskShape, attrs: &str) -> String {
    match mask {
        MaskShape::FreeModOsSquircle => format!(
            "<path d=\"M 32 2 C 53 2 62 11 62 32 C 62 53 53 62 32 62 C 11 62 2 53 2 32 C 2 11 11 2 32 2 Z\"{attrs}/>"
        ),
        MaskShape::MacOsSquircle => format!(
            "<path d=\"M 32 4 C 50 4 60 14 60 32 C 60 50 50 60 32 60 C 14 60 4 50 4 32 C 4 14 14 4 32 4 Z\"{attrs}/>"
        ),
        MaskShape::WindowsRounded => format!(
            "<rect x=\"2\" y=\"2\" width=\"60\" height=\"60\" rx=\"10\" ry=\"10\"{attrs}/>"
        ),
        MaskShape::Circle => format!("<circle cx=\"32\" cy=\"32\" r=\"30\"{attrs}/>"),
        MaskShape::RawSquare => format!("<rect x=\"0\" y=\"0\" width=\"64\" height=\"64\"{attrs}/>"),
    }
}

fn format_opacity_pct(alpha: u8) -> String {
    let pct = ((alpha as u32) * 100 + 127) / 255;
    if pct >= 100 {
        String::from("1")
    } else {
        format!("0.{pct:02}")
    }
}

/// Generate a clean SVG 1.1 document (`256x256` viewport over `64x64` coordinate space)
/// combining vector platform mask, vector backdrop gradient/shadow/border, run-length merged
/// crisp pixel artwork, and vector accent badge.
pub fn encode_svg(canvas: &Canvas64, style: &RenderStyle) -> String {
    let mut s = String::with_capacity(8192);
    let c1 = hex_rgb(style.bg_primary);
    let c2 = hex_rgb(style.bg_secondary);

    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 64 64\">\n");
    s.push_str("  <title>IconStudio Pro Export</title>\n");
    s.push_str("  <defs>\n");
    s.push_str("    <clipPath id=\"icon-mask\">\n      ");
    s.push_str(&mask_svg_element(style.mask, ""));
    s.push_str("\n    </clipPath>\n");

    match style.bg_preset {
        BgPreset::DiagonalGradient => {
            s.push_str("    <linearGradient id=\"bg-fill\" x1=\"0%\" y1=\"0%\" x2=\"100%\" y2=\"100%\">\n");
            s.push_str(&format!("      <stop offset=\"0%\" stop-color=\"{c1}\"/>\n"));
            s.push_str(&format!("      <stop offset=\"100%\" stop-color=\"{c2}\"/>\n"));
            s.push_str("    </linearGradient>\n");
        }
        BgPreset::RadialGlow => {
            s.push_str("    <radialGradient id=\"bg-fill\" cx=\"42%\" cy=\"34%\" r=\"72%\">\n");
            s.push_str(&format!("      <stop offset=\"0%\" stop-color=\"{c2}\"/>\n"));
            s.push_str(&format!("      <stop offset=\"100%\" stop-color=\"{c1}\"/>\n"));
            s.push_str("    </radialGradient>\n");
        }
        _ => {}
    }

    if style.badge_enabled {
        s.push_str("    <linearGradient id=\"badge-fill\" x1=\"0%\" y1=\"0%\" x2=\"0%\" y2=\"100%\">\n");
        s.push_str("      <stop offset=\"0%\" stop-color=\"#34D399\"/>\n");
        s.push_str("      <stop offset=\"100%\" stop-color=\"#059669\"/>\n");
        s.push_str("    </linearGradient>\n");
    }
    s.push_str("  </defs>\n");

    // 1. Optional Drop Shadow
    if style.shadow_enabled && style.mask != MaskShape::RawSquare {
        s.push_str("  <g id=\"shadow\" transform=\"translate(0, 2)\">\n    ");
        s.push_str(&mask_svg_element(style.mask, " fill=\"#050914\" fill-opacity=\"0.35\""));
        s.push_str("\n  </g>\n");
    }

    // 2. Platform-Masked Backdrop
    if style.bg_preset != BgPreset::Transparent {
        let fill_attr = match style.bg_preset {
            BgPreset::Solid => format!(" fill=\"{c1}\""),
            BgPreset::DiagonalGradient | BgPreset::RadialGlow => String::from(" fill=\"url(#bg-fill)\""),
            BgPreset::Transparent => String::new(),
        };
        s.push_str("  <g id=\"backdrop\">\n    ");
        s.push_str(&mask_svg_element(style.mask, &fill_attr));
        s.push_str("\n  </g>\n");
    }

    // 3. Artwork Layer (horizontal RLE-merged crisp pixels clipped to mask)
    s.push_str("  <g id=\"artwork\" clip-path=\"url(#icon-mask)\" shape-rendering=\"crispEdges\">\n");
    let w = CANVAS_SIZE as i32;
    for y in 0..w {
        let mut x = 0i32;
        while x < w {
            let px = canvas.get(x, y);
            let (r, g, b, a) = RgbaImage::unpack(px);
            if a == 0 {
                x += 1;
                continue;
            }
            let mut run = 1i32;
            while x + run < w && canvas.get(x + run, y) == px {
                run += 1;
            }
            if a == 255 {
                s.push_str(&format!(
                    "    <rect x=\"{x}\" y=\"{y}\" width=\"{run}\" height=\"1\" fill=\"#{r:02X}{g:02X}{b:02X}\"/>\n"
                ));
            } else {
                let op = format_opacity_pct(a);
                s.push_str(&format!(
                    "    <rect x=\"{x}\" y=\"{y}\" width=\"{run}\" height=\"1\" fill=\"#{r:02X}{g:02X}{b:02X}\" fill-opacity=\"{op}\"/>\n"
                ));
            }
            x += run;
        }
    }
    s.push_str("  </g>\n");

    // 4. Optional Inner Rim Border
    if style.border_enabled {
        s.push_str("  <g id=\"border\">\n    ");
        s.push_str(&mask_svg_element(
            style.mask,
            " fill=\"none\" stroke=\"#FFFFFF\" stroke-opacity=\"0.38\" stroke-width=\"1.5\"",
        ));
        s.push_str("\n  </g>\n");
    }

    // 5. Optional Vector Accent Badge
    if style.badge_enabled {
        s.push_str("  <g id=\"accent-badge\">\n");
        s.push_str("    <circle cx=\"49\" cy=\"15\" r=\"8\" fill=\"#FFFFFF\" fill-opacity=\"0.92\"/>\n");
        s.push_str("    <circle cx=\"49\" cy=\"15\" r=\"6\" fill=\"url(#badge-fill)\"/>\n");
        s.push_str("    <polygon points=\"49,12 52,15 49,18 46,15\" fill=\"#FEF08A\"/>\n");
        s.push_str("  </g>\n");
    }

    s.push_str("</svg>\n");
    s
}

// ============================================================================
// 5. Lossless `.icon.json` Project Serialization & Parser (Zero-Dep, Stack-Safe)
// ============================================================================

/// Data bundle persisted in `.icon.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectData {
    pub canvas: Canvas64,
    pub style: RenderStyle,
    pub grid_enabled: bool,
    pub sym_x: bool,
    pub sym_y: bool,
    pub fill_shapes: bool,
    pub brush_size: u32,
    pub swatch_idx: usize,
    pub theme_idx: usize,
}

/// Serialize the complete icon project losslessly as compact RFC-8259 JSON with RLE RGBA runs.
pub fn serialize_project_json(proj: &ProjectData) -> String {
    let mut s = String::with_capacity(8192);
    s.push_str("{\n");
    s.push_str("  \"format\": \"iconstudio-v1\",\n");
    s.push_str("  \"version\": 1,\n");
    s.push_str(&format!("  \"width\": {CANVAS_SIZE},\n"));
    s.push_str(&format!("  \"height\": {CANVAS_SIZE},\n"));
    s.push_str(&format!("  \"mask\": \"{}\",\n", proj.style.mask.id_str()));
    s.push_str(&format!("  \"bg_preset\": \"{}\",\n", proj.style.bg_preset.id_str()));
    s.push_str(&format!("  \"bg_primary\": \"{}\",\n", hex_rgb(proj.style.bg_primary)));
    s.push_str(&format!("  \"bg_secondary\": \"{}\",\n", hex_rgb(proj.style.bg_secondary)));
    s.push_str(&format!("  \"border\": {},\n", proj.style.border_enabled));
    s.push_str(&format!("  \"shadow\": {},\n", proj.style.shadow_enabled));
    s.push_str(&format!("  \"badge\": {},\n", proj.style.badge_enabled));
    s.push_str(&format!("  \"grid\": {},\n", proj.grid_enabled));
    s.push_str(&format!("  \"sym_x\": {},\n", proj.sym_x));
    s.push_str(&format!("  \"sym_y\": {},\n", proj.sym_y));
    s.push_str(&format!("  \"fill_shapes\": {},\n", proj.fill_shapes));
    s.push_str(&format!("  \"brush_size\": {},\n", proj.brush_size));
    s.push_str(&format!("  \"swatch_idx\": {},\n", proj.swatch_idx));
    s.push_str(&format!("  \"theme_idx\": {},\n", proj.theme_idx));
    s.push_str("  \"rle\": [\n");

    let px = &proj.canvas.pixels;
    let mut i = 0usize;
    let mut first = true;
    while i < px.len() {
        let val = px[i];
        let mut count = 1usize;
        while i + count < px.len() && px[i + count] == val {
            count += 1;
        }
        let (r, g, b, a) = RgbaImage::unpack(val);
        if !first {
            s.push_str(",\n");
        }
        first = false;
        s.push_str(&format!("    [{count}, \"{r:02X}{g:02X}{b:02X}{a:02X}\"]"));
        i += count;
    }
    s.push_str("\n  ]\n}\n");
    s
}

// Lightweight exact JSON field readers for `.icon.json`
fn find_key_value_slice<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn read_json_string(json: &str, key: &str) -> Option<String> {
    let v = find_key_value_slice(json, key)?;
    if !v.starts_with('"') {
        return None;
    }
    let inner = &v[1..];
    let end = inner.find('"')?;
    Some(String::from(&inner[..end]))
}

fn read_json_bool(json: &str, key: &str) -> Option<bool> {
    let v = find_key_value_slice(json, key)?;
    if v.starts_with("true") {
        Some(true)
    } else if v.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn read_json_u32(json: &str, key: &str) -> Option<u32> {
    let v = find_key_value_slice(json, key)?;
    let digits_len = v.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    v[..digits_len].parse::<u32>().ok()
}

fn parse_hex_rgb(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn parse_hex_rgba(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
    Some(RgbaImage::pack(r, g, b, a))
}

/// Deserialize a lossless `.icon.json` project string back into `ProjectData`.
pub fn deserialize_project_json(json: &str) -> Result<ProjectData, String> {
    let fmt = read_json_string(json, "format")
        .ok_or_else(|| String::from("Missing 'format' field"))?;
    if fmt != "iconstudio-v1" {
        return Err(format!("Unsupported project format: {fmt}"));
    }
    let w = read_json_u32(json, "width").unwrap_or(CANVAS_SIZE);
    let h = read_json_u32(json, "height").unwrap_or(CANVAS_SIZE);
    if w != CANVAS_SIZE || h != CANVAS_SIZE {
        return Err(format!("Unsupported icon canvas {w}x{h} (expected 64x64)"));
    }

    let mask = read_json_string(json, "mask")
        .and_then(|s| MaskShape::from_id_str(&s))
        .unwrap_or(MaskShape::FreeModOsSquircle);
    let bg_preset = read_json_string(json, "bg_preset")
        .and_then(|s| BgPreset::from_id_str(&s))
        .unwrap_or(BgPreset::DiagonalGradient);
    let bg_primary = read_json_string(json, "bg_primary")
        .and_then(|s| parse_hex_rgb(&s))
        .unwrap_or(0x312E81);
    let bg_secondary = read_json_string(json, "bg_secondary")
        .and_then(|s| parse_hex_rgb(&s))
        .unwrap_or(0x0EA5E9);

    let style = RenderStyle {
        mask,
        bg_preset,
        bg_primary,
        bg_secondary,
        border_enabled: read_json_bool(json, "border").unwrap_or(true),
        shadow_enabled: read_json_bool(json, "shadow").unwrap_or(true),
        badge_enabled: read_json_bool(json, "badge").unwrap_or(true),
    };

    let rle_slice = find_key_value_slice(json, "rle")
        .ok_or_else(|| String::from("Missing 'rle' pixel array"))?;
    if !rle_slice.starts_with('[') {
        return Err(String::from("Invalid 'rle' array start"));
    }

    let mut pixels = Vec::with_capacity(CANVAS_PIXELS);
    let bytes = rle_slice.as_bytes();
    let mut pos = 1usize; // skip outer '['
    while pos < bytes.len() {
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\n' | b'\r' | b'\t' | b',') {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] == b']' {
            break;
        }
        if bytes[pos] != b'[' {
            return Err(String::from("Malformed RLE tuple in .icon.json"));
        }
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let num_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        let count_str = core::str::from_utf8(&bytes[num_start..pos])
            .map_err(|_| String::from("Invalid RLE count"))?;
        let count = count_str
            .parse::<usize>()
            .map_err(|_| String::from("Bad RLE count integer"))?;
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t' | b',') {
            pos += 1;
        }
        if pos >= bytes.len() || bytes[pos] != b'"' {
            return Err(String::from("Expected quoted RGBA hex in RLE tuple"));
        }
        pos += 1;
        let hex_start = pos;
        while pos < bytes.len() && bytes[pos] != b'"' {
            pos += 1;
        }
        let hex_str = core::str::from_utf8(&bytes[hex_start..pos])
            .map_err(|_| String::from("Invalid UTF-8 in RGBA hex"))?;
        let rgba = parse_hex_rgba(hex_str)
            .ok_or_else(|| format!("Invalid RGBA hex '{hex_str}'"))?;
        pos += 1; // skip closing '"'
        while pos < bytes.len() && bytes[pos] != b']' {
            pos += 1;
        }
        if pos < bytes.len() && bytes[pos] == b']' {
            pos += 1;
        }
        if pixels.len().saturating_add(count) > CANVAS_PIXELS {
            return Err(String::from("RLE pixel count exceeds 64x64"));
        }
        for _ in 0..count {
            pixels.push(rgba);
        }
    }

    if pixels.len() != CANVAS_PIXELS {
        return Err(format!(
            "RLE decoded {} pixels, expected {CANVAS_PIXELS}",
            pixels.len()
        ));
    }

    let brush_size = match read_json_u32(json, "brush_size").unwrap_or(2) {
        1 => 1,
        4 => 4,
        _ => 2,
    };

    Ok(ProjectData {
        canvas: Canvas64 { pixels },
        style,
        grid_enabled: read_json_bool(json, "grid").unwrap_or(true),
        sym_x: read_json_bool(json, "sym_x").unwrap_or(false),
        sym_y: read_json_bool(json, "sym_y").unwrap_or(false),
        fill_shapes: read_json_bool(json, "fill_shapes").unwrap_or(true),
        brush_size,
        swatch_idx: (read_json_u32(json, "swatch_idx").unwrap_or(0) as usize) % PALETTE_COUNT,
        theme_idx: (read_json_u32(json, "theme_idx").unwrap_or(0) as usize) % 6,
    })
}

/// Derive a sibling export path from the user's base path (e.g. `/home/icon.icon.json` -> `/home/app.ico`).
pub fn derive_export_path(base_path: &str, suffix_filename: &str) -> String {
    let trimmed = base_path.trim();
    if let Some(dir) = studio_io::parent_dir(trimmed) {
        if dir == "/" {
            format!("/{suffix_filename}")
        } else {
            format!("{dir}/{suffix_filename}")
        }
    } else {
        format!("/home/{suffix_filename}")
    }
}


