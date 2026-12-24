//! Zero-dependency `no_std + alloc` EPUB (ZIP + RFC 1951 DEFLATE + OPF/XHTML),
//! Markdown, and plain-text eBook parser for BookRead.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Upper bound on any single decompressed ZIP entry to guard against zip bombs.
const MAX_ENTRY_BYTES: usize = 4 * 1024 * 1024;
/// Upper bound on total parsed chapters per book.
const MAX_CHAPTERS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookFormat {
    BuiltIn,
    Epub,
    Markdown,
    PlainText,
}

impl BookFormat {
    pub fn badge(self) -> &'static str {
        match self {
            Self::BuiltIn => "BOOK",
            Self::Epub => "EPUB",
            Self::Markdown => "MD",
            Self::PlainText => "TXT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Heading2,
    Heading3,
    Paragraph,
    Quote,
    Bullet,
    Code,
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub text: String,
}

impl Block {
    pub fn new(kind: BlockKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
}

impl Chapter {
    pub fn word_count(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| b.text.split_whitespace().count())
            .sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub author: String,
    pub format: BookFormat,
    pub source_path: Option<String>,
    pub accent_rgb: (u8, u8, u8),
    pub chapters: Vec<Chapter>,
}

impl Book {
    pub fn total_words(&self) -> usize {
        self.chapters.iter().map(Chapter::word_count).sum()
    }
}

/// Dispatch loader for a local file path and its raw bytes.
pub fn load_book_bytes(path: &str, bytes: &[u8]) -> Result<Book, &'static str> {
    let fname = path.rsplit('/').next().unwrap_or(path);
    let stem = fname
        .rsplit_once('.')
        .map(|(s, _)| s)
        .filter(|s| !s.is_empty())
        .unwrap_or(fname);
    let nice_title = prettify_filename(stem);
    let id = format!("file:{path}");
    let lower = fname.to_ascii_lowercase();

    let is_zip_magic = bytes.len() >= 4 && &bytes[0..4] == b"PK\x03\x04";
    if lower.ends_with(".epub") || is_zip_magic {
        return parse_epub(&id, &nice_title, Some(String::from(path)), bytes);
    }

    let text = String::from_utf8_lossy(bytes);
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        Ok(parse_markdown(&id, &nice_title, Some(String::from(path)), &text))
    } else {
        Ok(parse_plain_text(&id, &nice_title, Some(String::from(path)), &text))
    }
}

fn prettify_filename(stem: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    for ch in stem.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            cap_next = true;
        } else if cap_next && ch.is_ascii_lowercase() {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
            cap_next = ch.is_whitespace();
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        String::from("Untitled Document")
    } else {
        String::from(trimmed)
    }
}

// ============================================================================
// Plain Text & Markdown Parsers
// ============================================================================

pub fn parse_plain_text(
    id: &str,
    fallback_title: &str,
    source_path: Option<String>,
    raw: &str,
) -> Book {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut cur_title = String::from("Opening");
    let mut cur_blocks: Vec<Block> = Vec::new();
    let mut para = String::new();

    let flush_para = |para: &mut String, blocks: &mut Vec<Block>| {
        let trimmed = para.trim();
        if !trimmed.is_empty() {
            blocks.push(Block::new(BlockKind::Paragraph, collapse_spaces(trimmed)));
        }
        para.clear();
    };

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_para(&mut para, &mut cur_blocks);
            continue;
        }
        if is_plain_rule(trimmed) {
            flush_para(&mut para, &mut cur_blocks);
            cur_blocks.push(Block::new(BlockKind::Rule, ""));
            continue;
        }
        if is_plain_chapter_heading(trimmed) && chapters.len() + 1 < MAX_CHAPTERS {
            flush_para(&mut para, &mut cur_blocks);
            if !cur_blocks.is_empty() {
                chapters.push(Chapter {
                    title: cur_title,
                    blocks: core::mem::take(&mut cur_blocks),
                });
            }
            cur_title = String::from(trimmed);
            continue;
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(trimmed);
    }
    flush_para(&mut para, &mut cur_blocks);

    if !cur_blocks.is_empty() || chapters.is_empty() {
        if chapters.is_empty() && cur_title == "Opening" {
            cur_title = String::from(fallback_title);
        }
        if cur_blocks.is_empty() {
            cur_blocks.push(Block::new(
                BlockKind::Paragraph,
                "(This document appears to be empty.)",
            ));
        }
        chapters.push(Chapter {
            title: cur_title,
            blocks: cur_blocks,
        });
    }

    // If a single plain-text chapter is very long, split into ~80-block sections for smooth navigation.
    if chapters.len() == 1 && chapters[0].blocks.len() > 120 {
        let all = core::mem::take(&mut chapters[0].blocks);
        chapters.clear();
        for (idx, chunk) in all.chunks(80).enumerate() {
            chapters.push(Chapter {
                title: format!("Section {}", idx + 1),
                blocks: chunk.to_vec(),
            });
        }
    }

    Book {
        id: String::from(id),
        title: String::from(fallback_title),
        author: String::from("Plain Text Document"),
        format: BookFormat::PlainText,
        source_path,
        accent_rgb: (56, 130, 180),
        chapters,
    }
}

