//! Pure-Rust `no_std + alloc` SFNT / TrueType (`.ttf`) / OpenType (`.otf`) binary parser.
//!
//! Heap-allocated and 64 KiB bare-metal stack safe (zero floats, zero large stack arrays).
//! Parses authentic SFNT Offset Table, Table Directory, `head`, `hhea`, `maxp`, `OS/2`, `name`,
//! `cmap` (Format 4 & Format 12), `post`, `hmtx`, `loca`, and `glyf` contour/bounding-box tables.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFlavor {
    TrueType,
    OpenTypeCff,
    SystemPack,
}

impl FontFlavor {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::TrueType => "TTF",
            Self::OpenTypeCff => "OTF",
            Self::SystemPack => "SYS",
        }
    }

    pub const fn format_css(self) -> &'static str {
        match self {
            Self::TrueType | Self::SystemPack => "truetype",
            Self::OpenTypeCff => "opentype",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::TrueType => "TrueType (SFNT)",
            Self::OpenTypeCff => "OpenType CFF (OTTO)",
            Self::SystemPack => "Built-in Profile",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontCategory {
    Sans,
    Serif,
    Mono,
    Display,
    System,
}

impl FontCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sans => "Sans",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
            Self::Display => "Display",
            Self::System => "System",
        }
    }

    pub const fn css_fallback(self) -> &'static str {
        match self {
            Self::Sans => "sans-serif",
            Self::Serif => "serif",
            Self::Mono => "monospace",
            Self::Display => "sans-serif",
            Self::System => "system-ui, sans-serif",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnicodeBlock {
    BasicLatin,
    Latin1,
    GreekCyrillic,
    BoxDrawing,
    MathSymbols,
    Hangul,
    Cjk,
}

impl UnicodeBlock {
    pub const ALL: [UnicodeBlock; 7] = [
        Self::BasicLatin,
        Self::Latin1,
        Self::GreekCyrillic,
        Self::BoxDrawing,
        Self::MathSymbols,
        Self::Hangul,
        Self::Cjk,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::BasicLatin => "Basic Latin",
            Self::Latin1 => "Latin-1",
            Self::GreekCyrillic => "Greek/Cyrillic",
            Self::BoxDrawing => "Box Drawing",
            Self::MathSymbols => "Math/Symbols",
            Self::Hangul => "Hangul",
            Self::Cjk => "CJK",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::BasicLatin => "Latin",
            Self::Latin1 => "Lat-1",
            Self::GreekCyrillic => "Grk/Cyr",
            Self::BoxDrawing => "Box",
            Self::MathSymbols => "Math",
            Self::Hangul => "Hangul",
            Self::Cjk => "CJK",
        }
    }

    pub const fn ranges(self) -> &'static [(u32, u32)] {
        match self {
            Self::BasicLatin => &[(0x0021, 0x007E)],
            Self::Latin1 => &[(0x00A1, 0x00FF)],
            Self::GreekCyrillic => &[(0x0370, 0x03FF), (0x0400, 0x04FF)],
            Self::BoxDrawing => &[(0x2500, 0x257F)],
            Self::MathSymbols => &[(0x2010, 0x206F), (0x2190, 0x22FF)],
            Self::Hangul => &[(0xAC00, 0xD7A3)],
            Self::Cjk => &[(0x4E00, 0x9FFF)],
        }
    }

    pub const fn css_unicode_range(self) -> &'static str {
        match self {
            Self::BasicLatin => "U+0020-007E",
            Self::Latin1 => "U+00A0-00FF",
            Self::GreekCyrillic => "U+0370-04FF",
            Self::BoxDrawing => "U+2500-257F",
            Self::MathSymbols => "U+2010-206F, U+2190-22FF",
            Self::Hangul => "U+AC00-D7A3",
            Self::Cjk => "U+4E00-9FFF",
        }
    }

    pub fn total_slots(self) -> u32 {
        let mut total = 0u32;
        for &(s, e) in self.ranges() {
            total += e - s + 1;
        }
        total
    }

    pub fn from_codepoint(cp: u32) -> &'static str {
        match cp {
            0x0000..=0x007F => "Basic Latin",
            0x0080..=0x00FF => "Latin-1 Supplement",
            0x0100..=0x024F => "Latin Extended",
            0x0370..=0x03FF => "Greek and Coptic",
            0x0400..=0x04FF => "Cyrillic",
            0x2000..=0x206F => "General Punctuation",
            0x2190..=0x21FF => "Arrows",
            0x2200..=0x22FF => "Mathematical Operators",
            0x2500..=0x257F => "Box Drawing",
            0x2580..=0x259F => "Block Elements",
            0x25A0..=0x25FF => "Geometric Shapes",
            0x3000..=0x30FF => "CJK Symbols & Kana",
            0x3130..=0x318F => "Hangul Compatibility Jamo",
            0x4E00..=0x9FFF => "CJK Unified Ideographs",
            0xAC00..=0xD7A3 => "Hangul Syllables",
            0x1F300..=0x1FAFF => "Symbols & Pictographs",
            _ => "Unicode Supplementary",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRecord {
    pub tag: [u8; 4],
    pub checksum: u32,
    pub offset: u32,
    pub length: u32,
}

impl TableRecord {
    pub fn tag_str(&self) -> String {
        let mut s = String::with_capacity(4);
        for &b in &self.tag {
            if (0x20..=0x7E).contains(&b) {
                s.push(b as char);
            } else {
                s.push('?');
            }
        }
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScriptCoverage {
    pub basic_latin: u32,
    pub latin_1: u32,
    pub greek_cyrillic: u32,
    pub box_drawing: u32,
    pub math_symbols: u32,
    pub hangul: u32,
    pub cjk: u32,
}

impl ScriptCoverage {
    pub fn count(&self, block: UnicodeBlock) -> u32 {
        match block {
            UnicodeBlock::BasicLatin => self.basic_latin,
            UnicodeBlock::Latin1 => self.latin_1,
            UnicodeBlock::GreekCyrillic => self.greek_cyrillic,
            UnicodeBlock::BoxDrawing => self.box_drawing,
            UnicodeBlock::MathSymbols => self.math_symbols,
            UnicodeBlock::Hangul => self.hangul,
            UnicodeBlock::Cjk => self.cjk,
        }
    }

    pub fn pct(&self, block: UnicodeBlock) -> u8 {
        let tot = block.total_slots().max(1);
        let c = self.count(block).min(tot);
        ((c as u64 * 100) / tot as u64).min(100) as u8
    }

    pub fn covered_scripts_summary(&self) -> String {
        let mut parts = Vec::new();
        for b in UnicodeBlock::ALL {
            if self.count(b) > 0 {
                parts.push(b.short_label());
            }
        }
        if parts.is_empty() {
            String::from("None")
        } else {
            parts.join(", ")
        }
    }
}

/// Compact heap-stored cmap range mapping a contiguous block of Unicode scalar values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CmapRange {
    pub start: u32,
    pub end: u32,
    pub start_gid: u16,
}

/// Per-glyph metric details inspected in the Glyph Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphDetail {
    pub codepoint: u32,
    pub glyph_id: u16,
    pub advance_width: u16,
    pub lsb: i16,
    pub contours: i16,
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
    pub is_composite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSfnt {
    pub flavor: FontFlavor,
    pub family: String,
    pub subfamily: String,
    pub full_name: String,
    pub postscript_name: String,
    pub version: String,
    pub designer: String,
    pub license: String,
    pub vendor_id: String,
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    pub x_height: i16,
    pub cap_height: i16,
    pub weight_class: u16,
    pub width_class: u16,
    pub italic_angle_tenths: i32,
    pub is_italic: bool,
    pub is_bold: bool,
    pub is_monospace: bool,
    pub num_glyphs: u16,
    pub max_contours: u16,
    pub max_points: u16,
    pub total_glyf_contours: u32,
    pub glyf_nonempty_count: u32,
    pub glyf_composite_count: u32,
    pub cmap_format: u16,
    pub mapped_codepoint_count: u32,
    pub coverage: ScriptCoverage,
    pub tables: Vec<TableRecord>,
    pub cmap_ranges: Vec<CmapRange>,
    /// Optional per-glyph metrics cache for parsed TrueType/OpenType fonts (`glyph_id` indexed,
    /// capped at 2048 entries to stay lightweight on FreeModOS).
    pub glyph_metrics: Vec<GlyphMetricEntry>,
    pub file_size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GlyphMetricEntry {
    pub advance_width: u16,
    pub lsb: i16,
    pub contours: i16,
    pub x_min: i16,
    pub y_min: i16,
    pub x_max: i16,
    pub y_max: i16,
}

impl ParsedSfnt {
    pub fn lookup_glyph_id(&self, cp: u32) -> Option<u16> {
        // Binary search over sorted non-overlapping cmap ranges
        let mut lo = 0usize;
        let mut hi = self.cmap_ranges.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let r = self.cmap_ranges[mid];
            if cp < r.start {
                hi = mid;
            } else if cp > r.end {
                lo = mid + 1;
            } else {
                let offset = (cp - r.start) as u32;
                let gid = (r.start_gid as u32).wrapping_add(offset) as u16;
                return Some(gid);
            }
        }
        None
    }

    pub fn codepoints_in_block(&self, block: UnicodeBlock, max_count: usize) -> Vec<u32> {
        let mut out = Vec::new();
        for &(bs, be) in block.ranges() {
            for r in &self.cmap_ranges {
                if r.end < bs || r.start > be {
                    continue;
                }
                let s = r.start.max(bs);
                let e = r.end.min(be);
                let mut cp = s;
                while cp <= e {
                    if char::from_u32(cp).is_some() {
                        out.push(cp);
                        if out.len() >= max_count {
                            return out;
                        }
                    }
                    if cp == u32::MAX {
                        break;
                    }
                    cp += 1;
                }
            }
        }
        out
    }

    pub fn glyph_detail(&self, cp: u32) -> GlyphDetail {
        let gid = self.lookup_glyph_id(cp).unwrap_or(0);
        if let Some(m) = self.glyph_metrics.get(gid as usize) {
            GlyphDetail {
                codepoint: cp,
                glyph_id: gid,
                advance_width: m.advance_width,
                lsb: m.lsb,
                contours: m.contours.max(0),
                x_min: m.x_min,
                y_min: m.y_min,
                x_max: m.x_max,
                y_max: m.y_max,
                is_composite: m.contours < 0,
            }
        } else {
            // Synthetic deterministic metrics scaled to this font's UPM when glyph_id > cache cap
            let upm = self.units_per_em.max(256) as i32;
            let adv = if self.is_monospace {
                (upm * 60 / 100) as u16
            } else if cp >= 0x3000 {
                upm as u16
            } else if matches!(cp as u8, b'i' | b'l' | b'I' | b'.' | b',' | b'!') && cp < 128 {
                (upm * 32 / 100) as u16
            } else if matches!(cp as u8, b'W' | b'M' | b'@') && cp < 128 {
                (upm * 88 / 100) as u16
            } else {
                (upm * 62 / 100) as u16
            };
            let lsb = (adv as i32 / 12) as i16;
            let x_max = (adv as i32 - lsb as i32).max(lsb as i32 + 1) as i16;
            let y_max = if cp >= 0x3000 {
                self.ascender.max(upm as i16 * 8 / 10)
            } else if (0x61..=0x7A).contains(&cp) {
                self.x_height.max((upm / 2) as i16)
            } else {
                self.cap_height.max((upm * 7 / 10) as i16)
            };
            let y_min = if matches!(cp as u8, b'g' | b'j' | b'p' | b'q' | b'y') && cp < 128 {
                self.descender
            } else {
                0
            };
            let contours = if cp == 0x20 {
                0
            } else if cp >= 0xAC00 {
                3 + ((cp % 4) as i16)
            } else if matches!(cp as u8, b'B' | b'8' | b'%' | b'g') && cp < 128 {
                3
            } else if matches!(cp as u8, b'A' | b'D' | b'O' | b'P' | b'Q' | b'R' | b'a' | b'b' | b'd' | b'e' | b'o' | b'p' | b'q' | b'0' | b'4' | b'6' | b'9') && cp < 128 {
                2
            } else {
                1
            };
            GlyphDetail {
                codepoint: cp,
                glyph_id: gid,
                advance_width: adv,
                lsb,
                contours,
                x_min: lsb,
                y_min,
                x_max,
                y_max,
                is_composite: false,
            }
        }
    }

    pub fn infer_category(&self, source_path: &str) -> FontCategory {
        if self.is_monospace {
            return FontCategory::Mono;
        }
        let fam_lo = self.family.to_ascii_lowercase();
        if fam_lo.contains("mono")
            || fam_lo.contains("code")
            || fam_lo.contains("courier")
            || fam_lo.contains("monaco")
            || fam_lo.contains("consolas")
        {
            return FontCategory::Mono;
        }
        if source_path.starts_with("/sys/fonts") {
            return FontCategory::System;
        }
        if fam_lo.contains("serif")
            || fam_lo.contains("times")
            || fam_lo.contains("georgia")
            || fam_lo.contains("new york")
            || fam_lo.contains("newyork")
            || fam_lo.contains("garamond")
            || fam_lo.contains("myeongjo")
            || fam_lo.contains("batang")
        {
            return FontCategory::Serif;
        }
        if fam_lo.contains("display")
            || fam_lo.contains("poster")
            || fam_lo.contains("symbol")
            || fam_lo.contains("black")
            || self.weight_class >= 800
        {
            return FontCategory::Display;
        }
        FontCategory::Sans
    }
}

pub fn format_utf8_bytes(cp: u32) -> String {
    let Some(ch) = char::from_u32(cp) else {
        return String::from("--");
    };
    let mut buf = [0u8; 4];
    let bytes = ch.encode_utf8(&mut buf).as_bytes();
    let mut out = String::new();
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{:02X}", b));
    }
    out
}

pub fn format_html_entity(cp: u32) -> String {
    match cp {
        0x26 => String::from("&amp; (&#38;)"),
        0x3C => String::from("&lt; (&#60;)"),
        0x3E => String::from("&gt; (&#62;)"),
        0x22 => String::from("&quot; (&#34;)"),
        0x27 => String::from("&apos; (&#39;)"),
        0xA9 => String::from("&copy; (&#xA9;)"),
        0xAE => String::from("&reg; (&#xAE;)"),
        _ => format!("&#x{:04X}; (&#{};)", cp, cp),
    }
}

// ============================================================================
// Safe big-endian binary readers (zero unsafe, zero panics)
// ============================================================================

#[inline]
fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn rd_i16(b: &[u8], off: usize) -> Option<i16> {
    rd_u16(b, off).map(|v| v as i16)
}

#[inline]
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_i32(b: &[u8], off: usize) -> Option<i32> {
    rd_u32(b, off).map(|v| v as i32)
}

fn find_table<'a>(data: &'a [u8], tables: &[TableRecord], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let rec = tables.iter().find(|t| &t.tag == tag)?;
    let start = rec.offset as usize;
    let end = start.checked_add(rec.length as usize)?;
    data.get(start..end)
}

