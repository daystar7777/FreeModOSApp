//! SubCraft — Industry-standard subtitle parsers & serializers:
//! - SubRip `.srt`
//! - Advanced SubStation Alpha `.ass`
//! - WebVTT `.vtt`
//! - Native lossless `.sub.json` project format (pure integer `no_std + alloc` JSON)
//! - FFmpeg burn-in shell script generator (`/home/subtitles_burnin.sh`)

use alloc::{format, string::String, vec::Vec};

use crate::model::{
    format_ass_time, format_srt_time, format_vtt_time, parse_timestamp_ms, rgb_to_ass_color,
    AlignMode, AspectMode, Cue, StylePreset, MIN_CUE_DURATION_MS,
};

// ============================================================================
// SubRip (.srt)
// ============================================================================

pub fn export_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n",
            i + 1,
            format_srt_time(cue.start_ms),
            format_srt_time(cue.end_ms),
            cue.text.replace("\r\n", "\n")
        ));
    }
    out
}

pub fn parse_srt(input: &str) -> Result<Vec<Cue>, String> {
    let cleaned = input.trim_start_matches('\u{FEFF}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut next_id = 1u32;

    for block in cleaned.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(|l| l.trim_end())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let timing_idx = lines.iter().position(|l| l.contains("-->"));
        let Some(tidx) = timing_idx else {
            continue;
        };
        let (start_ms, end_ms) = parse_arrow_range(lines[tidx])
            .ok_or_else(|| format!("Invalid SRT timestamp line: {}", lines[tidx]))?;
        let text = if tidx + 1 < lines.len() {
            lines[tidx + 1..].join("\n")
        } else {
            String::new()
        };
        cues.push(Cue::new(next_id, start_ms, end_ms, "Speaker", &text));
        next_id += 1;
    }

    if cues.is_empty() {
        return Err(String::from("No valid SRT cues found"));
    }
    Ok(cues)
}

fn parse_arrow_range(line: &str) -> Option<(u32, u32)> {
    let (lhs, rhs) = line.split_once("-->")?;
    let start_ms = parse_timestamp_ms(lhs.trim())?;
    // WebVTT may append settings after end timestamp (e.g. `align:center line:86%`)
    let end_tok = rhs.trim().split_whitespace().next()?;
    let end_ms = parse_timestamp_ms(end_tok)?;
    Some((start_ms, end_ms.max(start_ms.saturating_add(MIN_CUE_DURATION_MS))))
}

// ============================================================================
// WebVTT (.vtt)
// ============================================================================

pub fn export_vtt(align: AlignMode, cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    let line_pct = align.vtt_line_pct();
    for (i, cue) in cues.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "{}\n{} --> {} align:center line:{}%\n{}\n",
            i + 1,
            format_vtt_time(cue.start_ms),
            format_vtt_time(cue.end_ms),
            line_pct,
            cue.text.replace("\r\n", "\n")
        ));
    }
    out
}

pub fn parse_vtt(input: &str) -> Result<Vec<Cue>, String> {
    let cleaned = input.trim_start_matches('\u{FEFF}').replace("\r\n", "\n").replace('\r', "\n");
    let first_non_empty = cleaned
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    if !first_non_empty.trim_start().starts_with("WEBVTT") {
        return Err(String::from("Missing WEBVTT header"));
    }

    let mut cues = Vec::new();
    let mut next_id = 1u32;

    for block in cleaned.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(|l| l.trim_end())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let head = lines[0].trim();
        if head.starts_with("WEBVTT") || head.starts_with("NOTE") || head.starts_with("STYLE") || head.starts_with("REGION") {
            continue;
        }
        let Some(tidx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let (start_ms, end_ms) = parse_arrow_range(lines[tidx])
            .ok_or_else(|| format!("Invalid WebVTT timestamp: {}", lines[tidx]))?;
        let text = if tidx + 1 < lines.len() {
            lines[tidx + 1..].join("\n")
        } else {
            String::new()
        };
        cues.push(Cue::new(next_id, start_ms, end_ms, "Speaker", &text));
        next_id += 1;
    }

    if cues.is_empty() {
        return Err(String::from("No valid WebVTT cues found"));
    }
    Ok(cues)
}