fn is_plain_rule(s: &str) -> bool {
    s.len() >= 3 && s.chars().all(|c| matches!(c, '-' | '=' | '*' | '_' | ' ')) && s.chars().any(|c| c != ' ')
}

fn is_plain_chapter_heading(line: &str) -> bool {
    if line.len() > 90 {
        return false;
    }
    let up = line.to_ascii_uppercase();
    if up.starts_with("CHAPTER ")
        || up.starts_with("PART ")
        || up.starts_with("BOOK ")
        || up.starts_with("PROLOGUE")
        || up.starts_with("EPILOGUE")
        || up.starts_with("INTRODUCTION")
    {
        return true;
    }
    // Korean chapter marker like "제1장" or "제 1 장"
    if line.starts_with('제') && line.contains('장') && line.chars().count() <= 32 {
        return true;
    }
    false
}

pub fn parse_markdown(
    id: &str,
    fallback_title: &str,
    source_path: Option<String>,
    raw: &str,
) -> Book {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();

    // Count top-level `# ` headings vs `## ` headings to decide chapter split level.
    let mut h1_count = 0usize;
    let mut h2_count = 0usize;
    let mut in_fence = false;
    for l in &lines {
        let t = l.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if t.starts_with("# ") {
            h1_count += 1;
        } else if t.starts_with("## ") {
            h2_count += 1;
        }
    }
    let split_on_h2 = h1_count <= 1 && h2_count >= 2;

    let mut book_title = String::from(fallback_title);
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut cur_title = String::from("Overview");
    let mut cur_blocks: Vec<Block> = Vec::new();
    let mut para = String::new();
    let mut code_buf = String::new();
    let mut in_code = false;

    let flush_para = |para: &mut String, blocks: &mut Vec<Block>| {
        let t = para.trim();
        if !t.is_empty() {
            blocks.push(Block::new(BlockKind::Paragraph, strip_md_inline(t)));
        }
        para.clear();
    };

    for l in lines {
        let t = l.trim();
        if t.starts_with("```") {
            flush_para(&mut para, &mut cur_blocks);
            if in_code {
                if !code_buf.trim().is_empty() {
                    cur_blocks.push(Block::new(BlockKind::Code, code_buf.trim_end()));
                }
                code_buf.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }
        if in_code {
            if !code_buf.is_empty() {
                code_buf.push('\n');
            }
            code_buf.push_str(l);
            continue;
        }

        if t.is_empty() {
            flush_para(&mut para, &mut cur_blocks);
            continue;
        }

        if let Some(rest) = t.strip_prefix("# ") {
            flush_para(&mut para, &mut cur_blocks);
            let clean = strip_md_inline(rest.trim());
            if h1_count == 1 && chapters.is_empty() && cur_blocks.is_empty() {
                if !clean.is_empty() {
                    book_title = clean.clone();
                    cur_title = clean;
                }
            } else if chapters.len() + 1 < MAX_CHAPTERS {
                if !cur_blocks.is_empty() {
                    chapters.push(Chapter {
                        title: cur_title,
                        blocks: core::mem::take(&mut cur_blocks),
                    });
                }
                cur_title = if clean.is_empty() {
                    format!("Chapter {}", chapters.len() + 1)
                } else {
                    clean
                };
            }
            continue;
        }

        if let Some(rest) = t.strip_prefix("## ") {
            flush_para(&mut para, &mut cur_blocks);
            let clean = strip_md_inline(rest.trim());
            if split_on_h2 && chapters.len() + 1 < MAX_CHAPTERS {
                if !cur_blocks.is_empty() {
                    chapters.push(Chapter {
                        title: cur_title,
                        blocks: core::mem::take(&mut cur_blocks),
                    });
                }
                cur_title = clean;
            } else if !clean.is_empty() {
                cur_blocks.push(Block::new(BlockKind::Heading2, clean));
            }
            continue;
        }

        if let Some(rest) = t.strip_prefix("### ").or_else(|| t.strip_prefix("#### ")) {
            flush_para(&mut para, &mut cur_blocks);
            let clean = strip_md_inline(rest.trim());
            if !clean.is_empty() {
                cur_blocks.push(Block::new(BlockKind::Heading3, clean));
            }
            continue;
        }

        if is_plain_rule(t) {
            flush_para(&mut para, &mut cur_blocks);
            cur_blocks.push(Block::new(BlockKind::Rule, ""));
            continue;
        }

        if let Some(rest) = t.strip_prefix("> ") {
            flush_para(&mut para, &mut cur_blocks);
            let clean = strip_md_inline(rest.trim());
            if !clean.is_empty() {
                if let Some(last) = cur_blocks.last_mut().filter(|b| b.kind == BlockKind::Quote) {
                    last.text.push(' ');
                    last.text.push_str(&clean);
                } else {
                    cur_blocks.push(Block::new(BlockKind::Quote, clean));
                }
            }
            continue;
        }

        if let Some(rest) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
        {
            flush_para(&mut para, &mut cur_blocks);
            let clean = strip_md_inline(rest.trim());
            if !clean.is_empty() {
                cur_blocks.push(Block::new(BlockKind::Bullet, clean));
            }
            continue;
        }

        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(t);
    }

    if in_code && !code_buf.trim().is_empty() {
        cur_blocks.push(Block::new(BlockKind::Code, code_buf.trim_end()));
    }
    flush_para(&mut para, &mut cur_blocks);

    if !cur_blocks.is_empty() || chapters.is_empty() {
        if cur_blocks.is_empty() {
            cur_blocks.push(Block::new(
                BlockKind::Paragraph,
                "(This Markdown document is empty.)",
            ));
        }
        chapters.push(Chapter {
            title: cur_title,
            blocks: cur_blocks,
        });
    }

    Book {
        id: String::from(id),
        title: book_title,
        author: String::from("Markdown Document"),
        format: BookFormat::Markdown,
        source_path,
        accent_rgb: (13, 148, 136),
        chapters,
    }
}

fn strip_md_inline(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        // Inline link [label](url) -> label
        if bytes[i] == b'[' {
            if let Some(close_br) = input[i + 1..].find(']') {
                let after = i + 1 + close_br + 1;
                if after < bytes.len() && bytes[after] == b'(' {
                    if let Some(close_par) = input[after + 1..].find(')') {
                        let label = &input[i + 1..i + 1 + close_br];
                        out.push_str(&strip_md_inline(label));
                        i = after + 1 + close_par + 1;
                        continue;
                    }
                }
            }
        }
        if i + 1 < bytes.len()
            && ((bytes[i] == b'*' && bytes[i + 1] == b'*')
                || (bytes[i] == b'_' && bytes[i + 1] == b'_')
                || (bytes[i] == b'~' && bytes[i + 1] == b'~'))
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' || bytes[i] == b'*' {
            i += 1;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    collapse_spaces(out.trim())
}

// ============================================================================
// EPUB (ZIP + DEFLATE + OPF + XHTML) Parser
// ============================================================================

#[derive(Debug, Clone)]
struct ZipEntry {
    name: String,
    compression: u16,
    compressed_size: usize,
    uncompressed_size: usize,
    data_offset: usize,
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn parse_zip_directory(data: &[u8]) -> Result<Vec<ZipEntry>, &'static str> {
    if data.len() < 22 {
        return Err("ZIP archive too small");
    }
    // Search backward for End of Central Directory (PK\x05\x06) within last 66 KiB.
    let min_pos = data.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    let mut p = data.len() - 22;
    loop {
        if &data[p..p + 4] == b"PK\x05\x06" {
            let comment_len = read_u16_le(data, p + 20).unwrap_or(0) as usize;
            if p + 22 + comment_len == data.len() {
                eocd_pos = Some(p);
                break;
            }
        }
        if p == min_pos {
            break;
        }
        p -= 1;
    }

    let mut entries = Vec::new();
    if let Some(ep) = eocd_pos {
        let total_entries = read_u16_le(data, ep + 10).unwrap_or(0) as usize;
        let cd_size = read_u32_le(data, ep + 12).unwrap_or(0) as usize;
        let cd_off = read_u32_le(data, ep + 16).unwrap_or(0) as usize;
        let cd_end = cd_off.saturating_add(cd_size).min(data.len());
        let mut cur = cd_off;
        while cur + 46 <= cd_end && entries.len() < total_entries.min(4096) {
            if &data[cur..cur + 4] != b"PK\x01\x02" {
                break;
            }
            let compression = read_u16_le(data, cur + 10).unwrap_or(0);
            let comp_size = read_u32_le(data, cur + 20).unwrap_or(0) as usize;
            let uncomp_size = read_u32_le(data, cur + 24).unwrap_or(0) as usize;
            let name_len = read_u16_le(data, cur + 28).unwrap_or(0) as usize;
            let extra_len = read_u16_le(data, cur + 30).unwrap_or(0) as usize;
            let comment_len = read_u16_le(data, cur + 32).unwrap_or(0) as usize;
            let local_off = read_u32_le(data, cur + 42).unwrap_or(0) as usize;
            let name_end = cur.saturating_add(46).saturating_add(name_len);
            if name_end > cd_end {
                break;
            }
            let name = String::from_utf8_lossy(&data[cur + 46..name_end]).into_owned();
            // Resolve actual data offset from the local file header.
            if local_off + 30 <= data.len() && &data[local_off..local_off + 4] == b"PK\x03\x04" {
                let l_name_len = read_u16_le(data, local_off + 26).unwrap_or(0) as usize;
                let l_extra_len = read_u16_le(data, local_off + 28).unwrap_or(0) as usize;
                let data_off = local_off
                    .saturating_add(30)
                    .saturating_add(l_name_len)
                    .saturating_add(l_extra_len);
                if data_off.saturating_add(comp_size) <= data.len() {
                    entries.push(ZipEntry {
                        name,
                        compression,
                        compressed_size: comp_size,
                        uncompressed_size: uncomp_size,
                        data_offset: data_off,
                    });
                }
            }
            cur = name_end.saturating_add(extra_len).saturating_add(comment_len);
        }
    }

    if entries.is_empty() {
        // Fallback: walk sequential Local File Headers (for archives without EOCD).
        let mut cur = 0usize;
        while cur + 30 <= data.len() && entries.len() < 4096 {
            if &data[cur..cur + 4] != b"PK\x03\x04" {
                break;
            }
            let compression = read_u16_le(data, cur + 8).unwrap_or(0);
            let comp_size = read_u32_le(data, cur + 18).unwrap_or(0) as usize;
            let uncomp_size = read_u32_le(data, cur + 22).unwrap_or(0) as usize;
            let name_len = read_u16_le(data, cur + 26).unwrap_or(0) as usize;
            let extra_len = read_u16_le(data, cur + 28).unwrap_or(0) as usize;
            let name_end = cur.saturating_add(30).saturating_add(name_len);
            let data_off = name_end.saturating_add(extra_len);
            let next = data_off.saturating_add(comp_size);
            if next > data.len() {
                break;
            }
            let name = String::from_utf8_lossy(&data[cur + 30..name_end]).into_owned();
            entries.push(ZipEntry {
                name,
                compression,
                compressed_size: comp_size,
                uncompressed_size: uncomp_size,
                data_offset: data_off,
            });
            cur = next;
        }
    }

    if entries.is_empty() {
        return Err("Invalid or empty EPUB/ZIP archive");
    }
    Ok(entries)
}

fn read_zip_entry(data: &[u8], entry: &ZipEntry) -> Result<Vec<u8>, &'static str> {
    if entry.uncompressed_size > MAX_ENTRY_BYTES {
        return Err("EPUB entry exceeds size limit");
    }
    let slice = data
        .get(entry.data_offset..entry.data_offset.saturating_add(entry.compressed_size))
        .ok_or("Truncated ZIP entry")?;
    match entry.compression {
        0 => Ok(slice.to_vec()),
        8 => inflate_raw(slice, MAX_ENTRY_BYTES),
        _ => Err("Unsupported ZIP compression method"),
    }
}

