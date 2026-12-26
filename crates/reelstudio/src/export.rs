//! ReelStudio — Real industry format exports via `studio-io`:
//! 1. Animated GIF89a Preview (`/home/reel_preview.gif`) via `encode_animated_gif`
//! 2. Cover Poster PNG (`/home/reel_cover.png`) via `encode_png`
//! 3. Synchronized SubRip `.srt` Captions (`/home/reel_captions.srt`)
//! 4. FFmpeg 1080×1920 Render Pipeline Script (`/home/reel_render.sh`)
//! 5. Lossless `.reel.json` project save/load round-trip.

use alloc::{format, string::String, vec::Vec};
use studio_io::{encode_animated_gif, encode_png, RgbaImage};

use crate::model::{
    beat_ms, format_srt_timestamp, ColorLook, ReelClip, ReelProject, ReframePreset, SafeZone,
    SceneKind, TitlePosition, TitleTemplate, MAX_CLIPS, MAX_CLIP_MS, MIN_CLIP_MS, PAN_X_MAX,
    PAN_X_MIN, PAN_Y_MAX, PAN_Y_MIN, ZOOM_MAX, ZOOM_MIN,
};
use crate::render::{compute_crop_window, render_vertical_frame, SRC_H, SRC_W};

/// Vertical 9:16 GIF export resolution (`144 x 256`, exact 9:16, fast & stack-safe).
pub const GIF_EXPORT_W: u32 = 144;
pub const GIF_EXPORT_H: u32 = 256;

/// Vertical 9:16 Cover Poster PNG export resolution (`270 x 480`, exact 9:16).
pub const PNG_EXPORT_W: u32 = 270;
pub const PNG_EXPORT_H: u32 = 480;

/// Export multi-frame Animated GIF89a preview across all clips with reframing,
/// color look filters, and baked Hook Title & Caption overlays.
pub fn export_animated_gif_bytes(project: &ReelProject) -> Vec<u8> {
    if project.clips.is_empty() {
        return Vec::new();
    }
    // Render up to 3 keyframes per clip (capped at 16 total frames for fast bare-metal export)
    let frames_per_clip: usize = if project.clips.len() <= 5 {
        3
    } else if project.clips.len() <= 8 {
        2
    } else {
        1
    };

    let mut owned: Vec<(RgbaImage, u16)> = Vec::new();
    for clip in &project.clips {
        let per_frame_ms = (clip.duration_ms / (frames_per_clip as u32)).max(80);
        let delay_cs = ((per_frame_ms + 5) / 10).clamp(8, 200) as u16;
        for step in 0..frames_per_clip {
            let permille = if frames_per_clip <= 1 {
                500
            } else {
                ((step as i32) * 800) / ((frames_per_clip as i32) - 1) + 100
            };
            let img = render_vertical_frame(clip, permille, GIF_EXPORT_W, GIF_EXPORT_H, true);
            owned.push((img, delay_cs));
            if owned.len() >= 16 {
                break;
            }
        }
        if owned.len() >= 16 {
            break;
        }
    }

    let refs: Vec<(&RgbaImage, u16)> = owned.iter().map(|(img, d)| (img, *d)).collect();
    encode_animated_gif(&refs, project.loop_playback)
}

/// Export a crisp 9:16 Cover Poster PNG at the given `playhead_ms` with baked overlays.
pub fn export_cover_png_bytes(project: &ReelProject, playhead_ms: u32) -> Vec<u8> {
    if project.clips.is_empty() {
        return Vec::new();
    }
    let (clip_idx, _local_ms, permille) = project.locate_time(playhead_ms);
    let clip = &project.clips[clip_idx];
    let img = render_vertical_frame(clip, permille, PNG_EXPORT_W, PNG_EXPORT_H, true);
    encode_png(&img)
}

