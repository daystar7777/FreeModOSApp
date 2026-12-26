//! RetroSFX — Industry-standard PCM WAV export (`studio_io::encode_wav_mono_i16`)
//! and Bfxr-compatible `.sfx.json` Patch Bank serialization / parsing (pure integer, zero floats).

use alloc::{format, string::String, vec::Vec};
use studio_io::encode_wav_mono_i16;

use crate::model::{SfxPatch, SynthParams, Waveform, MAX_PATCHES, SAMPLE_RATE};

/// Sanitize a patch name into a clean lowercase ASCII filename stem (e.g. `"Plasma Laser"` -> `"plasma_laser"`).
pub fn sanitize_filename_stem(name: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in name.chars() {
        let lc = ch.to_ascii_lowercase();
        if lc.is_ascii_alphanumeric() {
            out.push(lc);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
        if out.len() >= 32 {
            break;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        String::from("patch")
    } else {
        out
    }
}

/// Canonical WAV output path for a patch (`/home/sfx_<name>.wav`).
pub fn wav_path_for_patch(name: &str) -> String {
    format!("/home/sfx_{}.wav", sanitize_filename_stem(name))
}

/// Encode mono 16-bit 22,050 Hz PCM into a standard RIFF WAVE file via `studio-io`.
pub fn encode_patch_wav(pcm: &[i16]) -> Vec<u8> {
    encode_wav_mono_i16(pcm, SAMPLE_RATE)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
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

/// Serialize a full SFX bank into Bfxr-compatible `.sfx.json` (100% pure integer fields).
pub fn serialize_bank_json(patches: &[SfxPatch], selected: usize) -> String {
    let mut out = String::with_capacity(512 + patches.len() * 340);
    out.push_str("{\n");
    out.push_str("  \"format\": \"retrosfx-bfxr-v1\",\n");
    out.push_str("  \"app\": \"RetroSFX\",\n");
    out.push_str("  \"version\": \"0.1.0\",\n");
    out.push_str(&format!("  \"sample_rate\": {SAMPLE_RATE},\n"));
    out.push_str(&format!(
        "  \"selected\": {},\n",
        selected.min(patches.len().saturating_sub(1))
    ));
    out.push_str("  \"patches\": [\n");
    for (i, patch) in patches.iter().enumerate() {
        let p = patch.params.clamped();
        let comma = if i + 1 < patches.len() { "," } else { "" };
        out.push_str("    {\n");
        out.push_str(&format!("      \"name\": \"{}\",\n", json_escape(&patch.name)));
        out.push_str(&format!("      \"tag\": \"{}\",\n", json_escape(&patch.tag)));
        out.push_str(&format!("      \"synth_type\": \"Bfxr\",\n"));
        out.push_str(&format!("      \"waveType\": {},\n", p.waveform.index()));
        out.push_str(&format!("      \"waveform\": \"{}\",\n", p.waveform.json_name()));
        out.push_str(&format!("      \"attack_ms\": {},\n", p.attack_ms));
        out.push_str(&format!("      \"sustain_ms\": {},\n", p.sustain_ms));
        out.push_str(&format!("      \"punch_pct\": {},\n", p.punch_pct));
        out.push_str(&format!("      \"decay_ms\": {},\n", p.decay_ms));
        out.push_str(&format!("      \"base_freq_hz\": {},\n", p.base_freq_hz));
        out.push_str(&format!("      \"freq_slide\": {},\n", p.freq_slide));
        out.push_str(&format!("      \"vibrato_depth\": {},\n", p.vibrato_depth));
        out.push_str(&format!("      \"arp_step\": {},\n", p.arp_step));
        out.push_str(&format!("      \"duty_pct\": {},\n", p.duty_pct));
        out.push_str(&format!("      \"lp_cutoff_pct\": {},\n", p.lp_cutoff_pct));
        out.push_str(&format!("      \"bitcrush_bits\": {},\n", p.bitcrush_bits));
        out.push_str(&format!("      \"gain_pct\": {},\n", p.gain_pct));
        out.push_str(&format!("      \"seed\": {}\n", p.seed));
        out.push_str(&format!("    }}{comma}\n"));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ============================================================================
// Minimal zero-float `no_std` JSON parser for `.sfx.json`
// ============================================================================

struct JsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonScanner<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos).copied() == Some(expected) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("Expected '{}' at byte {}", expected as char, self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape in JSON string"));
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
                let mut end = self.pos;
                while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                    end += 1;
                }
                if let Ok(s) = core::str::from_utf8(&self.bytes[start..end]) {
                    out.push_str(s);
                }
                self.pos = end;
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_i64(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("Expected integer at byte {start}"));
        }
        // Skip optional decimal fraction if any external Bfxr tool wrote one
        let int_str = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 number"))?;
        let val = int_str
            .parse::<i64>()
            .map_err(|_| String::from("Integer overflow in JSON"))?;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        Ok(val)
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
                    self.expect_byte(b':')?;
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
            Some(b'-') | Some(b'0'..=b'9') => {
                let _ = self.parse_i64()?;
                Ok(())
            }
            Some(b't') | Some(b'f') | Some(b'n') => {
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
                    self.pos += 1;
                }
                Ok(())
            }
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn parse_patch_object(&mut self) -> Result<SfxPatch, String> {
        self.expect_byte(b'{')?;
        let mut name = String::from("Imported Patch");
        let mut tag = String::from("SFX");
        let mut params = SynthParams {
            waveform: Waveform::Square,
            attack_ms: 0,
            sustain_ms: 100,
            punch_pct: 30,
            decay_ms: 200,
            base_freq_hz: 440,
            freq_slide: 0,
            vibrato_depth: 0,
            arp_step: 0,
            duty_pct: 50,
            lp_cutoff_pct: 100,
            bitcrush_bits: 16,
            gain_pct: 80,
            seed: 0x5A17_C0DE,
        };

        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(SfxPatch::new(&name, &tag, params));
        }

        loop {
            let key = self.parse_string()?;
            self.expect_byte(b':')?;
            match key.as_str() {
                "name" => name = self.parse_string()?,
                "tag" => tag = self.parse_string()?,
                "waveform" => {
                    let s = self.parse_string()?;
                    if let Some(wf) = Waveform::from_json_name(&s) {
                        params.waveform = wf;
                    }
                }
                "waveType" => {
                    let v = self.parse_i64()?;
                    params.waveform = Waveform::from_index(v.clamp(0, 4) as usize);
                }
                "attack_ms" | "attackTimeMs" => params.attack_ms = self.parse_i64()? as i32,
                "sustain_ms" | "sustainTimeMs" => params.sustain_ms = self.parse_i64()? as i32,
                "punch_pct" | "sustainPunchPct" => params.punch_pct = self.parse_i64()? as i32,
                "decay_ms" | "decayTimeMs" => params.decay_ms = self.parse_i64()? as i32,
                "base_freq_hz" | "frequencyHz" => params.base_freq_hz = self.parse_i64()? as i32,
                "freq_slide" | "frequencySlide" => params.freq_slide = self.parse_i64()? as i32,
                "vibrato_depth" | "vibratoDepth" => params.vibrato_depth = self.parse_i64()? as i32,
                "arp_step" | "changeAmountSt" => params.arp_step = self.parse_i64()? as i32,
                "duty_pct" | "squareDutyPct" => params.duty_pct = self.parse_i64()? as i32,
                "lp_cutoff_pct" | "lpFilterCutoffPct" => params.lp_cutoff_pct = self.parse_i64()? as i32,
                "bitcrush_bits" | "bitcrushBits" => params.bitcrush_bits = self.parse_i64()? as i32,
                "gain_pct" | "masterVolumePct" => params.gain_pct = self.parse_i64()? as i32,
                "seed" => params.seed = (self.parse_i64()?.max(1)) as u32,
                _ => self.skip_value()?,
            }
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("Expected ',' or '}' in patch object")),
            }
        }

        if name.trim().is_empty() {
            name = String::from("Untitled SFX");
        }
        if tag.trim().is_empty() {
            tag = String::from("SFX");
        }
        Ok(SfxPatch::new(&name, &tag, params))
    }
}