// ============================================================================
// Advanced SubStation Alpha (.ass)
// ============================================================================

pub fn export_ass(
    title: &str,
    aspect: AspectMode,
    preset: StylePreset,
    align: AlignMode,
    show_box: bool,
    cues: &[Cue],
) -> String {
    let (res_x, res_y) = aspect.resolution();
    let spec = preset.spec();
    let mut out = String::new();

    out.push_str("[Script Info]\n");
    out.push_str("; Script generated by SubCraft (FreeModOS Native Subtitle Studio)\n");
    out.push_str(&format!("Title: {}\n", title.replace('\n', " ")));
    out.push_str("ScriptType: v4.00+\n");
    out.push_str("WrapStyle: 0\n");
    out.push_str("ScaledBorderAndShadow: yes\n");
    out.push_str(&format!("PlayResX: {}\n", res_x));
    out.push_str(&format!("PlayResY: {}\n\n", res_y));

    out.push_str("[V4+ Styles]\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");

    let border_style = if show_box { 3 } else { 1 };
    let bold_flag = if spec.bold { -1 } else { 0 };
    let primary = rgb_to_ass_color(spec.primary_rgb, 0x00);
    let secondary = rgb_to_ass_color(spec.highlight_bg_rgb, 0x00);
    let outline_col = rgb_to_ass_color(spec.outline_rgb, 0x00);
    let back_alpha = 255u8.saturating_sub(spec.box_alpha);
    let back_col = rgb_to_ass_color(spec.box_rgb, back_alpha);
    let margin_v = if aspect == AspectMode::Shorts9x16 { 180 } else { 64 };

    out.push_str(&format!(
        "Style: {},{},{},{},{},{},{},{},0,0,0,100,100,0,0,{},{},{},{},48,48,{},1\n\n",
        spec.name,
        spec.font_name,
        spec.ass_font_size,
        primary,
        secondary,
        outline_col,
        back_col,
        bold_flag,
        border_style,
        spec.outline_px + 1,
        spec.shadow_px,
        align.ass_alignment(),
        margin_v,
    ));

    out.push_str("[Events]\n");
    out.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    for cue in cues {
        let escaped_text = cue.text.replace("\r\n", "\n").replace('\n', "\\N");
        let clean_name = cue.speaker.replace(',', " ");
        out.push_str(&format!(
            "Dialogue: 0,{},{},{},{},0,0,0,,{}\n",
            format_ass_time(cue.start_ms),
            format_ass_time(cue.end_ms),
            spec.name,
            clean_name,
            escaped_text,
        ));
    }
    out
}

pub fn parse_ass(input: &str) -> Result<Vec<Cue>, String> {
    let cleaned = input.trim_start_matches('\u{FEFF}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut next_id = 1u32;

    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        let Some(body) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        // ASS Dialogue has 10 comma-separated fields; field 9 (Text) may contain commas!
        let mut parts = body.trim().splitn(10, ',');
        let _layer = parts.next();
        let Some(start_s) = parts.next() else { continue };
        let Some(end_s) = parts.next() else { continue };
        let _style = parts.next();
        let speaker = parts.next().unwrap_or("Speaker").trim();
        let _ml = parts.next();
        let _mr = parts.next();
        let _mv = parts.next();
        let _effect = parts.next();
        let text_raw = parts.next().unwrap_or("");

        let start_ms = parse_timestamp_ms(start_s)
            .ok_or_else(|| format!("Invalid ASS start timestamp: {start_s}"))?;
        let end_ms = parse_timestamp_ms(end_s)
            .ok_or_else(|| format!("Invalid ASS end timestamp: {end_s}"))?;

        let text = strip_ass_override_tags(text_raw)
            .replace("\\N", "\n")
            .replace("\\n", "\n");

        let spk = if speaker.is_empty() { "Speaker" } else { speaker };
        cues.push(Cue::new(next_id, start_ms, end_ms, spk, &text));
        next_id += 1;
    }

    if cues.is_empty() {
        return Err(String::from("No valid ASS Dialogue events found"));
    }
    Ok(cues)
}