/// Export synchronized SubRip (`.srt`) captions aligned exactly to each clip's timeline range.
pub fn export_srt_string(project: &ReelProject) -> String {
    let mut out = String::new();
    let mut cursor_ms: u32 = 0;
    let mut seq: usize = 1;

    for clip in &project.clips {
        let start = cursor_ms;
        let end = cursor_ms.saturating_add(clip.duration_ms.max(MIN_CLIP_MS));
        cursor_ms = end;

        let hook = clip.hook_text.trim();
        let cap = clip.caption_text.trim();
        if hook.is_empty() && cap.is_empty() {
            continue;
        }

        out.push_str(&format!("{seq}\n"));
        out.push_str(&format!(
            "{} --> {}\n",
            format_srt_timestamp(start),
            format_srt_timestamp(end)
        ));
        if !hook.is_empty() {
            out.push_str(hook);
            out.push('\n');
        }
        if !cap.is_empty() {
            out.push_str(cap);
            out.push('\n');
        }
        out.push('\n');
        seq += 1;
    }

    out
}

fn escape_ffmpeg_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("\\'"),
            '%' => out.push_str("\\%"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

fn ffmpeg_eq_filter(look: ColorLook) -> &'static str {
    match look {
        ColorLook::Vivid => "eq=contrast=1.12:saturation=1.38:brightness=0.02",
        ColorLook::Cyber => "eq=contrast=1.08:saturation=1.22,colorbalance=bs=0.14:bh=0.18:rm=0.06",
        ColorLook::WarmFilm => "eq=contrast=1.04:saturation=1.06:brightness=0.03,colorbalance=rs=0.08:rh=0.12:bh=-0.10",
        ColorLook::HighContrastBw => "hue=s=0,eq=contrast=1.65:brightness=-0.02",
        ColorLook::Natural => "eq=contrast=1.00:saturation=1.00:brightness=0.00",
    }
}

fn ffmpeg_template_colors(tpl: TitleTemplate) -> (&'static str, &'static str) {
    match tpl {
        TitleTemplate::ImpactYellow => ("0x0F121C", "0xFACC15@0.95"),
        TitleTemplate::NeonPill => ("0xF472B6", "0x180E30@0.90"),
        TitleTemplate::MinimalGlass => ("0xF8FAFC", "0x0F172A@0.78"),
        TitleTemplate::GameBadge => ("0xA7F3D0", "0x064E3B@0.92"),
    }
}

fn ffmpeg_position_y(pos: TitlePosition) -> (u32, u32) {
    match pos {
        TitlePosition::Top => (280, 390),
        TitlePosition::Center => (820, 930),
        TitlePosition::LowerThird => (1220, 1330),
    }
}

