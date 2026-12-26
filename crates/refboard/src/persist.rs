//! RefBoard — `.refboard.json` save/load serializer & parser (zero external deps,
//! `no_std + alloc`, pure integer) and flattened moodboard PNG renderer.

use alloc::{format, string::String, vec::Vec};
use studio_io::{decode_image, encode_png, FsBackend, RgbaImage};

use crate::model::{
    argb_to_grayscale, default_fallback_palette, draw_bitmap_text, parse_hex_rgb,
    sample_card_image_pixel, xrgb_to_grayscale, CardKind, NoteTone, RefCard, StudyPreset,
    SwatchColor, CARD_HEADER_H, MAX_CARD_SCALE, MIN_CARD_SCALE, PALETTE_SLOTS, ZOOM_STEPS,
};
use crate::studies::{fit_imported_image, generate_study};

// ============================================================================
// Flattened Moodboard PNG Renderer (pure integer, stack-safe via studio-io)
// ============================================================================

const MAX_EXPORT_W: i32 = 960;
const MAX_EXPORT_H: i32 = 680;
const EXPORT_PAD: i32 = 24;
const EXPORT_PALETTE_STRIP_H: i32 = 44;

fn fill_solid(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, argb: u32) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width as i32);
    let y1 = (y + h).min(img.height as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            img.set(px as u32, py as u32, argb);
        }
    }
}

fn draw_outline(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, argb: u32) {
    fill_solid(img, x, y, w, 1, argb);
    fill_solid(img, x, y + h - 1, w, 1, argb);
    fill_solid(img, x, y, 1, h, argb);
    fill_solid(img, x + w - 1, y, 1, h, argb);
}

#[inline]
const fn rgb_argb(rgb: u32) -> u32 {
    0xFF00_0000 | (rgb & 0x00FF_FFFF)
}