/// Parse a `.sfx.json` patch bank file, returning `(patches, selected_index)`.
pub fn parse_bank_json(text: &str) -> Result<(Vec<SfxPatch>, usize), String> {
    let mut sc = JsonScanner::new(text);
    sc.expect_byte(b'{')?;
    let mut patches: Vec<SfxPatch> = Vec::new();
    let mut selected: usize = 0;

    if sc.peek() == Some(b'}') {
        return Err(String::from("Empty SFX bank JSON"));
    }

    loop {
        let key = sc.parse_string()?;
        sc.expect_byte(b':')?;
        match key.as_str() {
            "selected" => {
                selected = sc.parse_i64()?.max(0) as usize;
            }
            "patches" => {
                sc.expect_byte(b'[')?;
                if sc.peek() != Some(b']') {
                    loop {
                        let patch = sc.parse_patch_object()?;
                        if patches.len() < MAX_PATCHES {
                            patches.push(patch);
                        }
                        match sc.peek() {
                            Some(b',') => sc.pos += 1,
                            Some(b']') => {
                                sc.pos += 1;
                                break;
                            }
                            _ => return Err(String::from("Malformed patches array")),
                        }
                    }
                } else {
                    sc.pos += 1;
                }
            }
            _ => sc.skip_value()?,
        }
        match sc.peek() {
            Some(b',') => sc.pos += 1,
            Some(b'}') => break,
            _ => return Err(String::from("Malformed root JSON object")),
        }
    }

    if patches.is_empty() {
        return Err(String::from("No patches found in .sfx.json"));
    }
    let clamped_sel = selected.min(patches.len() - 1);
    Ok((patches, clamped_sel))
}