/// Export an executable FFmpeg 1080×1920 vertical MP4 render pipeline script (`/home/reel_render.sh`)
/// with exact integer `crop`, `scale`, `eq`, `drawtext`, and `concat` filters for every clip.
pub fn export_ffmpeg_script(project: &ReelProject) -> String {
    let mut out = String::new();
    let b_ms = beat_ms(project.bpm);
    out.push_str("#!/usr/bin/env sh\n");
    out.push_str("# ReelStudio 1080x1920 Vertical Video Render Pipeline (MIT)\n");
    out.push_str(&format!(
        "# Project: {} | BPM: {} ({} ms/beat) | Safe-Zone: {} | Clips: {}\n",
        project.title,
        project.bpm,
        b_ms,
        project.safe_zone.name(),
        project.clips.len()
    ));
    out.push_str("set -eu\n\n");
    out.push_str("OUT_MP4=\"${1:-reel_1080x1920.mp4}\"\n");
    out.push_str("FONT=\"${REEL_FONT:-/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf}\"\n\n");

    out.push_str("ffmpeg -y \\\n");
    for (i, clip) in project.clips.iter().enumerate() {
        let dur_s = clip.duration_ms / 1000;
        let dur_ms = clip.duration_ms % 1000;
        out.push_str(&format!(
            "  -f lavfi -t {dur_s}.{dur_ms:03} -i \"testsrc2=size=1920x1080:rate=30\" \\\n"
        ));
        let _ = i;
    }

    out.push_str("  -filter_complex \"\n");
    for (i, clip) in project.clips.iter().enumerate() {
        // Compute exact 1920x1080 -> 9:16 crop dimensions in pure integer math
        let c0 = compute_crop_window(clip, 0);
        let c1 = compute_crop_window(clip, 1000);
        let cw = ((c0.w * 1920) / SRC_W).clamp(240, 1920) & !1;
        let ch = ((c0.h * 1080) / SRC_H).clamp(426, 1080) & !1;
        let x0 = ((c0.x * 1920) / SRC_W).clamp(0, 1920 - cw);
        let x1 = ((c1.x * 1920) / SRC_W).clamp(0, 1920 - cw);
        let y0 = ((c0.y * 1080) / SRC_H).clamp(0, 1080 - ch);

        let crop_expr = if clip.reframe == ReframePreset::PanTrack && x0 != x1 {
            let dur_s = clip.duration_ms / 1000;
            let dur_ms = clip.duration_ms % 1000;
            let dx = x1 - x0;
            format!("crop={cw}:{ch}:{x0}+({dx})*t/{dur_s}.{dur_ms:03}:{y0}")
        } else {
            format!("crop={cw}:{ch}:{x0}:{y0}")
        };

        let eq = ffmpeg_eq_filter(clip.look);
        let (fg_col, bg_col) = ffmpeg_template_colors(clip.template);
        let (hook_y, cap_y) = ffmpeg_position_y(clip.position);
        let hook_esc = escape_ffmpeg_text(&clip.hook_text);
        let cap_esc = escape_ffmpeg_text(&clip.caption_text);

        out.push_str(&format!(
            "    [{i}:v]{crop_expr},scale=1080:1920:flags=lanczos,{eq},\
drawtext=fontfile='$FONT':text='{hook_esc}':fontsize=64:fontcolor={fg_col}:box=1:boxcolor={bg_col}:boxborderw=22:x=(w-text_w)/2:y={hook_y},\
drawtext=fontfile='$FONT':text='{cap_esc}':fontsize=36:fontcolor=0xF1F5F9:box=1:boxcolor=0x0A0E18@0.82:boxborderw=14:x=(w-text_w)/2:y={cap_y},setsar=1[v{i}];\n"
        ));
    }

    let n = project.clips.len();
    out.push_str("    ");
    for i in 0..n {
        out.push_str(&format!("[v{i}]"));
    }
    out.push_str(&format!(
        "concat=n={n}:v=1:a=0,format=yuv420p[vout]\n  \" \\\n"
    ));
    out.push_str("  -map \"[vout]\" -c:v libx264 -preset medium -crf 18 -movflags +faststart \"$OUT_MP4\"\n");
    out.push_str("echo \"Rendered $OUT_MP4 (1080x1920 9:16 vertical)\"\n");
    out
}

// ============================================================================
// Lossless `.reel.json` Pure-Integer JSON Serializer & Parser
// ============================================================================

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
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
    out
}