/// Render all board cards (in Z-order, respecting scale, flip H/V, per-card & global
/// grayscale, sticky notes) plus the 8-color board palette bar into a crisp `RgbaImage`.
pub fn render_flattened_moodboard(
    cards: &[RefCard],
    images: &[RgbaImage],
    palette: &[SwatchColor; PALETTE_SLOTS],
    global_grayscale: bool,
) -> RgbaImage {
    // Compute world bounding box of all cards
    let (min_x, min_y, max_x, max_y) = if cards.is_empty() {
        (0, 0, 480, 280)
    } else {
        let mut x0 = i32::MAX;
        let mut y0 = i32::MAX;
        let mut x1 = i32::MIN;
        let mut y1 = i32::MIN;
        for c in cards {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x + c.world_w());
            y1 = y1.max(c.y + c.world_total_h());
        }
        (x0, y0, x1, y1)
    };

    let content_w = (max_x - min_x).max(280);
    let content_h = (max_y - min_y).max(180);

    // Pure-integer uniform fit scale (percent) so output stays <= MAX_EXPORT_W x MAX_EXPORT_H
    let max_body_w = MAX_EXPORT_W - EXPORT_PAD * 2;
    let max_body_h = MAX_EXPORT_H - EXPORT_PAD * 2 - EXPORT_PALETTE_STRIP_H;
    let scale_w = if content_w > max_body_w {
        (max_body_w * 100) / content_w
    } else {
        100
    };
    let scale_h = if content_h > max_body_h {
        (max_body_h * 100) / content_h
    } else {
        100
    };
    let scale = scale_w.min(scale_h).clamp(25, 100);

    let out_body_w = ((content_w * scale + 50) / 100).max(320);
    let out_body_h = ((content_h * scale + 50) / 100).max(200);
    let out_w = (out_body_w + EXPORT_PAD * 2).min(MAX_EXPORT_W) as u32;
    let out_h = (out_body_h + EXPORT_PAD * 2 + EXPORT_PALETTE_STRIP_H).min(MAX_EXPORT_H) as u32;

    let bg = RgbaImage::pack(23, 24, 28, 255);
    let mut img = RgbaImage::new(out_w, out_h, bg).unwrap();

    // Subtle dark artist grid dots
    let dot_col = RgbaImage::pack(40, 43, 52, 255);
    let mut gy = 16u32;
    while gy < out_h.saturating_sub(EXPORT_PALETTE_STRIP_H as u32) {
        let mut gx = 16u32;
        while gx < out_w {
            img.set(gx, gy, dot_col);
            gx += 24;
        }
        gy += 24;
    }

    // Sort card indices by ascending z_order
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by_key(|&i| (cards[i].z_order, cards[i].id));

    for idx in order {
        let card = &cards[idx];
        let sx = EXPORT_PAD + ((card.x - min_x) * scale) / 100;
        let sy = EXPORT_PAD + ((card.y - min_y) * scale) / 100;
        let sw = ((card.world_w() * scale + 50) / 100).max(24);
        let sh_head = ((CARD_HEADER_H * scale + 50) / 100).max(12);
        let sh_body = ((card.world_body_h() * scale + 50) / 100).max(20);
        let sh_total = sh_head + sh_body;
        let use_gray = global_grayscale || card.grayscale;

        // Soft drop shadow
        fill_solid(&mut img, sx + 3, sy + 3, sw, sh_total, RgbaImage::pack(10, 11, 14, 255));

        match &card.kind {
            CardKind::Study { image_id, .. } | CardKind::Image { image_id, .. } => {
                // Header strip
                fill_solid(&mut img, sx, sy, sw, sh_head, RgbaImage::pack(34, 37, 46, 255));
                draw_bitmap_text(
                    &mut img,
                    sx + 4,
                    sy + (sh_head - 7).max(2) / 2,
                    &card.title,
                    RgbaImage::pack(224, 229, 240, 255),
                    sx + sw - 4,
                );
                // Image body
                if let Some(src) = images.get(*image_id) {
                    for by in 0..sh_body {
                        let py = sy + sh_head + by;
                        if py < 0 || py >= out_h as i32 {
                            continue;
                        }
                        for bx in 0..sw {
                            let px = sx + bx;
                            if px < 0 || px >= out_w as i32 {
                                continue;
                            }
                            let col = sample_card_image_pixel(
                                src,
                                bx,
                                by,
                                sw,
                                sh_body,
                                card.flip_h,
                                card.flip_v,
                                use_gray,
                            );
                            img.set(px as u32, py as u32, col);
                        }
                    }
                }
                draw_outline(&mut img, sx, sy, sw, sh_total, RgbaImage::pack(66, 72, 88, 255));
            }
            CardKind::StickyNote { text, tone } => {
                let (mut body_rgb, mut head_rgb, mut fold_rgb, ink_rgb) = tone.colors();
                if use_gray {
                    body_rgb = xrgb_to_grayscale(body_rgb);
                    head_rgb = xrgb_to_grayscale(head_rgb);
                    fold_rgb = xrgb_to_grayscale(fold_rgb);
                }
                fill_solid(&mut img, sx, sy, sw, sh_head, rgb_argb(head_rgb));
                fill_solid(&mut img, sx, sy + sh_head, sw, sh_body, rgb_argb(body_rgb));
                // Folded bottom-right corner accent
                fill_solid(&mut img, sx + sw - 12, sy + sh_total - 12, 12, 12, rgb_argb(fold_rgb));

                let ink = rgb_argb(ink_rgb);
                draw_bitmap_text(
                    &mut img,
                    sx + 5,
                    sy + (sh_head - 7).max(2) / 2,
                    &card.title,
                    ink,
                    sx + sw - 5,
                );

                // Simple word-wrap into 5x7 lines inside sticky note body
                let max_chars = ((sw - 12) / 6).max(6) as usize;
                let mut line_y = sy + sh_head + 8;
                let mut cur = String::new();
                for word in text.split_whitespace() {
                    if cur.is_empty() {
                        cur.push_str(word);
                    } else if cur.len() + 1 + word.len() <= max_chars {
                        cur.push(' ');
                        cur.push_str(word);
                    } else {
                        if line_y + 8 < sy + sh_total - 4 {
                            draw_bitmap_text(&mut img, sx + 6, line_y, &cur, ink, sx + sw - 6);
                        }
                        line_y += 11;
                        cur.clear();
                        cur.push_str(word);
                    }
                }
                if !cur.is_empty() && line_y + 8 < sy + sh_total - 4 {
                    draw_bitmap_text(&mut img, sx + 6, line_y, &cur, ink, sx + sw - 6);
                }
                draw_outline(&mut img, sx, sy, sw, sh_total, rgb_argb(fold_rgb));
            }
        }
    }

    // Bottom 8-color board palette bar embedded cleanly into exported moodboard PNG
    let strip_y = (out_h as i32) - EXPORT_PALETTE_STRIP_H;
    fill_solid(&mut img, 0, strip_y, out_w as i32, EXPORT_PALETTE_STRIP_H, RgbaImage::pack(18, 19, 24, 255));
    fill_solid(&mut img, 0, strip_y, out_w as i32, 1, RgbaImage::pack(54, 58, 70, 255));
    let slot_w = ((out_w as i32) - 16) / (PALETTE_SLOTS as i32);
    for (i, sw_col) in palette.iter().enumerate() {
        let sx = 8 + (i as i32) * slot_w;
        let w_inner = (slot_w - 4).max(16);
        let col_argb = if global_grayscale {
            argb_to_grayscale(sw_col.to_argb())
        } else {
            sw_col.to_argb()
        };
        fill_solid(&mut img, sx, strip_y + 6, w_inner, 20, col_argb);
        draw_outline(&mut img, sx, strip_y + 6, w_inner, 20, RgbaImage::pack(68, 72, 86, 255));
        let hex = sw_col.hex_upper();
        draw_bitmap_text(
            &mut img,
            sx + 2,
            strip_y + 30,
            &hex,
            RgbaImage::pack(198, 204, 218, 255),
            sx + w_inner,
        );
    }

    img
}