fn strip_ass_override_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '{' => in_tag = true,
            '}' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

// ============================================================================
// FFmpeg Burn-in Shell Script
// ============================================================================

pub fn export_ffmpeg_script(
    title: &str,
    aspect: AspectMode,
    preset: StylePreset,
    ass_path: &str,
    srt_path: &str,
) -> String {
    let (w, h) = aspect.resolution();
    let out_name = if aspect == AspectMode::Shorts9x16 {
        "/home/output_shorts_9x16.mp4"
    } else {
        "/home/output_wide_16x9.mp4"
    };
    format!(
        "#!/bin/sh\n\
         # SubCraft FFmpeg Subtitle Burn-in Script\n\
         # Project: {title}\n\
         # Aspect: {} ({w}x{h}) | Style Preset: {}\n\
         set -eu\n\
         \n\
         INPUT=\"${{1:-/home/input.mp4}}\"\n\
         OUTPUT=\"${{2:-{out_name}}}\"\n\
         ASS_FILE=\"{ass_path}\"\n\
         SRT_FILE=\"{srt_path}\"\n\
         \n\
         echo \"[SubCraft] Burning styled ASS subtitles into $OUTPUT ({w}x{h})...\"\n\
         ffmpeg -y -i \"$INPUT\" \\\n\
           -vf \"scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,ass=$ASS_FILE\" \\\n\
           -c:v libx264 -preset medium -crf 18 -pix_fmt yuv420p \\\n\
           -c:a aac -b:a 192k \"$OUTPUT\"\n\
         \n\
         # Soft-mux SRT fallback:\n\
         # ffmpeg -y -i \"$INPUT\" -i \"$SRT_FILE\" -c copy -c:s mov_text \"${{OUTPUT%.mp4}}_softsub.mp4\"\n",
        aspect.label(),
        preset.spec().name,
    )
}

// ============================================================================
// Lossless `.sub.json` Native Project Serialization & Parsing (Pure Integer)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectData {
    pub title: String,
    pub aspect: AspectMode,
    pub preset: StylePreset,
    pub align: AlignMode,
    pub show_box: bool,
    pub karaoke_active: bool,
    pub playhead_ms: u32,
    pub selected_cue: usize,
    pub cues: Vec<Cue>,
}