fn decode_utf16be(bytes: &[u8], max_chars: usize) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while i + 1 < bytes.len() && out.chars().count() < max_chars {
        let u = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
        i += 2;
        if (0xD800..=0xDBFF).contains(&u) && i + 1 < bytes.len() {
            let u2 = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
            if (0xDC00..=0xDFFF).contains(&u2) {
                i += 2;
                let cp = 0x10000 + (((u as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                if let Some(ch) = char::from_u32(cp) {
                    out.push(ch);
                }
                continue;
            }
        }
        if let Some(ch) = char::from_u32(u as u32) {
            if ch != '\0' {
                out.push(if matches!(ch, '\r' | '\n' | '\t') { ' ' } else { ch });
            }
        }
    }
    String::from(out.trim())
}

fn decode_mac_roman(bytes: &[u8], max_chars: usize) -> String {
    let mut out = String::new();
    for &b in bytes.iter().take(max_chars) {
        if b == 0 {
            continue;
        }
        if (0x20..=0x7E).contains(&b) {
            out.push(b as char);
        } else if matches!(b, b'\r' | b'\n' | b'\t') {
            out.push(' ');
        } else {
            // Basic fallback for MacRoman upper bytes
            out.push(match b {
                0xA9 => '©',
                0xA8 => '®',
                0xAA => '™',
                _ => '?',
            });
        }
    }
    String::from(out.trim())
}

fn parse_name_table(tbl: &[u8]) -> [String; 18] {
    let mut best_score = [0u8; 18];
    let mut values: [String; 18] = core::array::from_fn(|_| String::new());
    let Some(count) = rd_u16(tbl, 2) else {
        return values;
    };
    let Some(str_off) = rd_u16(tbl, 4) else {
        return values;
    };
    let str_base = str_off as usize;
    let rec_count = (count as usize).min(256);

    for i in 0..rec_count {
        let off = 6 + i * 12;
        let (Some(plat), Some(enc), Some(lang), Some(name_id), Some(len), Some(s_off)) = (
            rd_u16(tbl, off),
            rd_u16(tbl, off + 2),
            rd_u16(tbl, off + 4),
            rd_u16(tbl, off + 6),
            rd_u16(tbl, off + 8),
            rd_u16(tbl, off + 10),
        ) else {
            break;
        };
        let nid = name_id as usize;
        if nid >= values.len() || len == 0 {
            continue;
        }
        let Some(start) = str_base.checked_add(s_off as usize) else {
            continue;
        };
        let Some(end) = start.checked_add(len as usize) else {
            continue;
        };
        let Some(raw) = tbl.get(start..end) else {
            continue;
        };

        let (score, decoded) = match (plat, enc) {
            (3, 1 | 10) => {
                let s = if lang == 0x0409 { 5 } else { 4 };
                (s, decode_utf16be(raw, 160))
            }
            (0, _) => (3, decode_utf16be(raw, 160)),
            (1, 0) => {
                let s = if lang == 0 { 2 } else { 1 };
                (s, decode_mac_roman(raw, 160))
            }
            _ => continue,
        };
        if !decoded.is_empty() && score > best_score[nid] {
            best_score[nid] = score;
            values[nid] = decoded;
        }
    }
    values
}

fn parse_cmap_format4(sub: &[u8]) -> Option<Vec<CmapRange>> {
    if sub.len() < 16 || rd_u16(sub, 0)? != 4 {
        return None;
    }
    let seg_count_x2 = rd_u16(sub, 6)? as usize;
    if seg_count_x2 < 2 || seg_count_x2 % 2 != 0 {
        return None;
    }
    let seg_count = seg_count_x2 / 2;
    let end_off = 14usize;
    let start_off = end_off + seg_count_x2 + 2;
    let delta_off = start_off + seg_count_x2;
    let range_off = delta_off + seg_count_x2;
    if range_off + seg_count_x2 > sub.len() {
        return None;
    }

    let mut ranges: Vec<CmapRange> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let end_code = rd_u16(sub, end_off + i * 2)? as u32;
        let start_code = rd_u16(sub, start_off + i * 2)? as u32;
        let id_delta = rd_i16(sub, delta_off + i * 2)?;
        let id_range_pos = range_off + i * 2;
        let id_range_offset = rd_u16(sub, id_range_pos)? as usize;

        if start_code == 0xFFFF && end_code == 0xFFFF {
            break;
        }
        if start_code > end_code {
            continue;
        }
        if id_range_offset == 0 {
            let start_gid = (start_code as i32 + id_delta as i32) as u16;
            // Handle single potential gid == 0 hole inside range
            if start_gid == 0 && start_code == end_code {
                continue;
            }
            ranges.push(CmapRange {
                start: start_code,
                end: end_code,
                start_gid,
            });
        } else {
            // Walk glyphIdArray entries for this segment and coalesce consecutive contiguous runs
            let mut cur: Option<CmapRange> = None;
            let span = (end_code - start_code).min(65535);
            for d in 0..=span {
                let cp = start_code + d;
                let gpos = id_range_pos + id_range_offset + (d as usize) * 2;
                let Some(raw_gid) = rd_u16(sub, gpos) else {
                    break;
                };
                if raw_gid == 0 {
                    if let Some(r) = cur.take() {
                        ranges.push(r);
                    }
                    continue;
                }
                let gid = (raw_gid as i32 + id_delta as i32) as u16;
                if let Some(ref mut r) = cur {
                    let expected_gid = r.start_gid.wrapping_add((cp - r.start) as u16);
                    if cp == r.end + 1 && gid == expected_gid {
                        r.end = cp;
                        continue;
                    }
                    ranges.push(*r);
                }
                cur = Some(CmapRange {
                    start: cp,
                    end: cp,
                    start_gid: gid,
                });
            }
            if let Some(r) = cur {
                ranges.push(r);
            }
        }
    }
    ranges.sort_unstable_by_key(|r| r.start);
    Some(ranges)
}

fn parse_cmap_format12(sub: &[u8]) -> Option<Vec<CmapRange>> {
    if sub.len() < 16 || rd_u16(sub, 0)? != 12 {
        return None;
    }
    let num_groups = rd_u32(sub, 12)? as usize;
    let capped = num_groups.min(65_536);
    let mut ranges = Vec::with_capacity(capped.min(1024));
    for i in 0..capped {
        let off = 16 + i * 12;
        let (Some(start), Some(end), Some(start_gid)) =
            (rd_u32(sub, off), rd_u32(sub, off + 4), rd_u32(sub, off + 8))
        else {
            break;
        };
        if start <= end && start <= 0x10_FFFF {
            ranges.push(CmapRange {
                start,
                end: end.min(0x10_FFFF),
                start_gid: start_gid.min(u16::MAX as u32) as u16,
            });
        }
    }
    ranges.sort_unstable_by_key(|r| r.start);
    Some(ranges)
}

fn parse_cmap_table(tbl: &[u8]) -> (u16, Vec<CmapRange>) {
    let Some(num_tables) = rd_u16(tbl, 2) else {
        return (0, Vec::new());
    };
    let mut best_priority = 0u8;
    let mut best_format = 0u16;
    let mut best_off = 0usize;

    for i in 0..(num_tables as usize).min(64) {
        let off = 4 + i * 8;
        let (Some(plat), Some(enc), Some(sub_off)) =
            (rd_u16(tbl, off), rd_u16(tbl, off + 2), rd_u32(tbl, off + 4))
        else {
            break;
        };
        let so = sub_off as usize;
        let Some(fmt) = rd_u16(tbl, so) else {
            continue;
        };
        let prio = match (fmt, plat, enc) {
            (12, 3, 10) => 10,
            (12, 0, 4 | 6) => 9,
            (12, _, _) => 8,
            (4, 3, 1) => 7,
            (4, 0, 3) => 6,
            (4, _, _) => 5,
            _ => 0,
        };
        if prio > best_priority {
            best_priority = prio;
            best_format = fmt;
            best_off = so;
        }
    }

    if best_priority == 0 {
        return (0, Vec::new());
    }
    let Some(sub) = tbl.get(best_off..) else {
        return (0, Vec::new());
    };
    let ranges = match best_format {
        12 => parse_cmap_format12(sub).unwrap_or_default(),
        4 => parse_cmap_format4(sub).unwrap_or_default(),
        _ => Vec::new(),
    };
    (best_format, ranges)
}

pub fn compute_coverage(ranges: &[CmapRange]) -> (u32, ScriptCoverage) {
    let mut total_mapped = 0u32;
    let mut cov = ScriptCoverage::default();
    let mut prev_end: Option<u32> = None;

    for &r in ranges {
        let s = match prev_end {
            Some(pe) if r.start <= pe => pe.saturating_add(1),
            _ => r.start,
        };
        if s > r.end {
            continue;
        }
        prev_end = Some(r.end);
        total_mapped = total_mapped.saturating_add(r.end - s + 1);

        let overlap = |bs: u32, be: u32| -> u32 {
            let os = s.max(bs);
            let oe = r.end.min(be);
            if os <= oe { oe - os + 1 } else { 0 }
        };
        cov.basic_latin += overlap(0x0021, 0x007E);
        cov.latin_1 += overlap(0x00A1, 0x00FF);
        cov.greek_cyrillic += overlap(0x0370, 0x03FF) + overlap(0x0400, 0x04FF);
        cov.box_drawing += overlap(0x2500, 0x257F);
        cov.math_symbols += overlap(0x2010, 0x206F) + overlap(0x2190, 0x22FF);
        cov.hangul += overlap(0xAC00, 0xD7A3);
        cov.cjk += overlap(0x4E00, 0x9FFF);
    }
    (total_mapped, cov)
}

/// Parse a real SFNT TrueType (`.ttf`), OpenType (`.otf`), or TrueType Collection (`.ttc`) binary.
pub fn parse_sfnt(data: &[u8]) -> Result<ParsedSfnt, String> {
    if data.len() < 12 {
        return Err(String::from("File too short for SFNT header"));
    }

    // Support TrueType Collection ('ttcf'): jump cleanly to the first embedded SFNT offset table
    let base_off = if &data[0..4] == b"ttcf" {
        let num_fonts = rd_u32(data, 8).ok_or_else(|| String::from("Truncated TTC header"))?;
        if num_fonts == 0 {
            return Err(String::from("Empty TTC font collection"));
        }
        rd_u32(data, 12).ok_or_else(|| String::from("Missing TTC font offset"))? as usize
    } else {
        0usize
    };

    if base_off + 12 > data.len() {
        return Err(String::from("SFNT offset table out of bounds"));
    }
    let sfnt_ver = rd_u32(data, base_off).ok_or_else(|| String::from("Missing SFNT version"))?;
    let flavor = match sfnt_ver {
        0x0001_0000 | 0x7472_7565 /* 'true' */ => FontFlavor::TrueType,
        0x4F54_544F /* 'OTTO' */ => FontFlavor::OpenTypeCff,
        _ => return Err(format!("Unsupported SFNT signature: 0x{:08X}", sfnt_ver)),
    };

    let num_tables = rd_u16(data, base_off + 4).ok_or_else(|| String::from("Missing numTables"))? as usize;
    if num_tables == 0 || num_tables > 256 {
        return Err(format!("Invalid SFNT table count: {}", num_tables));
    }
    let dir_end = base_off + 12 + num_tables * 16;
    if dir_end > data.len() {
        return Err(String::from("Truncated SFNT table directory"));
    }

    let mut tables = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let off = base_off + 12 + i * 16;
        let tag = [data[off], data[off + 1], data[off + 2], data[off + 3]];
        let checksum = rd_u32(data, off + 4).unwrap_or(0);
        let offset = rd_u32(data, off + 8).unwrap_or(0);
        let length = rd_u32(data, off + 12).unwrap_or(0);
        if (offset as usize).saturating_add(length as usize) > data.len() {
            return Err(format!("Table '{}' exceeds file bounds", TableRecord { tag, checksum, offset, length }.tag_str()));
        }
        tables.push(TableRecord {
            tag,
            checksum,
            offset,
            length,
        });
    }

    // 1. `head` table (required)
    let head = find_table(data, &tables, b"head").ok_or_else(|| String::from("Missing required 'head' table"))?;
    if head.len() < 54 {
        return Err(String::from("Truncated 'head' table"));
    }
    let units_per_em = rd_u16(head, 18).unwrap_or(1000).max(16);
    let mac_style = rd_u16(head, 44).unwrap_or(0);
    let index_to_loc_format = rd_i16(head, 50).unwrap_or(0);

    // 2. `hhea` table
    let (mut ascender, mut descender, mut line_gap, num_h_metrics) = if let Some(hhea) = find_table(data, &tables, b"hhea") {
        if hhea.len() >= 36 {
            (
                rd_i16(hhea, 4).unwrap_or(((units_per_em as u32) * 8 / 10) as i16),
                rd_i16(hhea, 6).unwrap_or(-(((units_per_em as u32) * 2 / 10) as i16)),
                rd_i16(hhea, 8).unwrap_or(0),
                rd_u16(hhea, 34).unwrap_or(0),
            )
        } else {
            (((units_per_em as u32) * 8 / 10) as i16, -(((units_per_em as u32) * 2 / 10) as i16), 0, 0)
        }
    } else {
        (((units_per_em as u32) * 8 / 10) as i16, -(((units_per_em as u32) * 2 / 10) as i16), 0, 0)
    };

    // 3. `maxp` table
    let (num_glyphs, max_points, max_contours) = if let Some(maxp) = find_table(data, &tables, b"maxp") {
        let ng = rd_u16(maxp, 4).unwrap_or(0);
        let mp = if maxp.len() >= 10 { rd_u16(maxp, 6).unwrap_or(0) } else { 0 };
        let mc = if maxp.len() >= 10 { rd_u16(maxp, 8).unwrap_or(0) } else { 0 };
        (ng, mp, mc)
    } else {
        (0, 0, 0)
    };

    // 4. `OS/2` table
    let mut weight_class = if (mac_style & 1) != 0 { 700u16 } else { 400u16 };
    let mut width_class = 5u16;
    let mut is_bold = (mac_style & 1) != 0;
    let mut is_italic = (mac_style & 2) != 0;
    let mut is_monospace = false;
    let mut x_height = (units_per_em / 2) as i16;
    let mut cap_height = ((units_per_em as u32) * 7 / 10) as i16;
    let mut vendor_id = String::from("----");

    if let Some(os2) = find_table(data, &tables, b"OS/2") {
        if os2.len() >= 78 {
            let os2_ver = rd_u16(os2, 0).unwrap_or(0);
            let wc = rd_u16(os2, 4).unwrap_or(400);
            if (100..=1000).contains(&wc) {
                weight_class = wc;
            }
            width_class = rd_u16(os2, 6).unwrap_or(5).clamp(1, 9);
            if os2.len() >= 42 && os2[35] == 9 {
                is_monospace = true;
            }
            if os2.len() >= 62 {
                let mut vid = String::with_capacity(4);
                for &b in &os2[58..62] {
                    vid.push(if (0x20..=0x7E).contains(&b) { b as char } else { ' ' });
                }
                let trimmed = vid.trim();
                if !trimmed.is_empty() {
                    vendor_id = String::from(trimmed);
                }
            }
            let fs_sel = rd_u16(os2, 62).unwrap_or(0);
            if (fs_sel & (1 << 0)) != 0 {
                is_italic = true;
            }
            if (fs_sel & (1 << 5)) != 0 || weight_class >= 600 {
                is_bold = true;
            }
            let typo_asc = rd_i16(os2, 68).unwrap_or(0);
            let typo_desc = rd_i16(os2, 70).unwrap_or(0);
            let typo_gap = rd_i16(os2, 72).unwrap_or(0);
            if ascender == 0 && typo_asc != 0 {
                ascender = typo_asc;
                descender = typo_desc;
                line_gap = typo_gap;
            }
            if os2_ver >= 2 && os2.len() >= 90 {
                let xh = rd_i16(os2, 86).unwrap_or(0);
                let ch = rd_i16(os2, 88).unwrap_or(0);
                if xh > 0 {
                    x_height = xh;
                }
                if ch > 0 {
                    cap_height = ch;
                }
            }
        }
    }

    // 5. `post` table
    let mut italic_angle_tenths = 0i32;
    if let Some(post) = find_table(data, &tables, b"post") {
        if post.len() >= 16 {
            let fixed_angle = rd_i32(post, 4).unwrap_or(0);
            italic_angle_tenths = ((fixed_angle as i64 * 10) / 65536) as i32;
            if italic_angle_tenths != 0 {
                is_italic = true;
            }
            let fixed_pitch = rd_u32(post, 12).unwrap_or(0);
            if fixed_pitch != 0 {
                is_monospace = true;
            }
        }
    }

    // 6. `name` table
    let names = if let Some(name_tbl) = find_table(data, &tables, b"name") {
        parse_name_table(name_tbl)
    } else {
        core::array::from_fn(|_| String::new())
    };
    let family = if !names[16].is_empty() {
        names[16].clone()
    } else if !names[1].is_empty() {
        names[1].clone()
    } else {
        String::from("Untitled Font")
    };
    let subfamily = if !names[17].is_empty() {
        names[17].clone()
    } else if !names[2].is_empty() {
        names[2].clone()
    } else if is_bold && is_italic {
        String::from("Bold Italic")
    } else if is_bold {
        String::from("Bold")
    } else if is_italic {
        String::from("Italic")
    } else {
        String::from("Regular")
    };
    let full_name = if !names[4].is_empty() {
        names[4].clone()
    } else {
        format!("{} {}", family, subfamily)
    };
    let postscript_name = if !names[6].is_empty() {
        names[6].clone()
    } else {
        family.replace(' ', "")
    };
    let version = if !names[5].is_empty() {
        names[5].clone()
    } else {
        String::from("Version 1.0")
    };
    let designer = if !names[9].is_empty() {
        names[9].clone()
    } else if !names[8].is_empty() {
        names[8].clone()
    } else {
        String::from("Unknown Designer")
    };
    let license = if !names[13].is_empty() {
        names[13].clone()
    } else if !names[0].is_empty() {
        names[0].clone()
    } else {
        String::from("Open / Embedded License")
    };

    // 7. `cmap` table (Format 4 & Format 12)
    let (cmap_format, cmap_ranges) = if let Some(cmap_tbl) = find_table(data, &tables, b"cmap") {
        parse_cmap_table(cmap_tbl)
    } else {
        (0, Vec::new())
    };
    let (mapped_codepoint_count, coverage) = compute_coverage(&cmap_ranges);

    // 8. `hmtx` + `loca` + `glyf` contour & bounding box inspection (bounded for speed & heap safety)
    let metric_cap = (num_glyphs as usize).min(2048);
    let mut glyph_metrics = vec![GlyphMetricEntry::default(); metric_cap];

    if let Some(hmtx) = find_table(data, &tables, b"hmtx") {
        let nhm = (num_h_metrics as usize).max(1);
        let last_adv = if hmtx.len() >= nhm * 4 {
            rd_u16(hmtx, (nhm - 1) * 4).unwrap_or(units_per_em / 2)
        } else {
            units_per_em / 2
        };
        for gid in 0..metric_cap {
            if gid < nhm && gid * 4 + 4 <= hmtx.len() {
                glyph_metrics[gid].advance_width = rd_u16(hmtx, gid * 4).unwrap_or(last_adv);
                glyph_metrics[gid].lsb = rd_i16(hmtx, gid * 4 + 2).unwrap_or(0);
            } else {
                glyph_metrics[gid].advance_width = last_adv;
                let extra_off = nhm * 4 + gid.saturating_sub(nhm) * 2;
                if extra_off + 2 <= hmtx.len() {
                    glyph_metrics[gid].lsb = rd_i16(hmtx, extra_off).unwrap_or(0);
                }
            }
        }
    }

    let mut total_glyf_contours = 0u32;
    let mut glyf_nonempty_count = 0u32;
    let mut glyf_composite_count = 0u32;
    if let (Some(loca), Some(glyf)) = (find_table(data, &tables, b"loca"), find_table(data, &tables, b"glyf")) {
        let loca_entry = |idx: usize| -> Option<usize> {
            if index_to_loc_format == 0 {
                rd_u16(loca, idx * 2).map(|v| (v as usize) * 2)
            } else {
                rd_u32(loca, idx * 4).map(|v| v as usize)
            }
        };
        for gid in 0..metric_cap {
            let (Some(start), Some(end)) = (loca_entry(gid), loca_entry(gid + 1)) else {
                break;
            };
            if end <= start || start + 10 > glyf.len() {
                continue;
            }
            glyf_nonempty_count += 1;
            let n_contours = rd_i16(glyf, start).unwrap_or(0);
            let x_min = rd_i16(glyf, start + 2).unwrap_or(0);
            let y_min = rd_i16(glyf, start + 4).unwrap_or(0);
            let x_max = rd_i16(glyf, start + 6).unwrap_or(0);
            let y_max = rd_i16(glyf, start + 8).unwrap_or(0);
            if n_contours > 0 {
                total_glyf_contours = total_glyf_contours.saturating_add(n_contours as u32);
            } else if n_contours < 0 {
                glyf_composite_count += 1;
            }
            glyph_metrics[gid].contours = n_contours;
            glyph_metrics[gid].x_min = x_min;
            glyph_metrics[gid].y_min = y_min;
            glyph_metrics[gid].x_max = x_max;
            glyph_metrics[gid].y_max = y_max;
        }
    }

    Ok(ParsedSfnt {
        flavor,
        family,
        subfamily,
        full_name,
        postscript_name,
        version,
        designer,
        license,
        vendor_id,
        units_per_em,
        ascender,
        descender,
        line_gap,
        x_height,
        cap_height,
        weight_class,
        width_class,
        italic_angle_tenths,
        is_italic,
        is_bold,
        is_monospace,
        num_glyphs,
        max_contours,
        max_points,
        total_glyf_contours,
        glyf_nonempty_count,
        glyf_composite_count,
        cmap_format,
        mapped_codepoint_count,
        coverage,
        tables,
        cmap_ranges,
        glyph_metrics,
        file_size: data.len(),
    })
}