/// Encode the flattened moodboard directly to a standards-compliant RGBA PNG byte buffer.
pub fn encode_flattened_moodboard_png(
    cards: &[RefCard],
    images: &[RgbaImage],
    palette: &[SwatchColor; PALETTE_SLOTS],
    global_grayscale: bool,
) -> Vec<u8> {
    let img = render_flattened_moodboard(cards, images, palette, global_grayscale);
    encode_png(&img)
}

// ============================================================================
// `.refboard.json` Serializer
// ============================================================================

fn escape_json_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn serialize_board_json(
    board_title: &str,
    cam_x: i32,
    cam_y: i32,
    zoom_pct: i32,
    global_grayscale: bool,
    palette: &[SwatchColor; PALETTE_SLOTS],
    cards: &[RefCard],
) -> String {
    let mut out = String::new();
    out.push_str("{\n  \"format\": \"refboard\",\n  \"version\": 1,\n");
    out.push_str("  \"board_title\": ");
    escape_json_str(board_title, &mut out);
    out.push_str(",\n");
    out.push_str(&format!("  \"cam_x\": {cam_x},\n"));
    out.push_str(&format!("  \"cam_y\": {cam_y},\n"));
    out.push_str(&format!("  \"zoom_pct\": {zoom_pct},\n"));
    out.push_str(&format!("  \"global_grayscale\": {global_grayscale},\n"));

    out.push_str("  \"palette\": [");
    for (i, c) in palette.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        escape_json_str(&c.hex_upper(), &mut out);
    }
    out.push_str("],\n");

    out.push_str("  \"cards\": [\n");
    for (i, card) in cards.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", card.id));
        out.push_str("      \"title\": ");
        escape_json_str(&card.title, &mut out);
        out.push_str(",\n");
        out.push_str(&format!("      \"x\": {},\n", card.x));
        out.push_str(&format!("      \"y\": {},\n", card.y));
        out.push_str(&format!("      \"base_w\": {},\n", card.base_w));
        out.push_str(&format!("      \"base_h\": {},\n", card.base_h));
        out.push_str(&format!("      \"scale_pct\": {},\n", card.scale_pct));
        out.push_str(&format!("      \"flip_h\": {},\n", card.flip_h));
        out.push_str(&format!("      \"flip_v\": {},\n", card.flip_v));
        out.push_str(&format!("      \"grayscale\": {},\n", card.grayscale));
        out.push_str(&format!("      \"locked\": {},\n", card.locked));
        out.push_str(&format!("      \"z_order\": {},\n", card.z_order));
        match &card.kind {
            CardKind::Study { preset, .. } => {
                out.push_str("      \"kind\": \"study\",\n");
                out.push_str("      \"study_preset\": ");
                escape_json_str(preset.id_str(), &mut out);
                out.push('\n');
            }
            CardKind::Image { source_path, .. } => {
                out.push_str("      \"kind\": \"image\",\n");
                out.push_str("      \"source_path\": ");
                escape_json_str(source_path, &mut out);
                out.push('\n');
            }
            CardKind::StickyNote { text, tone } => {
                out.push_str("      \"kind\": \"note\",\n");
                out.push_str("      \"note_text\": ");
                escape_json_str(text, &mut out);
                out.push_str(",\n");
                out.push_str("      \"note_tone\": ");
                escape_json_str(tone.id_str(), &mut out);
                out.push('\n');
            }
        }
        out.push_str("    }");
        if i + 1 < cards.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