pub fn serialize_project_json(project: &ReelProject) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"format\": \"freemodos-reelstudio-v1\",\n");
    out.push_str(&format!("  \"title\": {},\n", escape_json_str(&project.title)));
    out.push_str(&format!("  \"bpm\": {},\n", project.bpm));
    out.push_str(&format!("  \"beat_snap\": {},\n", project.beat_snap));
    out.push_str(&format!(
        "  \"safe_zone\": {},\n",
        escape_json_str(project.safe_zone.key())
    ));
    out.push_str(&format!("  \"loop_playback\": {},\n", project.loop_playback));
    out.push_str("  \"clips\": [\n");
    for (i, clip) in project.clips.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", clip.id));
        out.push_str(&format!("      \"name\": {},\n", escape_json_str(&clip.name)));
        out.push_str(&format!(
            "      \"scene\": {},\n",
            escape_json_str(clip.scene.key())
        ));
        out.push_str(&format!("      \"duration_ms\": {},\n", clip.duration_ms));
        out.push_str(&format!("      \"pan_x\": {},\n", clip.pan_x));
        out.push_str(&format!("      \"pan_y\": {},\n", clip.pan_y));
        out.push_str(&format!("      \"zoom_pct\": {},\n", clip.zoom_pct));
        out.push_str(&format!(
            "      \"reframe\": {},\n",
            escape_json_str(clip.reframe.key())
        ));
        out.push_str(&format!(
            "      \"look\": {},\n",
            escape_json_str(clip.look.key())
        ));
        out.push_str(&format!(
            "      \"hook_text\": {},\n",
            escape_json_str(&clip.hook_text)
        ));
        out.push_str(&format!(
            "      \"caption_text\": {},\n",
            escape_json_str(&clip.caption_text)
        ));
        out.push_str(&format!(
            "      \"template\": {},\n",
            escape_json_str(clip.template.key())
        ));
        out.push_str(&format!(
            "      \"position\": {}\n",
            escape_json_str(clip.position.key())
        ));
        if i + 1 < project.clips.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Minimal dependency-free JSON parser for `.reel.json` (pure integer, zero floats).
struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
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

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&ch) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", ch as char, self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("JSON unterminated escape"));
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
                // Multi-byte UTF-8 sequence
                let start = self.pos - 1;
                let rest = core::str::from_utf8(&self.bytes[start..])
                    .map_err(|_| String::from("JSON invalid UTF-8"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("JSON EOF"))?;
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err(String::from("JSON unterminated string"))
    }

    fn parse_i64(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let slice = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("JSON bad int"))?;
        slice
            .parse::<i64>()
            .map_err(|_| format!("JSON invalid integer '{slice}'"))
    }

    fn parse_bool(&mut self) -> Result<bool, String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Ok(true)
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Ok(false)
        } else {
            Err(format!("JSON expected bool at byte {}", self.pos))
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
                loop {
                    if self.peek() == Some(b'}') {
                        self.pos += 1;
                        return Ok(());
                    }
                    let _ = self.parse_string()?;
                    self.expect(b':')?;
                    self.skip_value()?;
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        self.expect(b'}')?;
                        return Ok(());
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                loop {
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        return Ok(());
                    }
                    self.skip_value()?;
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        self.expect(b']')?;
                        return Ok(());
                    }
                }
            }
            Some(b't') | Some(b'f') => {
                let _ = self.parse_bool()?;
                Ok(())
            }
            Some(b'n') if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(())
            }
            Some(_) => {
                let _ = self.parse_i64()?;
                Ok(())
            }
            None => Err(String::from("JSON unexpected EOF")),
        }
    }
}