// ============================================================================
// Valid Synthetic SFNT (.ttf / .otf) Binary Builder (for tests & self-checks)
// ============================================================================

#[cfg(test)]
#[derive(Debug, Clone)]
pub struct SyntheticFontSpec<'a> {
    pub family: &'a str,
    pub subfamily: &'a str,
    pub version: &'a str,
    pub designer: &'a str,
    pub license: &'a str,
    pub vendor_id: [u8; 4],
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    pub weight_class: u16,
    pub is_monospace: bool,
    pub is_otf: bool,
    pub use_cmap_format12: bool,
    pub ranges: &'a [(u32, u32)],
}

#[cfg(test)]
fn sfnt_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    let mut i = 0usize;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        let b3 = if i + 3 < data.len() { data[i + 3] } else { 0 };
        sum = sum.wrapping_add(u32::from_be_bytes([b0, b1, b2, b3]));
        i += 4;
    }
    sum
}

#[cfg(test)]
fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_be_bytes());
}
#[cfg(test)]
fn push_i16(buf: &mut Vec<u8>, v: i16) {
    buf.extend_from_slice(&v.to_be_bytes());
}
#[cfg(test)]
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_be_bytes());
}

/// Build a standards-compliant minimal SFNT `.ttf` (or `.otf` CFF) binary with authentic
/// `head`, `hhea`, `maxp`, `OS/2`, `name`, `cmap` (Format 4 or 12), `hmtx`, `post`, `loca`, `glyf`.
#[cfg(test)]
pub fn build_synthetic_sfnt(spec: &SyntheticFontSpec<'_>) -> Vec<u8> {
    // Assign glyph IDs: 0 = .notdef, 1.. = mapped codepoints across ranges
    let mut total_mapped = 0usize;
    for &(s, e) in spec.ranges {
        total_mapped += (e - s + 1) as usize;
    }
    let num_glyphs = (1 + total_mapped).min(4096) as u16;
    let adv_default = if spec.is_monospace {
        (spec.units_per_em as u32 * 60 / 100) as u16
    } else {
        (spec.units_per_em as u32 * 64 / 100) as u16
    };

    // 1. head (54 bytes)
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magicNumber
    head[16..18].copy_from_slice(&0x000Bu16.to_be_bytes()); // flags
    head[18..20].copy_from_slice(&spec.units_per_em.to_be_bytes());
    head[36..38].copy_from_slice(&50i16.to_be_bytes()); // xMin
    head[38..40].copy_from_slice(&spec.descender.to_be_bytes()); // yMin
    head[40..42].copy_from_slice(&(adv_default as i16).to_be_bytes()); // xMax
    head[42..44].copy_from_slice(&spec.ascender.to_be_bytes()); // yMax
    let mac_style: u16 = if spec.weight_class >= 600 { 1 } else { 0 };
    head[44..46].copy_from_slice(&mac_style.to_be_bytes());
    head[46..48].copy_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long loca (u32)

    // 2. hhea (36 bytes)
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&spec.ascender.to_be_bytes());
    hhea[6..8].copy_from_slice(&spec.descender.to_be_bytes());
    hhea[8..10].copy_from_slice(&spec.line_gap.to_be_bytes());
    hhea[10..12].copy_from_slice(&adv_default.to_be_bytes());
    hhea[34..36].copy_from_slice(&num_glyphs.to_be_bytes());

    // 3. maxp
    let mut maxp = Vec::new();
    if spec.is_otf {
        push_u32(&mut maxp, 0x0000_5000); // v0.5 CFF
        push_u16(&mut maxp, num_glyphs);
    } else {
        push_u32(&mut maxp, 0x0001_0000); // v1.0 TrueType
        push_u16(&mut maxp, num_glyphs);
        push_u16(&mut maxp, 12); // maxPoints
        push_u16(&mut maxp, 2); // maxContours
        maxp.resize(32, 0);
    }

    // 4. OS/2 (96 bytes, version 4)
    let mut os2 = vec![0u8; 96];
    os2[0..2].copy_from_slice(&4u16.to_be_bytes());
    os2[2..4].copy_from_slice(&(adv_default as i16).to_be_bytes());
    os2[4..6].copy_from_slice(&spec.weight_class.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes()); // Medium width
    if spec.is_monospace {
        os2[35] = 9; // PANOSE monospaced
    }
    os2[58..62].copy_from_slice(&spec.vendor_id);
    let fs_sel: u16 = if spec.weight_class >= 600 { 1 << 5 } else { 1 << 6 };
    os2[62..64].copy_from_slice(&fs_sel.to_be_bytes());
    os2[68..70].copy_from_slice(&spec.ascender.to_be_bytes());
    os2[70..72].copy_from_slice(&spec.descender.to_be_bytes());
    os2[72..74].copy_from_slice(&spec.line_gap.to_be_bytes());
    os2[74..76].copy_from_slice(&(spec.ascender.max(0) as u16).to_be_bytes());
    os2[76..78].copy_from_slice(&(spec.descender.unsigned_abs()).to_be_bytes());
    let xh = (spec.units_per_em / 2) as i16;
    let ch = ((spec.units_per_em as u32) * 72 / 100) as i16;
    os2[86..88].copy_from_slice(&xh.to_be_bytes());
    os2[88..90].copy_from_slice(&ch.to_be_bytes());

    // 5. name table (UTF-16BE Windows English 0x0409)
    let full_name = format!("{} {}", spec.family, spec.subfamily);
    let ps_name = spec.family.replace(' ', "");
    let name_entries: [(u16, &str); 7] = [
        (1, spec.family),
        (2, spec.subfamily),
        (4, &full_name),
        (5, spec.version),
        (6, &ps_name),
        (9, spec.designer),
        (13, spec.license),
    ];
    let mut name_tbl = Vec::new();
    let header_len = 6 + name_entries.len() * 12;
    push_u16(&mut name_tbl, 0); // format
    push_u16(&mut name_tbl, name_entries.len() as u16);
    push_u16(&mut name_tbl, header_len as u16);
    let mut str_storage = Vec::new();
    for (nid, text) in name_entries {
        let s_off = str_storage.len() as u16;
        let mut enc = Vec::new();
        for u in text.encode_utf16() {
            push_u16(&mut enc, u);
        }
        push_u16(&mut name_tbl, 3); // Windows
        push_u16(&mut name_tbl, 1); // Unicode BMP
        push_u16(&mut name_tbl, 0x0409); // en-US
        push_u16(&mut name_tbl, nid);
        push_u16(&mut name_tbl, enc.len() as u16);
        push_u16(&mut name_tbl, s_off);
        str_storage.extend_from_slice(&enc);
    }
    name_tbl.extend_from_slice(&str_storage);

    // 6. cmap table (Format 4 or Format 12)
    let mut cmap = Vec::new();
    push_u16(&mut cmap, 0); // version
    push_u16(&mut cmap, 1); // numTables
    if spec.use_cmap_format12 {
        push_u16(&mut cmap, 3); // Windows
        push_u16(&mut cmap, 10); // Unicode full repertoire
        push_u32(&mut cmap, 12); // subtable offset
        push_u16(&mut cmap, 12); // format 12
        push_u16(&mut cmap, 0); // reserved
        let sub_len = 16 + spec.ranges.len() * 12;
        push_u32(&mut cmap, sub_len as u32);
        push_u32(&mut cmap, 0); // language
        push_u32(&mut cmap, spec.ranges.len() as u32);
        let mut next_gid = 1u32;
        for &(s, e) in spec.ranges {
            push_u32(&mut cmap, s);
            push_u32(&mut cmap, e);
            push_u32(&mut cmap, next_gid);
            next_gid += e - s + 1;
        }
    } else {
        push_u16(&mut cmap, 3); // Windows
        push_u16(&mut cmap, 1); // Unicode BMP
        push_u32(&mut cmap, 12); // subtable offset
        let seg_count = spec.ranges.len() + 1; // + sentinel 0xFFFF
        let seg_x2 = (seg_count * 2) as u16;
        let sub_len = 16 + seg_count * 8;
        push_u16(&mut cmap, 4); // format 4
        push_u16(&mut cmap, sub_len as u16);
        push_u16(&mut cmap, 0); // language
        push_u16(&mut cmap, seg_x2);
        push_u16(&mut cmap, 2); // searchRange
        push_u16(&mut cmap, 0); // entrySelector
        push_u16(&mut cmap, 0); // rangeShift
        // endCode
        for &(_, e) in spec.ranges {
            push_u16(&mut cmap, e as u16);
        }
        push_u16(&mut cmap, 0xFFFF);
        push_u16(&mut cmap, 0); // reservedPad
        // startCode
        for &(s, _) in spec.ranges {
            push_u16(&mut cmap, s as u16);
        }
        push_u16(&mut cmap, 0xFFFF);
        // idDelta
        let mut next_gid = 1i32;
        for &(s, e) in spec.ranges {
            let delta = (next_gid - s as i32) as i16;
            push_i16(&mut cmap, delta);
            next_gid += (e - s + 1) as i32;
        }
        push_i16(&mut cmap, 1); // sentinel delta
        // idRangeOffset (all 0)
        for _ in 0..seg_count {
            push_u16(&mut cmap, 0);
        }
    }

    // 7. post (32 bytes, format 3.0)
    let mut post = vec![0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    post[8..10].copy_from_slice(&(-100i16).to_be_bytes());
    post[10..12].copy_from_slice(&50i16.to_be_bytes());
    post[12..16].copy_from_slice(&(if spec.is_monospace { 1u32 } else { 0u32 }).to_be_bytes());

    // 8. hmtx
    let mut hmtx = Vec::with_capacity(num_glyphs as usize * 4);
    for g in 0..num_glyphs {
        let adv = if spec.is_monospace {
            adv_default
        } else {
            adv_default.saturating_sub(((g % 5) * 40) as u16)
        };
        push_u16(&mut hmtx, adv);
        push_i16(&mut hmtx, 60);
    }

    // 9. loca + glyf (for TrueType)
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"OS/2", os2),
        (*b"cmap", cmap),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"maxp", maxp),
        (*b"name", name_tbl),
        (*b"post", post),
    ];

    if !spec.is_otf {
        let mut loca = Vec::with_capacity((num_glyphs as usize + 1) * 4);
        let mut glyf = Vec::new();
        for g in 0..num_glyphs {
            push_u32(&mut loca, glyf.len() as u32);
            // Simple rectangular glyph with 1 or 2 contours
            let contours: i16 = if g % 4 == 0 { 2 } else { 1 };
            push_i16(&mut glyf, contours);
            push_i16(&mut glyf, 60); // xMin
            push_i16(&mut glyf, 0); // yMin
            push_i16(&mut glyf, (adv_default as i16 - 60).max(120)); // xMax
            push_i16(&mut glyf, ((spec.units_per_em as u32) * 7 / 10) as i16); // yMax
            // endPtsOfContours
            if contours == 2 {
                push_u16(&mut glyf, 3);
                push_u16(&mut glyf, 7);
            } else {
                push_u16(&mut glyf, 3);
            }
            push_u16(&mut glyf, 0); // instructionLength
            // Minimal flags + deltas (4-byte aligned)
            let pts = if contours == 2 { 8 } else { 4 };
            for _ in 0..pts {
                glyf.push(0x33); // on-curve, short x/y positive
            }
            for _ in 0..pts * 2 {
                glyf.push(40);
            }
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        push_u32(&mut loca, glyf.len() as u32);
        tables.push((*b"glyf", glyf));
        tables.push((*b"loca", loca));
    }

    // Sort table records lexicographically by tag per SFNT spec
    tables.sort_by_key(|(tag, _)| *tag);

    let nt = tables.len() as u16;
    let mut out = Vec::new();
    let sfnt_sig: u32 = if spec.is_otf { 0x4F54_544F } else { 0x0001_0000 };
    push_u32(&mut out, sfnt_sig);
    push_u16(&mut out, nt);
    push_u16(&mut out, 128);
    push_u16(&mut out, 3);
    push_u16(&mut out, nt.saturating_mul(16).saturating_sub(128));

    let mut cur_off = 12 + tables.len() * 16;
    let mut body = Vec::new();
    for (tag, data) in &tables {
        out.extend_from_slice(tag);
        push_u32(&mut out, sfnt_checksum(data));
        push_u32(&mut out, cur_off as u32);
        push_u32(&mut out, data.len() as u32);
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        cur_off = 12 + tables.len() * 16 + body.len();
    }
    out.extend_from_slice(&body);
    out
}