// ============================================================================
// Pure-Rust RFC 1951 Raw DEFLATE Decompressor (no_std + alloc)
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_cnt: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn fill(&mut self, needed: u32) {
        while self.bit_cnt < needed && self.pos < self.data.len() {
            self.bit_buf |= u64::from(self.data[self.pos]) << self.bit_cnt;
            self.pos += 1;
            self.bit_cnt += 8;
        }
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        self.fill(n);
        if self.bit_cnt < n {
            return Err("Unexpected EOF in DEFLATE stream");
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop_bits = self.bit_cnt & 7;
        self.bit_buf >>= drop_bits;
        self.bit_cnt -= drop_bits;
    }

    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if usize::from(len) >= counts.len() {
                return Err("Invalid Huffman code length");
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }
        // Check over-subscribed tree.
        let mut left: i32 = 1;
        for bits in 1..=15 {
            left = (left << 1) - i32::from(counts[bits]);
            if left < 0 {
                return Err("Over-subscribed Huffman tree");
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offsets[bits] = total;
            total += counts[bits];
        }
        let mut symbols = vec![0u16; usize::from(total)];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = usize::from(offsets[usize::from(len)]);
                offsets[usize::from(len)] += 1;
                symbols[idx] = sym as u16;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for bits in 1..=15 {
            let bit = br.read_bits(1)? as i32;
            code |= bit;
            let count = i32::from(self.counts[bits]);
            if code - count < first {
                let pos = (index + (code - first)) as usize;
                return self.symbols.get(pos).copied().ok_or("Huffman symbol out of range");
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Invalid Huffman code")
    }
}

pub fn inflate_raw(input: &[u8], max_out: usize) -> Result<Vec<u8>, &'static str> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut br = BitReader::new(input);
    let mut out = Vec::new();

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()?;
                let nlen = br.read_u16_aligned()?;
                if len != !nlen {
                    return Err("Corrupt stored DEFLATE block");
                }
                let n = usize::from(len);
                if out.len().saturating_add(n) > max_out {
                    return Err("DEFLATE output exceeds limit");
                }
                for _ in 0..n {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_table, dist_table) = if btype == 1 {
                    let mut lit_lens = [0u8; 288];
                    lit_lens[0..144].fill(8);
                    lit_lens[144..256].fill(9);
                    lit_lens[256..280].fill(7);
                    lit_lens[280..288].fill(8);
                    let dist_lens = [5u8; 32];
                    (
                        HuffTable::from_lengths(&lit_lens)?,
                        HuffTable::from_lengths(&dist_lens)?,
                    )
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    if hlit > 286 || hdist > 30 {
                        return Err("Invalid dynamic Huffman header");
                    }
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let cl_table = HuffTable::from_lengths(&cl_lens)?;
                    let total = hlit + hdist;
                    let mut lengths = Vec::with_capacity(total);
                    while lengths.len() < total {
                        let sym = cl_table.decode(&mut br)?;
                        match sym {
                            0..=15 => lengths.push(sym as u8),
                            16 => {
                                let prev = *lengths.last().ok_or("Repeat with no previous len")?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep {
                                    if lengths.len() < total {
                                        lengths.push(prev);
                                    }
                                }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep {
                                    if lengths.len() < total {
                                        lengths.push(0);
                                    }
                                }
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep {
                                    if lengths.len() < total {
                                        lengths.push(0);
                                    }
                                }
                            }
                            _ => return Err("Invalid code-length symbol"),
                        }
                    }
                    (
                        HuffTable::from_lengths(&lengths[..hlit])?,
                        HuffTable::from_lengths(&lengths[hlit..total])?,
                    )
                };

                loop {
                    let sym = lit_table.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return Err("DEFLATE output exceeds limit");
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let lidx = usize::from(sym - 257);
                        if lidx >= LEN_BASE.len() {
                            return Err("Invalid DEFLATE length code");
                        }
                        let length = usize::from(LEN_BASE[lidx])
                            + br.read_bits(u32::from(LEN_EXTRA[lidx]))? as usize;
                        let dsym = usize::from(dist_table.decode(&mut br)?);
                        if dsym >= DIST_BASE.len() {
                            return Err("Invalid DEFLATE distance code");
                        }
                        let dist = usize::from(DIST_BASE[dsym])
                            + br.read_bits(u32::from(DIST_EXTRA[dsym]))? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("Invalid DEFLATE back-reference");
                        }
                        if out.len().saturating_add(length) > max_out {
                            return Err("DEFLATE output exceeds limit");
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("Invalid DEFLATE block type"),
        }
        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

// ============================================================================
// EPUB Package (container.xml -> OPF -> Spine XHTML)
// ============================================================================

pub fn parse_epub(
    id: &str,
    fallback_title: &str,
    source_path: Option<String>,
    bytes: &[u8],
) -> Result<Book, &'static str> {
    let entries = parse_zip_directory(bytes)?;

    let find_entry = |target: &str| -> Option<&ZipEntry> {
        let norm = normalize_zip_path(target);
        entries
            .iter()
            .find(|e| normalize_zip_path(&e.name).eq_ignore_ascii_case(&norm))
    };

    let mut book_title = String::from(fallback_title);
    let mut book_author = String::from("Unknown Author");
    let mut spine_paths: Vec<String> = Vec::new();

    // 1. Locate OPF via META-INF/container.xml
    let opf_path = find_entry("META-INF/container.xml")
        .and_then(|e| read_zip_entry(bytes, e).ok())
        .and_then(|raw| {
            let xml = String::from_utf8_lossy(&raw);
            extract_attr_in_tag(&xml, "rootfile", "full-path")
        })
        .or_else(|| {
            entries
                .iter()
                .find(|e| e.name.to_ascii_lowercase().ends_with(".opf"))
                .map(|e| e.name.clone())
        });

    if let Some(opf_rel) = opf_path {
        let opf_dir = parent_dir(&opf_rel);
        if let Some(opf_entry) = find_entry(&opf_rel) {
            if let Ok(opf_raw) = read_zip_entry(bytes, opf_entry) {
                let opf_xml = String::from_utf8_lossy(&opf_raw);
                if let Some(t) = extract_tag_text(&opf_xml, "dc:title")
                    .or_else(|| extract_tag_text(&opf_xml, "title"))
                {
                    let clean = decode_entities(t.trim());
                    if !clean.is_empty() {
                        book_title = clean;
                    }
                }
                if let Some(a) = extract_tag_text(&opf_xml, "dc:creator")
                    .or_else(|| extract_tag_text(&opf_xml, "creator"))
                {
                    let clean = decode_entities(a.trim());
                    if !clean.is_empty() {
                        book_author = clean;
                    }
                }

                // Parse <item id="..." href="..."/> manifest map
                let mut manifest: Vec<(String, String)> = Vec::new();
                for tag in iter_tags(&opf_xml, "item") {
                    if let (Some(mid), Some(href)) =
                        (extract_attr(tag, "id"), extract_attr(tag, "href"))
                    {
                        manifest.push((mid, decode_url_percent(&decode_entities(&href))));
                    }
                }
                // Parse <itemref idref="..."/> spine order
                for tag in iter_tags(&opf_xml, "itemref") {
                    if let Some(idref) = extract_attr(tag, "idref") {
                        if let Some((_, href)) = manifest.iter().find(|(k, _)| k == &idref) {
                            let full = join_zip_path(&opf_dir, href);
                            spine_paths.push(full);
                        }
                    }
                }
            }
        }
    }

    // Fallback if OPF had no spine entries: pick all XHTML/HTML entries sorted alphabetically.
    if spine_paths.is_empty() {
        let mut htmls: Vec<String> = entries
            .iter()
            .filter(|e| {
                let l = e.name.to_ascii_lowercase();
                l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
            })
            .map(|e| e.name.clone())
            .collect();
        htmls.sort();
        spine_paths = htmls;
    }

    let mut chapters: Vec<Chapter> = Vec::new();
    for path in spine_paths.into_iter().take(MAX_CHAPTERS) {
        let Some(ent) = find_entry(&path) else {
            continue;
        };
        let Ok(raw) = read_zip_entry(bytes, ent) else {
            continue;
        };
        let xhtml = String::from_utf8_lossy(&raw);
        let fallback_ch = format!("Chapter {}", chapters.len() + 1);
        let ch = parse_xhtml_chapter(&xhtml, &fallback_ch);
        if !ch.blocks.is_empty() {
            chapters.push(ch);
        }
    }

    if chapters.is_empty() {
        return Err("No readable chapters found inside EPUB");
    }

    Ok(Book {
        id: String::from(id),
        title: book_title,
        author: book_author,
        format: BookFormat::Epub,
        source_path,
        accent_rgb: (180, 83, 9),
        chapters,
    })
}

fn parent_dir(path: &str) -> String {
    let norm = normalize_zip_path(path);
    match norm.rsplit_once('/') {
        Some((dir, _)) => String::from(dir),
        None => String::new(),
    }
}

fn join_zip_path(base_dir: &str, rel: &str) -> String {
    let clean_rel = rel.split('#').next().unwrap_or(rel);
    if base_dir.is_empty() {
        normalize_zip_path(clean_rel)
    } else {
        normalize_zip_path(&format!("{base_dir}/{clean_rel}"))
    }
}

fn normalize_zip_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push('/');
        }
        out.push_str(p);
    }
    out
}