fn parse_clip_obj(cur: &mut JsonCursor<'_>, fallback_id: u32) -> Result<ReelClip, String> {
    cur.expect(b'{')?;
    let mut clip = ReelClip {
        id: fallback_id,
        name: format!("Clip {fallback_id}"),
        scene: SceneKind::BootHorizon,
        duration_ms: 2000,
        pan_x: 0,
        pan_y: 0,
        zoom_pct: 115,
        reframe: ReframePreset::AutoCenter,
        look: ColorLook::Vivid,
        hook_text: String::new(),
        caption_text: String::new(),
        template: TitleTemplate::ImpactYellow,
        position: TitlePosition::Top,
    };

    loop {
        if cur.peek() == Some(b'}') {
            cur.pos += 1;
            break;
        }
        let key = cur.parse_string()?;
        cur.expect(b':')?;
        match key.as_str() {
            "id" => clip.id = cur.parse_i64()?.clamp(1, u32::MAX as i64) as u32,
            "name" => clip.name = cur.parse_string()?,
            "scene" => {
                let s = cur.parse_string()?;
                if let Some(sc) = SceneKind::from_key(&s) {
                    clip.scene = sc;
                }
            }
            "duration_ms" => {
                clip.duration_ms = cur
                    .parse_i64()?
                    .clamp(MIN_CLIP_MS as i64, MAX_CLIP_MS as i64)
                    as u32;
            }
            "pan_x" => clip.pan_x = cur.parse_i64()?.clamp(PAN_X_MIN as i64, PAN_X_MAX as i64) as i32,
            "pan_y" => clip.pan_y = cur.parse_i64()?.clamp(PAN_Y_MIN as i64, PAN_Y_MAX as i64) as i32,
            "zoom_pct" => clip.zoom_pct = cur.parse_i64()?.clamp(ZOOM_MIN as i64, ZOOM_MAX as i64) as i32,
            "reframe" => {
                let s = cur.parse_string()?;
                if let Some(r) = ReframePreset::from_key(&s) {
                    clip.reframe = r;
                }
            }
            "look" => {
                let s = cur.parse_string()?;
                if let Some(l) = ColorLook::from_key(&s) {
                    clip.look = l;
                }
            }
            "hook_text" => clip.hook_text = cur.parse_string()?,
            "caption_text" => clip.caption_text = cur.parse_string()?,
            "template" => {
                let s = cur.parse_string()?;
                if let Some(t) = TitleTemplate::from_key(&s) {
                    clip.template = t;
                }
            }
            "position" => {
                let s = cur.parse_string()?;
                if let Some(p) = TitlePosition::from_key(&s) {
                    clip.position = p;
                }
            }
            _ => cur.skip_value()?,
        }
        if cur.peek() == Some(b',') {
            cur.pos += 1;
        } else {
            cur.expect(b'}')?;
            break;
        }
    }
    Ok(clip)
}

pub fn parse_project_json(raw: &str) -> Result<ReelProject, String> {
    let mut cur = JsonCursor::new(raw);
    cur.expect(b'{')?;

    let mut title = String::from("Loaded Reel");
    let mut bpm: u16 = 128;
    let mut beat_snap = true;
    let mut safe_zone = SafeZone::YouTubeShorts;
    let mut loop_playback = true;
    let mut clips: Vec<ReelClip> = Vec::new();

    loop {
        if cur.peek() == Some(b'}') {
            break;
        }
        let key = cur.parse_string()?;
        cur.expect(b':')?;
        match key.as_str() {
            "title" => title = cur.parse_string()?,
            "bpm" => bpm = cur.parse_i64()?.clamp(60, 220) as u16,
            "beat_snap" => beat_snap = cur.parse_bool()?,
            "safe_zone" => {
                let s = cur.parse_string()?;
                if let Some(sz) = SafeZone::from_key(&s) {
                    safe_zone = sz;
                }
            }
            "loop_playback" => loop_playback = cur.parse_bool()?,
            "clips" => {
                cur.expect(b'[')?;
                let mut idx: u32 = 1;
                loop {
                    if cur.peek() == Some(b']') {
                        cur.pos += 1;
                        break;
                    }
                    let clip = parse_clip_obj(&mut cur, idx)?;
                    if clips.len() < MAX_CLIPS {
                        clips.push(clip);
                    }
                    idx += 1;
                    if cur.peek() == Some(b',') {
                        cur.pos += 1;
                    } else {
                        cur.expect(b']')?;
                        break;
                    }
                }
            }
            _ => cur.skip_value()?,
        }
        if cur.peek() == Some(b',') {
            cur.pos += 1;
        } else {
            cur.expect(b'}')?;
            break;
        }
    }

    if clips.is_empty() {
        return Err(String::from("Project contains no clips"));
    }
    let next_clip_id = clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    Ok(ReelProject {
        title,
        bpm,
        beat_snap,
        safe_zone,
        loop_playback,
        clips,
        next_clip_id,
    })
}