fn push_json_str(out: &mut String, s: &str) {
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

pub fn export_project_json(proj: &ProjectData) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"format\": \"subcraft-project\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"title\": ");
    push_json_str(&mut out, &proj.title);
    out.push_str(",\n");
    out.push_str("  \"aspect\": ");
    push_json_str(&mut out, proj.aspect.as_id());
    out.push_str(",\n");
    out.push_str("  \"preset\": ");
    push_json_str(&mut out, proj.preset.as_id());
    out.push_str(",\n");
    out.push_str("  \"align\": ");
    push_json_str(&mut out, proj.align.as_id());
    out.push_str(",\n");
    out.push_str(&format!("  \"show_box\": {},\n", proj.show_box));
    out.push_str(&format!("  \"karaoke_active\": {},\n", proj.karaoke_active));
    out.push_str(&format!("  \"playhead_ms\": {},\n", proj.playhead_ms));
    out.push_str(&format!("  \"selected_cue\": {},\n", proj.selected_cue));
    out.push_str("  \"cues\": [\n");
    for (i, cue) in proj.cues.iter().enumerate() {
        out.push_str("    {");
        out.push_str(&format!(
            "\"id\":{},\"start_ms\":{},\"end_ms\":{},\"speaker\":",
            cue.id, cue.start_ms, cue.end_ms
        ));
        push_json_str(&mut out, &cue.speaker);
        out.push_str(",\"text\":");
        push_json_str(&mut out, &cue.text);
        out.push('}');
        if i + 1 < proj.cues.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn as_obj(&self) -> Option<&[(String, JVal)]> {
        match self {
            JVal::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&JVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_u32(&self) -> Option<u32> {
        match self {
            JVal::Int(n) if *n >= 0 => u32::try_from(*n).ok(),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            JVal::Arr(a) => Some(a),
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
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JVal::Int),
            _ => Err(format!("Unexpected token byte 0x{:02x} at {}", b, self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(String::from("Invalid JSON literal"))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 in number"))?;
        s.parse::<i64>().map_err(|_| format!("Invalid integer: {s}"))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected '\"'"));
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
                let esc = *self.bytes.get(self.pos).ok_or_else(|| String::from("EOF in escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err(String::from("Short \\u escape"));
                        }
                        let hex = core::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| String::from("Invalid \\u escape"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| String::from("Bad hex in \\u escape"))?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                // Copy full UTF-8 character slice
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("EOF in string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated string"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']' in array")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':' in object"));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            pairs.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(String::from("Expected ',' or '}' in object")),
            }
        }
    }
}

pub fn parse_project_json(input: &str) -> Result<ProjectData, String> {
    let cleaned = input.trim_start_matches('\u{FEFF}');
    let mut parser = JsonParser::new(cleaned);
    let root = parser.parse_val(0)?;
    let title = root
        .get("title")
        .and_then(JVal::as_str)
        .unwrap_or("SubCraft Project");
    let aspect = root
        .get("aspect")
        .and_then(JVal::as_str)
        .map(AspectMode::from_id)
        .unwrap_or(AspectMode::Wide16x9);
    let preset = root
        .get("preset")
        .and_then(JVal::as_str)
        .map(StylePreset::from_id)
        .unwrap_or(StylePreset::ShortsBoldPop);
    let align = root
        .get("align")
        .and_then(JVal::as_str)
        .map(AlignMode::from_id)
        .unwrap_or(AlignMode::Bottom);
    let show_box = root
        .get("show_box")
        .and_then(JVal::as_bool)
        .unwrap_or(true);
    let karaoke_active = root
        .get("karaoke_active")
        .and_then(JVal::as_bool)
        .unwrap_or(true);
    let playhead_ms = root
        .get("playhead_ms")
        .and_then(JVal::as_u32)
        .unwrap_or(0);
    let selected_cue = root
        .get("selected_cue")
        .and_then(JVal::as_u32)
        .unwrap_or(0) as usize;

    let raw_cues = root
        .get("cues")
        .and_then(JVal::as_arr)
        .ok_or_else(|| String::from("Missing 'cues' array in .sub.json"))?;

    let mut cues = Vec::with_capacity(raw_cues.len());
    for (idx, item) in raw_cues.iter().enumerate() {
        let id = item.get("id").and_then(JVal::as_u32).unwrap_or((idx + 1) as u32);
        let start_ms = item
            .get("start_ms")
            .and_then(JVal::as_u32)
            .ok_or_else(|| format!("Cue {idx} missing start_ms"))?;
        let end_ms = item
            .get("end_ms")
            .and_then(JVal::as_u32)
            .ok_or_else(|| format!("Cue {idx} missing end_ms"))?;
        let speaker = item
            .get("speaker")
            .and_then(JVal::as_str)
            .unwrap_or("Speaker");
        let text = item.get("text").and_then(JVal::as_str).unwrap_or("");
        cues.push(Cue::new(id, start_ms, end_ms, speaker, text));
    }

    if cues.is_empty() {
        return Err(String::from("Project contains zero cues"));
    }
    let clamped_sel = selected_cue.min(cues.len() - 1);

    Ok(ProjectData {
        title: String::from(title),
        aspect,
        preset,
        align,
        show_box,
        karaoke_active,
        playhead_ms,
        selected_cue: clamped_sel,
        cues,
    })
}