fn decode_url_percent(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn iter_tags<'a>(xml: &'a str, tag_name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end_rel) = xml[i..].find('>') {
                let tag = &xml[i + 1..i + end_rel];
                let name = tag
                    .trim_start()
                    .split(|c: char| c.is_ascii_whitespace() || c == '/')
                    .next()
                    .unwrap_or("");
                if name.eq_ignore_ascii_case(tag_name) {
                    out.push(tag);
                }
                i += end_rel + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn extract_attr(tag_inner: &str, attr_name: &str) -> Option<String> {
    let lower = tag_inner.to_ascii_lowercase();
    let needle_eq = format!("{}=", attr_name.to_ascii_lowercase());
    let mut search_from = 0;
    while let Some(pos) = lower[search_from..].find(&needle_eq) {
        let abs = search_from + pos;
        let boundary_ok = abs == 0
            || lower.as_bytes()[abs - 1].is_ascii_whitespace()
            || lower.as_bytes()[abs - 1] == b':';
        if boundary_ok {
            let after = tag_inner[abs + needle_eq.len()..].trim_start();
            let mut chars = after.chars();
            let quote = chars.next()?;
            if quote == '"' || quote == '\'' {
                let rest = chars.as_str();
                if let Some(end) = rest.find(quote) {
                    return Some(String::from(&rest[..end]));
                }
            }
        }
        search_from = abs + needle_eq.len();
    }
    None
}

fn extract_attr_in_tag(xml: &str, tag_name: &str, attr_name: &str) -> Option<String> {
    for tag in iter_tags(xml, tag_name) {
        if let Some(v) = extract_attr(tag, attr_name) {
            return Some(v);
        }
    }
    None
}

fn extract_tag_text<'a>(xml: &'a str, tag_name: &str) -> Option<&'a str> {
    let lower = xml.to_ascii_lowercase();
    let open = format!("<{}", tag_name.to_ascii_lowercase());
    let close = format!("</{}", tag_name.to_ascii_lowercase());
    let start = lower.find(&open)?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close_start = lower[open_end..].find(&close)? + open_end;
    Some(&xml[open_end..close_start])
}