// ============================================================================
// Minimal Pure-Integer `no_std + alloc` JSON Parser for `.refboard.json`
// ============================================================================

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_obj(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Obj(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_i32(&self) -> Option<i32> {
        match self {
            JsonVal::Int(n) => Some((*n).clamp(i32::MIN as i64, i32::MAX as i64) as i32),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v.as_slice()),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\n' | b'\r' | b'\t' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: u32) -> Result<JsonVal, String> {
        if depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        match self.peek() {
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => self.expect_lit(b"true", JsonVal::Bool(true)),
            Some(b'f') => self.expect_lit(b"false", JsonVal::Bool(false)),
            Some(b'n') => self.expect_lit(b"null", JsonVal::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_int(),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("Invalid literal at byte {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("Invalid number at byte {start}"));
        }
        let num_str = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 number"))?;
        // Skip optional decimal fraction cleanly without float arithmetic
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let n = num_str
            .parse::<i64>()
            .map_err(|_| format!("Number out of range at byte {start}"))?;
        Ok(JsonVal::Int(n))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(format!("Expected '\"' at byte {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| String::from("Unterminated escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = self
                            .bytes
                            .get(self.pos..self.pos + 4)
                            .ok_or_else(|| String::from("Truncated \\u escape"))?;
                        self.pos += 4;
                        let hs = core::str::from_utf8(hex)
                            .map_err(|_| String::from("Invalid \\u hex"))?;
                        let code = u32::from_str_radix(hs, 16)
                            .map_err(|_| String::from("Invalid \\u code"))?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                // Consume UTF-8 scalar cleanly
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest
                    .chars()
                    .next()
                    .ok_or_else(|| String::from("Unterminated string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_arr(&mut self, depth: u32) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: u32) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut out = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(out));
        }
        loop {
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            out.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(out));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

pub struct LoadedBoard {
    pub board_title: String,
    pub cam_x: i32,
    pub cam_y: i32,
    pub zoom_pct: i32,
    pub global_grayscale: bool,
    pub palette: [SwatchColor; PALETTE_SLOTS],
    pub cards: Vec<RefCard>,
    pub images: Vec<RgbaImage>,
}

/// Deserialize a `.refboard.json` document and reconstruct its study / image / sticky-note cards.
pub fn deserialize_board_json(text: &str, fs: &dyn FsBackend) -> Result<LoadedBoard, String> {
    let mut parser = JsonParser::new(text);
    let root = parser.parse_val(0)?;
    if root.as_obj().is_none() {
        return Err(String::from("Root JSON must be an object"));
    }

    let board_title = root
        .get("board_title")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| String::from("RefBoard"));
    let cam_x = root.get("cam_x").and_then(|v| v.as_i32()).unwrap_or(334);
    let cam_y = root.get("cam_y").and_then(|v| v.as_i32()).unwrap_or(216);
    let raw_zoom = root.get("zoom_pct").and_then(|v| v.as_i32()).unwrap_or(100);
    let zoom_pct = ZOOM_STEPS
        .iter()
        .copied()
        .min_by_key(|&z| (z - raw_zoom).abs())
        .unwrap_or(100);
    let global_grayscale = root
        .get("global_grayscale")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut palette = default_fallback_palette();
    if let Some(arr) = root.get("palette").and_then(|v| v.as_arr()) {
        for (i, item) in arr.iter().take(PALETTE_SLOTS).enumerate() {
            if let Some(hex) = item.as_str() {
                if let Some((r, g, b)) = parse_hex_rgb(hex) {
                    palette[i] = SwatchColor::new(
                        r,
                        g,
                        b,
                        format!("Slot {} #{:02X}{:02X}{:02X}", i + 1, r, g, b),
                    );
                }
            }
        }
    }

    let mut cards = Vec::new();
    let mut images = Vec::new();
    let cards_arr = root
        .get("cards")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'cards' array in .refboard.json"))?;

    for (idx, item) in cards_arr.iter().take(48).enumerate() {
        let id = item
            .get("id")
            .and_then(|v| v.as_i32())
            .map(|n| n.max(1) as u32)
            .unwrap_or((idx + 1) as u32);
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("Card {}", idx + 1));
        let x = item.get("x").and_then(|v| v.as_i32()).unwrap_or(40 + (idx as i32) * 30);
        let y = item.get("y").and_then(|v| v.as_i32()).unwrap_or(40 + (idx as i32) * 24);
        let scale_pct = item
            .get("scale_pct")
            .and_then(|v| v.as_i32())
            .unwrap_or(100)
            .clamp(MIN_CARD_SCALE, MAX_CARD_SCALE);
        let flip_h = item.get("flip_h").and_then(|v| v.as_bool()).unwrap_or(false);
        let flip_v = item.get("flip_v").and_then(|v| v.as_bool()).unwrap_or(false);
        let grayscale = item.get("grayscale").and_then(|v| v.as_bool()).unwrap_or(false);
        let locked = item.get("locked").and_then(|v| v.as_bool()).unwrap_or(false);
        let z_order = item
            .get("z_order")
            .and_then(|v| v.as_i32())
            .map(|n| n.max(0) as u32)
            .unwrap_or((idx + 1) as u32);
        let kind_str = item.get("kind").and_then(|v| v.as_str()).unwrap_or("note");

        let (kind, default_w, default_h) = match kind_str {
            "study" => {
                let preset = item
                    .get("study_preset")
                    .and_then(|v| v.as_str())
                    .and_then(StudyPreset::from_id_str)
                    .unwrap_or(StudyPreset::RimLightingSphere);
                let img = generate_study(preset);
                let (w, h) = (img.width as i32, img.height as i32);
                let image_id = images.len();
                images.push(img);
                (CardKind::Study { preset, image_id }, w, h)
            }
            "image" => {
                let source_path = item
                    .get("source_path")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let img = if !source_path.is_empty() {
                    fs.read_file(&source_path, 4 * 1024 * 1024)
                        .ok()
                        .and_then(|bytes| decode_image(&bytes).ok())
                        .map(|raw| fit_imported_image(&raw, 220))
                        .unwrap_or_else(|| generate_study(StudyPreset::ValueScaleSteps))
                } else {
                    generate_study(StudyPreset::ValueScaleSteps)
                };
                let (w, h) = (img.width as i32, img.height as i32);
                let image_id = images.len();
                images.push(img);
                (CardKind::Image { source_path, image_id }, w, h)
            }
            _ => {
                let text = item
                    .get("note_text")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let tone = item
                    .get("note_tone")
                    .and_then(|v| v.as_str())
                    .map(NoteTone::from_id_str)
                    .unwrap_or(NoteTone::Amber);
                (CardKind::StickyNote { text, tone }, 178, 118)
            }
        };

        let base_w = item
            .get("base_w")
            .and_then(|v| v.as_i32())
            .unwrap_or(default_w)
            .clamp(60, 400);
        let base_h = item
            .get("base_h")
            .and_then(|v| v.as_i32())
            .unwrap_or(default_h)
            .clamp(48, 400);

        cards.push(RefCard {
            id,
            title,
            kind,
            x,
            y,
            base_w,
            base_h,
            scale_pct,
            flip_h,
            flip_v,
            grayscale,
            locked,
            z_order,
        });
    }

    Ok(LoadedBoard {
        board_title,
        cam_x,
        cam_y,
        zoom_pct,
        global_grayscale,
        palette,
        cards,
        images,
    })
}
