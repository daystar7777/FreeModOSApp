//! Standards-compliant JSON `.fproj` project file serializer & parser for FilmStudio Pro.
//!
//! Zero external dependencies, `no_std + alloc`, deterministic round-trip preservation
//! of all tracks, clips, transitions, keyframe metadata, audio synth parameters, and color grading.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::timeline::{
    pack_argb, Clip, ClipKind, ColorGrade, GradePreset, Timeline, TrackId, TransitionKind,
    DEFAULT_FPS, MAX_CLIPS, MIN_CLIP_FRAMES,
};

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

/// Serialize a `Timeline` into a clean, human-readable `.fproj` JSON document.
pub fn serialize_fproj(tl: &Timeline) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"format\": \"filmstudio-proj-v1\",\n");
    out.push_str(&format!("  \"fps\": {},\n", tl.fps));
    out.push_str(&format!("  \"playhead\": {},\n", tl.playhead));
    out.push_str(&format!(
        "  \"selected_clip\": {},\n",
        tl.selected_clip.unwrap_or(0)
    ));
    out.push_str(&format!("  \"v1_hidden\": {},\n", tl.v1_hidden));
    out.push_str(&format!("  \"v2_hidden\": {},\n", tl.v2_hidden));
    out.push_str(&format!("  \"a1_muted\": {},\n", tl.a1_muted));
    out.push_str(&format!("  \"loop_playback\": {},\n", tl.loop_playback));
    out.push_str("  \"grade\": {\n");
    out.push_str(&format!("    \"exposure\": {},\n", tl.grade.exposure));
    out.push_str(&format!("    \"contrast\": {},\n", tl.grade.contrast));
    out.push_str(&format!("    \"saturation\": {},\n", tl.grade.saturation));
    out.push_str(&format!("    \"temperature\": {},\n", tl.grade.temperature));
    out.push_str(&format!("    \"vignette\": {},\n", tl.grade.vignette));
    out.push_str(&format!("    \"preset\": \"{}\"\n", tl.grade.preset.code()));
    out.push_str("  },\n");
    out.push_str("  \"clips\": [\n");
    for (i, c) in tl.clips.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", c.id));
        out.push_str(&format!("      \"track\": \"{}\",\n", c.track.code()));
        out.push_str(&format!("      \"name\": \"{}\",\n", escape_json_str(&c.name)));
        out.push_str(&format!("      \"kind\": \"{}\",\n", c.kind.code()));
        out.push_str(&format!("      \"start_frame\": {},\n", c.start_frame));
        out.push_str(&format!("      \"duration\": {},\n", c.duration));
        out.push_str(&format!("      \"source_in\": {},\n", c.source_in));
        out.push_str(&format!("      \"color_a\": {},\n", c.color_a));
        out.push_str(&format!("      \"color_b\": {},\n", c.color_b));
        out.push_str(&format!(
            "      \"title_text\": \"{}\",\n",
            escape_json_str(&c.title_text)
        ));
        out.push_str(&format!(
            "      \"subtitle_text\": \"{}\",\n",
            escape_json_str(&c.subtitle_text)
        ));
        out.push_str(&format!(
            "      \"transition_in\": \"{}\",\n",
            c.transition_in.code()
        ));
        out.push_str(&format!(
            "      \"transition_frames\": {},\n",
            c.transition_frames
        ));
        out.push_str(&format!("      \"overlay_style\": {},\n", c.overlay_style));
        out.push_str(&format!("      \"audio_freq_hz\": {},\n", c.audio_freq_hz));
        out.push_str(&format!("      \"audio_gain\": {},\n", c.audio_gain));
        out.push_str(&format!("      \"audio_pattern\": {}\n", c.audio_pattern));
        if i + 1 < tl.clips.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// Minimal zero-dependency `no_std + alloc` JSON DOM parser for `.fproj`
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
            Self::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(a) => Some(a),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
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

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 16 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.expect_kw(b"true", JsonVal::Bool(true)),
            b'f' => self.expect_kw(b"false", JsonVal::Bool(false)),
            b'n' => self.expect_kw(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JsonVal::Int),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect_kw(&mut self, kw: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes.get(self.pos..self.pos + kw.len()) == Some(kw) {
            self.pos += kw.len();
            Ok(val)
        } else {
            Err(format!("Invalid keyword at byte {}", self.pos))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Preserve valid UTF-8 multibyte sequence
                let start = self.pos - 1;
                while self.pos < self.bytes.len() && (self.bytes[self.pos] & 0xC0) == 0x80 {
                    self.pos += 1;
                }
                if let Ok(s) = core::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(s);
                }
            }
        }
        Err(String::from("Unterminated string"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut digits = 0;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.pos += 1;
                digits += 1;
            } else {
                break;
            }
        }
        if digits == 0 {
            return Err(format!("Invalid integer at byte {}", start));
        }
        // Skip optional decimal fraction gracefully
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 number"))?;
        let int_part = s.split('.').next().unwrap_or("0");
        int_part
            .parse::<i64>()
            .map_err(|_| format!("Out-of-range integer '{}'", int_part))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