/// Convert an EPUB XHTML document into a structured `Chapter`.
pub fn parse_xhtml_chapter(xhtml: &str, fallback_title: &str) -> Chapter {
    let mut title = extract_tag_text(xhtml, "title")
        .map(|s| collapse_spaces(&decode_entities(s.trim())))
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
        .unwrap_or_else(|| String::from(fallback_title));
    let mut seen_h1 = false;

    let mut blocks: Vec<Block> = Vec::new();
    let mut cur_kind = BlockKind::Paragraph;
    let mut cur_buf = String::new();
    let mut skip_depth: usize = 0;
    let mut in_pre = false;

    let flush = |kind: BlockKind, buf: &mut String, blocks: &mut Vec<Block>| {
        let decoded = decode_entities(buf);
        let cleaned = if kind == BlockKind::Code {
            String::from(decoded.trim_matches('\n'))
        } else {
            collapse_spaces(decoded.trim())
        };
        if !cleaned.is_empty() {
            blocks.push(Block::new(kind, cleaned));
        }
        buf.clear();
    };

    let bytes = xhtml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // HTML comment <!-- ... -->
            if xhtml[i..].starts_with("<!--") {
                if let Some(end) = xhtml[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    continue;
                }
            }
            let Some(end_rel) = xhtml[i..].find('>') else {
                break;
            };
            let raw_tag = xhtml[i + 1..i + end_rel].trim();
            i += end_rel + 1;

            if raw_tag.is_empty() || raw_tag.starts_with('!') || raw_tag.starts_with('?') {
                continue;
            }
            let is_close = raw_tag.starts_with('/');
            let name_part = raw_tag.trim_start_matches('/');
            let name = name_part
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if matches!(name.as_str(), "head" | "style" | "script") {
                if is_close {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !raw_tag.ends_with('/') {
                    skip_depth += 1;
                }
                continue;
            }
            if skip_depth > 0 {
                continue;
            }

            match name.as_str() {
                "h1" => {
                    if !is_close {
                        flush(cur_kind, &mut cur_buf, &mut blocks);
                        cur_kind = BlockKind::Heading2;
                    } else {
                        let text = collapse_spaces(&decode_entities(cur_buf.trim()));
                        cur_buf.clear();
                        if !text.is_empty() {
                            if !seen_h1 {
                                title = text;
                                seen_h1 = true;
                            } else {
                                blocks.push(Block::new(BlockKind::Heading2, text));
                            }
                        }
                        cur_kind = BlockKind::Paragraph;
                    }
                }
                "h2" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    cur_kind = if is_close {
                        BlockKind::Paragraph
                    } else {
                        BlockKind::Heading2
                    };
                }
                "h3" | "h4" | "h5" | "h6" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    cur_kind = if is_close {
                        BlockKind::Paragraph
                    } else {
                        BlockKind::Heading3
                    };
                }
                "blockquote" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    cur_kind = if is_close {
                        BlockKind::Paragraph
                    } else {
                        BlockKind::Quote
                    };
                }
                "li" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    cur_kind = if is_close {
                        BlockKind::Paragraph
                    } else {
                        BlockKind::Bullet
                    };
                }
                "pre" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    in_pre = !is_close;
                    cur_kind = if is_close {
                        BlockKind::Paragraph
                    } else {
                        BlockKind::Code
                    };
                }
                "p" | "div" | "section" | "article" | "tr" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    if is_close && cur_kind != BlockKind::Quote {
                        cur_kind = BlockKind::Paragraph;
                    }
                }
                "hr" => {
                    flush(cur_kind, &mut cur_buf, &mut blocks);
                    blocks.push(Block::new(BlockKind::Rule, ""));
                }
                "br" => {
                    if in_pre {
                        cur_buf.push('\n');
                    } else {
                        flush(cur_kind, &mut cur_buf, &mut blocks);
                    }
                }
                _ => {}
            }
        } else {
            let next_lt = xhtml[i..].find('<').map(|p| i + p).unwrap_or(xhtml.len());
            if skip_depth == 0 {
                cur_buf.push_str(&xhtml[i..next_lt]);
            }
            i = next_lt;
        }
    }
    flush(cur_kind, &mut cur_buf, &mut blocks);

    Chapter { title, blocks }
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&p| p <= 12) {
            let ent = &after[..semi];
            let decoded = match ent {
                "amp" => Some(String::from("&")),
                "lt" => Some(String::from("<")),
                "gt" => Some(String::from(">")),
                "quot" => Some(String::from("\"")),
                "apos" => Some(String::from("'")),
                "nbsp" => Some(String::from(" ")),
                "mdash" => Some(String::from("—")),
                "ndash" => Some(String::from("–")),
                "hellip" => Some(String::from("...")),
                "lsquo" => Some(String::from("'")),
                "rsquo" => Some(String::from("'")),
                "ldquo" => Some(String::from("\"")),
                "rdquo" => Some(String::from("\"")),
                "copy" => Some(String::from("(c)")),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| {
                            let mut cs = String::new();
                            cs.push(c);
                            cs
                        })
                }
                _ if ent.starts_with('#') => ent[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| {
                        let mut cs = String::new();
                        cs.push(c);
                        cs
                    }),
                _ => None,
            };
            if let Some(rep) = decoded {
                out.push_str(&rep);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}
