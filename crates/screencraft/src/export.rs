//! ScreenCraft — Industry-standard exporters & `.scraft.json` lossless project codec.
//! - Animated GIF89a (`/home/screencraft_demo.gif`)
//! - Current Frame PNG (`/home/screencraft_frame.png`)
//! - Horizontal PNG Filmstrip (`/home/screencraft_strip.png`)
//! - FFmpeg High-Quality MP4 Script (`/home/screencraft_mp4.sh`)
//! - `.scraft.json` project save & load round-trip (with compact base64 PNG for imported frames)
//!
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`), heap-only buffers.

use alloc::{format, string::String, vec::Vec};
use studio_io::{decode_image, encode_animated_gif, encode_png, FsBackend, RgbaImage};

use crate::compositor::{composite_frame, resize_bilinear};
use crate::model::{
    DemoFrame, FrameSource, PresentationStyle, SpeedMode, Wallpaper, CAPTURE_H, CAPTURE_W,
    MAX_FRAMES, OUT_H, OUT_W,
};
use crate::showcase::{render_showcase_capture, render_snapshot_capture};

pub const DEFAULT_GIF_PATH: &str = "/home/screencraft_demo.gif";
pub const DEFAULT_FRAME_PNG_PATH: &str = "/home/screencraft_frame.png";
pub const DEFAULT_STRIP_PNG_PATH: &str = "/home/screencraft_strip.png";
pub const DEFAULT_MP4_SCRIPT_PATH: &str = "/home/screencraft_mp4.sh";
pub const DEFAULT_PROJECT_PATH: &str = "/home/screencraft_demo.scraft.json";
pub const DEFAULT_IMPORT_PATH: &str = "/home/capture.png";

/// Parsed `.scraft.json` payload returned by `parse_project_json`.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    pub title: String,
    pub style: PresentationStyle,
    pub fps: u16,
    pub speed: SpeedMode,
    pub loop_playback: bool,
    pub trim_in: usize,
    pub trim_out: usize,
    pub current_frame: usize,
    pub frames: Vec<DemoFrame>,
}

/// Export all frames inside `[trim_in..=trim_out]` as an Animated GIF89a with full
/// Screen Studio backdrop, rounded window card, drop shadow, smooth interpolated zoom,
/// cursor arrow, click ripples, and Keystroke HUD pill.
pub fn export_animated_gif_bytes(
    frames: &[DemoFrame],
    trim_in: usize,
    trim_out: usize,
    style: PresentationStyle,
    fps: u16,
    speed: SpeedMode,
    loop_playback: bool,
) -> Result<(Vec<u8>, usize), String> {
    if frames.is_empty() {
        return Err(String::from("No frames to export"));
    }
    let start = trim_in.min(frames.len() - 1);
    let end = trim_out.clamp(start, frames.len() - 1);
    let delay_cs = speed.gif_delay_cs(fps);

    // Composite every trimmed frame; for `Wallpaper::None`, bake onto deep studio dark
    // because GIF89a doesn't carry alpha gradients cleanly.
    let gif_style = if style.wallpaper == Wallpaper::None {
        PresentationStyle {
            wallpaper: Wallpaper::SlateMinimal,
            ..style
        }
    } else {
        style
    };

    let mut rendered: Vec<RgbaImage> = Vec::with_capacity(end - start + 1);
    for idx in start..=end {
        let (img, _) = composite_frame(frames, idx, gif_style);
        rendered.push(img);
    }
    let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|im| (im, delay_cs)).collect();
    let bytes = encode_animated_gif(&refs, loop_playback);
    if bytes.is_empty() {
        return Err(String::from("GIF encoder returned empty buffer"));
    }
    Ok((bytes, rendered.len()))
}

/// Export the active frame as a standard 8-bit RGBA PNG (`OUT_W x OUT_H`).
pub fn export_frame_png_bytes(
    frames: &[DemoFrame],
    current_frame: usize,
    style: PresentationStyle,
) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err(String::from("No frames to export"));
    }
    let (img, _) = composite_frame(frames, current_frame, style);
    Ok(encode_png(&img))
}

/// Export all trimmed frames `[trim_in..=trim_out]` as a horizontal PNG Filmstrip
/// sized cleanly within `studio_io::MAX_IMAGE_DIM` (`<= 2048px`).
pub fn export_filmstrip_png_bytes(
    frames: &[DemoFrame],
    trim_in: usize,
    trim_out: usize,
    style: PresentationStyle,
) -> Result<(Vec<u8>, u32, u32, usize), String> {
    if frames.is_empty() {
        return Err(String::from("No frames to export"));
    }
    let start = trim_in.min(frames.len() - 1);
    let end = trim_out.clamp(start, frames.len() - 1);
    let count = end - start + 1;

    // Choose tile width so count * tile_w <= 2048 while preserving 16:10 aspect
    let tile_w = (2048u32 / (count as u32).max(1)).min(192).max(64);
    let tile_h = ((tile_w * OUT_H) / OUT_W).max(40);
    let strip_w = tile_w * (count as u32);
    let strip_h = tile_h;

    let mut strip = RgbaImage::new(strip_w, strip_h, RgbaImage::pack(10, 14, 24, 255))
        .ok_or_else(|| String::from("Failed to allocate filmstrip image"))?;

    for (slot, idx) in (start..=end).enumerate() {
        let (comp, _) = composite_frame(frames, idx, style);
        let thumb = resize_bilinear(&comp, tile_w, tile_h);
        let ox = (slot as u32) * tile_w;
        for y in 0..tile_h {
            for x in 0..tile_w {
                strip.set(ox + x, y, thumb.get(x, y));
            }
        }
    }

    Ok((encode_png(&strip), strip_w, strip_h, count))
}

/// Generate a high-quality FFmpeg MP4 transcoding script (`/home/screencraft_mp4.sh`).
pub fn generate_ffmpeg_mp4_script(
    title: &str,
    trim_in: usize,
    trim_out: usize,
    fps: u16,
    speed: SpeedMode,
) -> String {
    let count = trim_out.saturating_sub(trim_in) + 1;
    let (snum, sden) = speed.ratio();
    let eff_fps = ((fps as u32 * snum) / sden).max(4);
    let clean_title = title.replace('\'', "");
    format!(
        "#!/usr/bin/env sh\n\
         # ScreenCraft High-Quality MP4 Export Script\n\
         # Project : {clean_title}\n\
         # Frames  : F{}..F{} ({count} frames) @ {fps} FPS x {} (~{eff_fps} eff FPS)\n\
         # Source  : {DEFAULT_GIF_PATH} ({OUT_W}x{OUT_H} -> 1536x960 Lanczos)\n\
         set -eu\n\
         INPUT=\"${{1:-{DEFAULT_GIF_PATH}}}\"\n\
         OUTPUT=\"${{2:-/home/screencraft_demo.mp4}}\"\n\
         ffmpeg -y -i \"$INPUT\" \\\n\
           -vf \"fps={eff_fps},scale=1536:960:flags=lanczos,format=yuv420p\" \\\n\
           -c:v libx264 -preset slow -crf 18 -movflags +faststart \\\n\
           \"$OUTPUT\"\n\
         echo \"ScreenCraft MP4 ready: $OUTPUT\"\n",
        trim_in + 1,
        trim_out + 1,
        speed.label(),
    )
}

/// Import a PNG/BMP/PPM frame from `preferred_path` or scan `/home` for the first image file.
pub fn import_image_from_fs(
    fs: &dyn FsBackend,
    preferred_path: &str,
) -> Result<(RgbaImage, String), String> {
    if !preferred_path.trim().is_empty() {
        if let Ok(bytes) = fs.read_file(preferred_path.trim(), 8 * 1024 * 1024) {
            let decoded = decode_image(&bytes)?;
            let fitted = if decoded.width == CAPTURE_W && decoded.height == CAPTURE_H {
                decoded
            } else {
                resize_bilinear(&decoded, CAPTURE_W, CAPTURE_H)
            };
            return Ok((fitted, String::from(preferred_path.trim())));
        }
    }

    // Fallback scan in /home and /home/Pictures for any .png / .bmp / .ppm file
    for dir in ["/home", "/home/Pictures"] {
        if let Ok(entries) = fs.list_dir(dir) {
            for ent in entries {
                if ent.is_dir {
                    continue;
                }
                let low = ent.name.to_ascii_lowercase();
                if low.ends_with(".png") || low.ends_with(".bmp") || low.ends_with(".ppm") {
                    let full = format!("{dir}/{}", ent.name);
                    if let Ok(bytes) = fs.read_file(&full, 8 * 1024 * 1024) {
                        if let Ok(decoded) = decode_image(&bytes) {
                            let fitted = if decoded.width == CAPTURE_W && decoded.height == CAPTURE_H
                            {
                                decoded
                            } else {
                                resize_bilinear(&decoded, CAPTURE_W, CAPTURE_H)
                            };
                            return Ok((fitted, full));
                        }
                    }
                }
            }
        }
    }

    Err(format!(
        "No readable PNG/BMP/PPM found at '{}' or in /home",
        preferred_path.trim()
    ))
}

// ============================================================================
// Pure-integer Base64 (for lossless imported-frame PNG embedding in .scraft.json)
// ============================================================================

const B64_ENC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    let mut i = 0usize;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ENC[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_ENC[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            out.push(B64_ENC[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < data.len() {
            out.push(B64_ENC[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn b64_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a' + 26) as u32),
        b'0'..=b'9' => Some((b - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return Err(String::from("Invalid base64 length"));
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let mut i = 0usize;
    while i < bytes.len() {
        let c0 = b64_val(bytes[i]).ok_or_else(|| String::from("Invalid base64 char"))?;
        let c1 = b64_val(bytes[i + 1]).ok_or_else(|| String::from("Invalid base64 char"))?;
        let p2 = bytes[i + 2] == b'=';
        let p3 = bytes[i + 3] == b'=';
        let c2 = if p2 {
            0
        } else {
            b64_val(bytes[i + 2]).ok_or_else(|| String::from("Invalid base64 char"))?
        };
        let c3 = if p3 {
            0
        } else {
            b64_val(bytes[i + 3]).ok_or_else(|| String::from("Invalid base64 char"))?
        };
        let triple = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !p2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !p3 {
            out.push((triple & 0xFF) as u8);
        }
        i += 4;
    }
    Ok(out)
}

// ============================================================================
// `.scraft.json` Serializer & Parser (`no_std + alloc`, zero external crates)
// ============================================================================

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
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
    out.push('"');
}

pub fn serialize_project_json(
    title: &str,
    style: PresentationStyle,
    fps: u16,
    speed: SpeedMode,
    loop_playback: bool,
    trim_in: usize,
    trim_out: usize,
    current_frame: usize,
    frames: &[DemoFrame],
) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n  \"format\": \"screencraft\",\n  \"version\": 1,\n  \"title\": ");
    push_json_str(&mut out, title);
    out.push_str(",\n  \"wallpaper\": ");
    push_json_str(&mut out, style.wallpaper.id_str());
    out.push_str(&format!(
        ",\n  \"padding\": {},\n  \"corner_radius\": {},\n  \"drop_shadow\": {},\n  \"title_chrome\": {},\n",
        style.padding, style.corner_radius, style.drop_shadow, style.title_chrome
    ));
    out.push_str(&format!(
        "  \"fps\": {},\n  \"speed\": \"{}\",\n  \"loop\": {},\n  \"trim_in\": {},\n  \"trim_out\": {},\n  \"current_frame\": {},\n",
        fps,
        speed.id_str(),
        loop_playback,
        trim_in,
        trim_out,
        current_frame
    ));
    out.push_str("  \"frames\": [\n");
    for (idx, fr) in frames.iter().enumerate() {
        out.push_str("    {\"label\": ");
        push_json_str(&mut out, &fr.label);
        out.push_str(&format!(
            ", \"cursor_x\": {}, \"cursor_y\": {}, \"click_ripple\": {}, \"zoom_kf\": ",
            fr.cursor_x, fr.cursor_y, fr.click_ripple
        ));
        match fr.zoom_kf {
            Some(z) => out.push_str(&format!("{z}")),
            None => out.push_str("null"),
        }
        out.push_str(", \"key_hud\": ");
        push_json_str(&mut out, &fr.key_hud);
        match fr.source {
            FrameSource::Showcase(step) => {
                out.push_str(&format!(", \"src_kind\": \"showcase\", \"src_id\": {step}"));
            }
            FrameSource::Snapshot(seq) => {
                out.push_str(&format!(", \"src_kind\": \"snapshot\", \"src_id\": {seq}"));
            }
            FrameSource::Imported => {
                let png = encode_png(&fr.capture);
                let b64 = base64_encode(&png);
                out.push_str(", \"src_kind\": \"imported\", \"png_b64\": ");
                push_json_str(&mut out, &b64);
            }
        }
        out.push('}');
        if idx + 1 < frames.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

// Lightweight recursive-descent JSON reader for `.scraft.json`
struct JsonCursor<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self { src: s.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.get(self.pos).copied()
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        self.skip_ws();
        if self.src.get(self.pos) == Some(&b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON parse error: expected '{}'", b as char))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.src.len() {
                    return Err(String::from("Unterminated escape in JSON string"));
                }
                let esc = self.src[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    other => out.push(other as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 passthrough
                let start = self.pos - 1;
                let mut end = self.pos;
                while end < self.src.len() && (self.src[end] & 0xC0) == 0x80 {
                    end += 1;
                }
                if let Ok(ch_str) = core::str::from_utf8(&self.src[start..end]) {
                    out.push_str(ch_str);
                }
                self.pos = end;
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_i64(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.src.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let dig_start = self.pos;
        while self.pos < self.src.len() && self.src[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == dig_start {
            return Err(String::from("Expected integer in JSON"));
        }
        let s = core::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| String::from("Invalid integer bytes"))?;
        s.parse::<i64>().map_err(|_| String::from("Integer overflow in JSON"))
    }

    fn parse_bool(&mut self) -> Result<bool, String> {
        self.skip_ws();
        if self.src[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(true)
        } else if self.src[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(false)
        } else {
            Err(String::from("Expected boolean in JSON"))
        }
    }

    fn parse_opt_u16(&mut self) -> Result<Option<u16>, String> {
        self.skip_ws();
        if self.src[self.pos..].starts_with(b"null") {
            self.pos += 4;
            Ok(None)
        } else {
            let v = self.parse_i64()?;
            Ok(Some(v.clamp(100, 220) as u16))
        }
    }

    fn skip_value(&mut self) -> Result<(), String> {
        match self.peek() {
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(())
            }
            Some(b'{') => {
                self.pos += 1;
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect(b':')?;
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON object")),
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON array")),
                    }
                }
            }
            Some(b't') | Some(b'f') => {
                let _ = self.parse_bool()?;
                Ok(())
            }
            Some(b'n') => {
                if self.src[self.pos..].starts_with(b"null") {
                    self.pos += 4;
                    Ok(())
                } else {
                    Err(String::from("Expected null in JSON"))
                }
            }
            Some(b'-') | Some(b'0'..=b'9') => {
                let _ = self.parse_i64()?;
                Ok(())
            }
            _ => Err(String::from("Unexpected token in JSON")),
        }
    }

    fn parse_frame_obj(&mut self) -> Result<DemoFrame, String> {
        self.expect(b'{')?;
        let mut label = String::from("Frame");
        let mut cursor_x: i32 = (OUT_W / 2) as i32;
        let mut cursor_y: i32 = (OUT_H / 2) as i32;
        let mut click_ripple = false;
        let mut zoom_kf: Option<u16> = None;
        let mut key_hud = String::new();
        let mut src_kind = String::from("showcase");
        let mut src_id: i64 = 0;
        let mut png_b64: Option<String> = None;

        if self.peek() != Some(b'}') {
            loop {
                let key = self.parse_string()?;
                self.expect(b':')?;
                match key.as_str() {
                    "label" => label = self.parse_string()?,
                    "cursor_x" => cursor_x = self.parse_i64()?.clamp(0, OUT_W as i64 - 1) as i32,
                    "cursor_y" => cursor_y = self.parse_i64()?.clamp(0, OUT_H as i64 - 1) as i32,
                    "click_ripple" => click_ripple = self.parse_bool()?,
                    "zoom_kf" => zoom_kf = self.parse_opt_u16()?,
                    "key_hud" => key_hud = self.parse_string()?,
                    "src_kind" => src_kind = self.parse_string()?,
                    "src_id" => src_id = self.parse_i64()?,
                    "png_b64" => png_b64 = Some(self.parse_string()?),
                    _ => self.skip_value()?,
                }
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => break,
                    _ => return Err(String::from("Expected ',' or '}' in frame object")),
                }
            }
        }
        self.expect(b'}')?;

        let (source, capture) = match src_kind.as_str() {
            "snapshot" => {
                let seq = src_id.clamp(0, u16::MAX as i64) as u16;
                (FrameSource::Snapshot(seq), render_snapshot_capture(seq))
            }
            "imported" => {
                let b64 = png_b64.ok_or_else(|| String::from("Missing png_b64 for imported frame"))?;
                let bytes = base64_decode(&b64)?;
                let img = decode_image(&bytes)?;
                let fitted = if img.width == CAPTURE_W && img.height == CAPTURE_H {
                    img
                } else {
                    resize_bilinear(&img, CAPTURE_W, CAPTURE_H)
                };
                (FrameSource::Imported, fitted)
            }
            _ => {
                let step = src_id.clamp(0, 9) as u8;
                (FrameSource::Showcase(step), render_showcase_capture(step))
            }
        };

        Ok(DemoFrame {
            label,
            source,
            capture,
            cursor_x,
            cursor_y,
            click_ripple,
            zoom_kf,
            key_hud,
        })
    }
}

pub fn parse_project_json(text: &str) -> Result<LoadedProject, String> {
    let mut cur = JsonCursor::new(text);
    cur.expect(b'{')?;

    let mut title = String::from("FreeModOS Demo Capture");
    let mut style = PresentationStyle::default();
    let mut fps: u16 = 12;
    let mut speed = SpeedMode::Normal;
    let mut loop_playback = true;
    let mut trim_in: usize = 0;
    let mut trim_out: usize = 0;
    let mut current_frame: usize = 0;
    let mut frames: Vec<DemoFrame> = Vec::new();
    let mut saw_format = false;

    if cur.peek() != Some(b'}') {
        loop {
            let key = cur.parse_string()?;
            cur.expect(b':')?;
            match key.as_str() {
                "format" => {
                    let fmt = cur.parse_string()?;
                    if fmt != "screencraft" {
                        return Err(format!("Unsupported project format: {fmt}"));
                    }
                    saw_format = true;
                }
                "title" => title = cur.parse_string()?,
                "wallpaper" => {
                    let wp = cur.parse_string()?;
                    style.wallpaper = Wallpaper::from_id_str(&wp);
                }
                "padding" => style.padding = cur.parse_i64()?.clamp(0, 48) as u16,
                "corner_radius" => style.corner_radius = cur.parse_i64()?.clamp(0, 18) as u16,
                "drop_shadow" => style.drop_shadow = cur.parse_bool()?,
                "title_chrome" => style.title_chrome = cur.parse_bool()?,
                "fps" => {
                    let v = cur.parse_i64()?;
                    fps = match v {
                        8 => 8,
                        15 => 15,
                        _ => 12,
                    };
                }
                "speed" => {
                    let sp = cur.parse_string()?;
                    speed = SpeedMode::from_id_str(&sp);
                }
                "loop" => loop_playback = cur.parse_bool()?,
                "trim_in" => trim_in = cur.parse_i64()?.max(0) as usize,
                "trim_out" => trim_out = cur.parse_i64()?.max(0) as usize,
                "current_frame" => current_frame = cur.parse_i64()?.max(0) as usize,
                "frames" => {
                    cur.expect(b'[')?;
                    if cur.peek() != Some(b']') {
                        loop {
                            let fr = cur.parse_frame_obj()?;
                            if frames.len() < MAX_FRAMES {
                                frames.push(fr);
                            }
                            match cur.peek() {
                                Some(b',') => cur.pos += 1,
                                Some(b']') => break,
                                _ => return Err(String::from("Expected ',' or ']' in frames array")),
                            }
                        }
                    }
                    cur.expect(b']')?;
                }
                _ => cur.skip_value()?,
            }
            match cur.peek() {
                Some(b',') => cur.pos += 1,
                Some(b'}') => break,
                _ => return Err(String::from("Expected ',' or '}' in root object")),
            }
        }
    }
    cur.expect(b'}')?;

    if !saw_format || frames.is_empty() {
        return Err(String::from("Invalid or empty .scraft.json project"));
    }

    let last = frames.len() - 1;
    let ti = trim_in.min(last);
    let to = trim_out.clamp(ti, last);
    let cf = current_frame.min(last);

    Ok(LoadedProject {
        title,
        style,
        fps,
        speed,
        loop_playback,
        trim_in: ti,
        trim_out: to,
        current_frame: cf,
        frames,
    })
}