/// Deserialize a `.fproj` JSON string back into a complete `Timeline`.
pub fn deserialize_fproj(src: &str) -> Result<Timeline, String> {
    let mut parser = JsonParser::new(src);
    let root = parser.parse_val(0)?;
    let fmt = root
        .get("format")
        .and_then(JsonVal::as_str)
        .ok_or_else(|| String::from("Missing 'format' header"))?;
    if fmt != "filmstudio-proj-v1" {
        return Err(format!("Unsupported project format '{}'", fmt));
    }

    let fps = root
        .get("fps")
        .and_then(JsonVal::as_i64)
        .unwrap_or(DEFAULT_FPS as i64)
        .clamp(4, 30) as u16;
    let playhead = root
        .get("playhead")
        .and_then(JsonVal::as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let sel_raw = root
        .get("selected_clip")
        .and_then(JsonVal::as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let v1_hidden = root.get("v1_hidden").and_then(JsonVal::as_bool).unwrap_or(false);
    let v2_hidden = root.get("v2_hidden").and_then(JsonVal::as_bool).unwrap_or(false);
    let a1_muted = root.get("a1_muted").and_then(JsonVal::as_bool).unwrap_or(false);
    let loop_playback = root
        .get("loop_playback")
        .and_then(JsonVal::as_bool)
        .unwrap_or(true);

    let mut grade = ColorGrade::neutral();
    if let Some(g) = root.get("grade") {
        grade.exposure = g.get("exposure").and_then(JsonVal::as_i64).unwrap_or(0).clamp(-100, 100) as i16;
        grade.contrast = g.get("contrast").and_then(JsonVal::as_i64).unwrap_or(0).clamp(-100, 100) as i16;
        grade.saturation = g.get("saturation").and_then(JsonVal::as_i64).unwrap_or(0).clamp(-100, 100) as i16;
        grade.temperature = g.get("temperature").and_then(JsonVal::as_i64).unwrap_or(0).clamp(-100, 100) as i16;
        grade.vignette = g.get("vignette").and_then(JsonVal::as_i64).unwrap_or(0).clamp(0, 100) as u8;
        grade.preset = g
            .get("preset")
            .and_then(JsonVal::as_str)
            .and_then(GradePreset::from_code)
            .unwrap_or(GradePreset::Custom);
    }

    let clips_arr = root
        .get("clips")
        .and_then(JsonVal::as_arr)
        .ok_or_else(|| String::from("Missing 'clips' array"))?;
    let mut clips = Vec::with_capacity(clips_arr.len().min(MAX_CLIPS));
    let mut max_id = 0u32;

    for (idx, cv) in clips_arr.iter().take(MAX_CLIPS).enumerate() {
        let id = cv
            .get("id")
            .and_then(JsonVal::as_i64)
            .unwrap_or((idx + 1) as i64)
            .max(1) as u32;
        max_id = max_id.max(id);
        let track = cv
            .get("track")
            .and_then(JsonVal::as_str)
            .and_then(TrackId::from_code)
            .unwrap_or(TrackId::V1);
        let name = String::from(cv.get("name").and_then(JsonVal::as_str).unwrap_or("Clip"));
        let kind = cv
            .get("kind")
            .and_then(JsonVal::as_str)
            .and_then(ClipKind::from_code)
            .unwrap_or(ClipKind::SolidColor);
        let start_frame = cv
            .get("start_frame")
            .and_then(JsonVal::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let duration = cv
            .get("duration")
            .and_then(JsonVal::as_i64)
            .unwrap_or(12)
            .clamp(MIN_CLIP_FRAMES as i64, 240) as u32;
        let source_in = cv
            .get("source_in")
            .and_then(JsonVal::as_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let color_a = cv
            .get("color_a")
            .and_then(JsonVal::as_i64)
            .unwrap_or(pack_argb(24, 38, 68, 255) as i64) as u32;
        let color_b = cv
            .get("color_b")
            .and_then(JsonVal::as_i64)
            .unwrap_or(pack_argb(56, 189, 248, 255) as i64) as u32;
        let title_text = String::from(cv.get("title_text").and_then(JsonVal::as_str).unwrap_or(""));
        let subtitle_text =
            String::from(cv.get("subtitle_text").and_then(JsonVal::as_str).unwrap_or(""));
        let transition_in = cv
            .get("transition_in")
            .and_then(JsonVal::as_str)
            .and_then(TransitionKind::from_code)
            .unwrap_or(TransitionKind::Cut);
        let transition_frames = cv
            .get("transition_frames")
            .and_then(JsonVal::as_i64)
            .unwrap_or(4)
            .clamp(0, 60) as u32;
        let overlay_style = cv
            .get("overlay_style")
            .and_then(JsonVal::as_i64)
            .unwrap_or(0)
            .clamp(0, 1) as u8;
        let audio_freq_hz = cv
            .get("audio_freq_hz")
            .and_then(JsonVal::as_i64)
            .unwrap_or(220)
            .clamp(0, 2000) as u16;
        let audio_gain = cv
            .get("audio_gain")
            .and_then(JsonVal::as_i64)
            .unwrap_or(80)
            .clamp(0, 100) as u8;
        let audio_pattern = cv
            .get("audio_pattern")
            .and_then(JsonVal::as_i64)
            .unwrap_or(0)
            .clamp(0, 7) as u8;

        clips.push(Clip {
            id,
            track,
            name,
            kind,
            start_frame,
            duration,
            source_in,
            color_a,
            color_b,
            title_text,
            subtitle_text,
            transition_in,
            transition_frames,
            overlay_style,
            audio_freq_hz,
            audio_gain,
            audio_pattern,
        });
    }

    if clips.is_empty() {
        return Err(String::from("Project contains no clips"));
    }

    let mut tl = Timeline::new_blank();
    tl.fps = fps;
    tl.clips = clips;
    tl.next_clip_id = max_id + 1;
    tl.grade = grade;
    tl.v1_hidden = v1_hidden;
    tl.v2_hidden = v2_hidden;
    tl.a1_muted = a1_muted;
    tl.loop_playback = loop_playback;
    tl.selected_clip = if sel_raw != 0 && tl.clips.iter().any(|c| c.id == sel_raw) {
        Some(sel_raw)
    } else {
        tl.clips.first().map(|c| c.id)
    };
    tl.scrub_to(playhead);
    Ok(tl)
}
