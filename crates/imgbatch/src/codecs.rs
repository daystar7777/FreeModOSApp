//! Pure integer, `no_std + alloc` BMP, PPM (P3/P6), and PNG codecs for ImgBatch.
//!
//! Pixel representation matches `gui_core::bitmap`: top-down tightly packed `0x00RRGGBB`.

use alloc::vec;
use alloc::vec::Vec;

pub const MAX_IMAGE_DIM: u32 = 2048;
const MAX_DECODED_PIXELS: usize = 2048 * 2048;
const MAX_INFLATE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Bmp,
    Ppm,
}

impl ImageFormat {
    pub const ALL: [Self; 3] = [Self::Png, Self::Bmp, Self::Ppm];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Bmp => "BMP",
            Self::Ppm => "PPM",
        }
    }

    pub const fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Bmp => "bmp",
            Self::Ppm => "ppm",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Png => Self::Bmp,
            Self::Bmp => Self::Ppm,
            Self::Ppm => Self::Png,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let low = name.as_bytes();
        if low.len() < 4 {
            return None;
        }
        let tail = &low[low.len() - 4..];
        if tail.eq_ignore_ascii_case(b".png") {
            Some(Self::Png)
        } else if tail.eq_ignore_ascii_case(b".bmp") {
            Some(Self::Bmp)
        } else if tail.eq_ignore_ascii_case(b".ppm") {
            Some(Self::Ppm)
        } else {
            None
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "png" | "PNG" => Some(Self::Png),
            "bmp" | "BMP" => Some(Self::Bmp),
            "ppm" | "PPM" => Some(Self::Ppm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Top-down `0x00RRGGBB` pixels.
    pub pixels: Vec<u32>,
}

impl Image {
    pub fn new(width: u32, height: u32, fill: u32) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
            return None;
        }
        let count = (width as usize).checked_mul(height as usize)?;
        if count > MAX_DECODED_PIXELS {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).ok()?;
        pixels.resize(count, fill & 0x00FF_FFFF);
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    #[inline]
    pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
        ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    #[inline]
    pub fn unpack(px: u32) -> (u8, u8, u8) {
        (((px >> 16) & 0xFF) as u8, ((px >> 8) & 0xFF) as u8, (px & 0xFF) as u8)
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u32 {
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.pixels.get(idx).copied().unwrap_or(0)
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, px: u32) {
        if x < self.width && y < self.height {
            let idx = (y as usize) * (self.width as usize) + (x as usize);
            if let Some(slot) = self.pixels.get_mut(idx) {
                *slot = px & 0x00FF_FFFF;
            }
        }
    }

    pub fn raw_rgb_bytes(&self) -> usize {
        (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(3)
    }

    pub fn is_grayscale(&self) -> bool {
        self.pixels.iter().all(|&px| {
            let (r, g, b) = Self::unpack(px);
            r == g && g == b
        })
    }
}

/// Encodes an image in the requested format.
pub fn encode_image(img: &Image, format: ImageFormat, oxi_opt: bool) -> Option<Vec<u8>> {
    match format {
        ImageFormat::Bmp => gui_core::bitmap::encode_bmp(img.width, img.height, &img.pixels),
        ImageFormat::Ppm => encode_ppm(img),
        ImageFormat::Png => encode_png(img, oxi_opt),
    }
}

/// Auto-detects PNG, BMP, or PPM by magic header and decodes safely.
pub fn decode_image(bytes: &[u8]) -> Option<(Image, ImageFormat)> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        decode_png(bytes).map(|img| (img, ImageFormat::Png))
    } else if bytes.len() >= 54 && &bytes[..2] == b"BM" {
        decode_bmp(bytes).map(|img| (img, ImageFormat::Bmp))
    } else if bytes.len() >= 7 && bytes[0] == b'P' && (bytes[1] == b'6' || bytes[1] == b'3') {
        decode_ppm(bytes).map(|img| (img, ImageFormat::Ppm))
    } else {
        None
    }
}

pub fn decode_bmp(bytes: &[u8]) -> Option<Image> {
    let (w, h, pixels) = gui_core::bitmap::decode_bmp(bytes)?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    Some(Image {
        width: w,
        height: h,
        pixels,
    })
}

// ============================================================================
// PPM (Netpbm P6 binary & P3 ASCII)
// ============================================================================

pub fn encode_ppm(img: &Image) -> Option<Vec<u8>> {
    if img.width == 0 || img.height == 0 || img.pixels.len() != (img.width as usize) * (img.height as usize) {
        return None;
    }
    let header = alloc::format!("P6\n{} {}\n255\n", img.width, img.height);
    let total = header.len().checked_add(img.pixels.len().checked_mul(3)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.extend_from_slice(header.as_bytes());
    for &px in &img.pixels {
        let (r, g, b) = Image::unpack(px);
        out.push(r);
        out.push(g);
        out.push(b);
    }
    Some(out)
}

fn next_ppm_token<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b == b'#' {
            while *pos < bytes.len() && bytes[*pos] != b'\n' {
                *pos += 1;
            }
        } else if b.is_ascii_whitespace() {
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos >= bytes.len() {
        return None;
    }
    let start = *pos;
    while *pos < bytes.len() && !bytes[*pos].is_ascii_whitespace() && bytes[*pos] != b'#' {
        *pos += 1;
    }
    Some(&bytes[start..*pos])
}

fn parse_u32_ascii(tok: &[u8]) -> Option<u32> {
    if tok.is_empty() || tok.len() > 10 {
        return None;
    }
    let mut v = 0u32;
    for &b in tok {
        if !b.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(v)
}

pub fn decode_ppm(bytes: &[u8]) -> Option<Image> {
    let mut pos = 0usize;
    let magic = next_ppm_token(bytes, &mut pos)?;
    let binary = match magic {
        b"P6" => true,
        b"P3" => false,
        _ => return None,
    };
    let w = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
    let h = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
    let maxval = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM || maxval == 0 || maxval > 65535 {
        return None;
    }
    let count = (w as usize).checked_mul(h as usize)?;
    if count > MAX_DECODED_PIXELS {
        return None;
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(count).ok()?;

    if binary {
        // Exactly one whitespace byte follows maxval in P6.
        if pos >= bytes.len() || !bytes[pos].is_ascii_whitespace() {
            return None;
        }
        pos += 1;
        let bpc = if maxval < 256 { 1usize } else { 2usize };
        let needed = count.checked_mul(3)?.checked_mul(bpc)?;
        let data = bytes.get(pos..pos.checked_add(needed)?)?;
        if bpc == 1 {
            for rgb in data.chunks_exact(3) {
                let r = ((rgb[0] as u32 * 255 + maxval / 2) / maxval).min(255) as u8;
                let g = ((rgb[1] as u32 * 255 + maxval / 2) / maxval).min(255) as u8;
                let b = ((rgb[2] as u32 * 255 + maxval / 2) / maxval).min(255) as u8;
                pixels.push(Image::rgb(r, g, b));
            }
        } else {
            for rgb in data.chunks_exact(6) {
                let r16 = u16::from_be_bytes([rgb[0], rgb[1]]) as u32;
                let g16 = u16::from_be_bytes([rgb[2], rgb[3]]) as u32;
                let b16 = u16::from_be_bytes([rgb[4], rgb[5]]) as u32;
                let r = ((r16 * 255 + maxval / 2) / maxval).min(255) as u8;
                let g = ((g16 * 255 + maxval / 2) / maxval).min(255) as u8;
                let b = ((b16 * 255 + maxval / 2) / maxval).min(255) as u8;
                pixels.push(Image::rgb(r, g, b));
            }
        }
    } else {
        for _ in 0..count {
            let rv = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
            let gv = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
            let bv = parse_u32_ascii(next_ppm_token(bytes, &mut pos)?)?;
            let r = ((rv.min(maxval) * 255 + maxval / 2) / maxval).min(255) as u8;
            let g = ((gv.min(maxval) * 255 + maxval / 2) / maxval).min(255) as u8;
            let b = ((bv.min(maxval) * 255 + maxval / 2) / maxval).min(255) as u8;
            pixels.push(Image::rgb(r, g, b));
        }
    }

    Some(Image {
        width: w,
        height: h,
        pixels,
    })
}

// ============================================================================
// PNG Encoder & Decoder (ISO 15948 / RFC 1950 / RFC 1951)
// ============================================================================

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= MOD;
        s2 %= MOD;
    }
    (s2 << 16) | s1
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let c = crc32(&out[start..]);
    out.extend_from_slice(&c.to_be_bytes());
}

fn filter_row(filter: u8, cur: &[u8], prev: &[u8], bpp: usize, dst: &mut [u8]) -> u64 {
    let mut score = 0u64;
    for i in 0..cur.len() {
        let a = if i >= bpp { cur[i - bpp] } else { 0 };
        let b = prev[i];
        let c = if i >= bpp { prev[i - bpp] } else { 0 };
        let v = match filter {
            0 => cur[i],
            1 => cur[i].wrapping_sub(a),
            2 => cur[i].wrapping_sub(b),
            3 => cur[i].wrapping_sub((((a as u16) + (b as u16)) >> 1) as u8),
            4 => cur[i].wrapping_sub(paeth(a, b, c)),
            _ => cur[i],
        };
        dst[i] = v;
        score += (v as i8 as i32).unsigned_abs() as u64;
    }
    score
}

/// Bit writer for RFC 1951 DEFLATE streams (LSB-first packing).
struct BitWriter {
    out: Vec<u8>,
    bitbuf: u32,
    bitcnt: u8,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            bitbuf: 0,
            bitcnt: 0,
        }
    }

    #[inline]
    fn write_bits_lsb(&mut self, val: u32, nbits: u8) {
        self.bitbuf |= (val & ((1u32 << nbits) - 1)) << self.bitcnt;
        self.bitcnt += nbits;
        while self.bitcnt >= 8 {
            self.out.push((self.bitbuf & 0xFF) as u8);
            self.bitbuf >>= 8;
            self.bitcnt -= 8;
        }
    }

    /// Writes a canonical Huffman code MSB-first into the LSB-first stream.
    #[inline]
    fn write_huff_msb(&mut self, code: u16, nbits: u8) {
        let mut rev = 0u32;
        for i in 0..nbits {
            if (code & (1u16 << (nbits - 1 - i))) != 0 {
                rev |= 1u32 << i;
            }
        }
        self.write_bits_lsb(rev, nbits);
    }

    fn write_fixed_lit(&mut self, sym: u16) {
        match sym {
            0..=143 => self.write_huff_msb(0x30 + sym, 8),
            144..=255 => self.write_huff_msb(0x190 + (sym - 144), 9),
            256..=279 => self.write_huff_msb(sym - 256, 7),
            280..=287 => self.write_huff_msb(0xC0 + (sym - 280), 8),
            _ => {}
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bitcnt > 0 {
            self.out.push((self.bitbuf & 0xFF) as u8);
            self.bitbuf = 0;
            self.bitcnt = 0;
        }
        self.out
    }
}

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
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn encode_len_sym(length: usize) -> (u16, u8, u32) {
    let l = length as u16;
    if l == 258 {
        return (285, 0, 0);
    }
    let mut idx = 0usize;
    while idx + 1 < 28 && LEN_BASE[idx + 1] <= l {
        idx += 1;
    }
    (257 + idx as u16, LEN_EXTRA[idx], (l - LEN_BASE[idx]) as u32)
}

fn encode_dist_sym(dist: usize) -> (u16, u8, u32) {
    let d = dist as u16;
    let mut idx = 0usize;
    while idx + 1 < 30 && DIST_BASE[idx + 1] <= d {
        idx += 1;
    }
    (idx as u16, DIST_EXTRA[idx], (d - DIST_BASE[idx]) as u32)
}

/// Fast single-probe hash LZ77 + Fixed Huffman DEFLATE encoder.
fn deflate_fixed_lz77(input: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new(input.len() / 2 + 32);
    // BFINAL = 1 (1 bit), BTYPE = 01 (fixed Huffman, 2 bits)
    bw.write_bits_lsb(1, 1);
    bw.write_bits_lsb(1, 2);

    const HASH_BITS: usize = 12;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let mut head = vec![u32::MAX; HASH_SIZE];

    let hash3 = |pos: usize| -> usize {
        let v = ((input[pos] as usize) << 16)
            ^ ((input[pos + 1] as usize) << 8)
            ^ (input[pos + 2] as usize);
        ((v.wrapping_mul(0x1E35_A7BD)) >> (32 - HASH_BITS)) & (HASH_SIZE - 1)
    };

    let mut pos = 0usize;
    let len = input.len();
    while pos < len {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if pos + 3 <= len {
            let h = hash3(pos);
            let prev = head[h];
            head[h] = pos as u32;

            // Check distance-1 run (huge win on PNG filtered scanlines!) and hash candidate.
            if pos > 0 && input[pos] == input[pos - 1] {
                let max_l = (len - pos).min(258);
                let mut m = 0usize;
                while m < max_l && input[pos + m] == input[pos - 1] {
                    m += 1;
                }
                if m >= 3 {
                    best_len = m;
                    best_dist = 1;
                }
            }

            if prev != u32::MAX {
                let p = prev as usize;
                let dist = pos - p;
                if dist >= 1 && dist <= 32768 && input[p] == input[pos] && input[p + 1] == input[pos + 1] && input[p + 2] == input[pos + 2] {
                    let max_l = (len - pos).min(258);
                    let mut m = 3usize;
                    while m < max_l && input[p + m] == input[pos + m] {
                        m += 1;
                    }
                    if m > best_len {
                        best_len = m;
                        best_dist = dist;
                    }
                }
            }
        }

        if best_len >= 3 {
            let (lsym, lextra, lval) = encode_len_sym(best_len);
            bw.write_fixed_lit(lsym);
            if lextra > 0 {
                bw.write_bits_lsb(lval, lextra);
            }
            let (dsym, dextra, dval) = encode_dist_sym(best_dist);
            bw.write_huff_msb(dsym, 5);
            if dextra > 0 {
                bw.write_bits_lsb(dval, dextra);
            }
            // Populate hash for a few skipped positions to preserve match quality cheaply.
            let step_end = (pos + best_len).min(len.saturating_sub(2));
            let mut k = pos + 1;
            let limit = (pos + 4).min(step_end);
            while k < limit {
                head[hash3(k)] = k as u32;
                k += 1;
            }
            pos += best_len;
        } else {
            bw.write_fixed_lit(input[pos] as u16);
            pos += 1;
        }
    }

    bw.write_fixed_lit(256); // End of block
    bw.finish()
}

fn deflate_stored(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + (input.len() / 65535 + 1) * 5 + 8);
    if input.is_empty() {
        out.push(1); // BFINAL=1, BTYPE=00
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        return out;
    }
    let mut off = 0usize;
    while off < input.len() {
        let chunk_len = (input.len() - off).min(65535);
        let is_final = off + chunk_len >= input.len();
        out.push(if is_final { 1 } else { 0 });
        let l = chunk_len as u16;
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&(!l).to_le_bytes());
        out.extend_from_slice(&input[off..off + chunk_len]);
        off += chunk_len;
    }
    out
}

fn zlib_compress(input: &[u8], compress: bool) -> Vec<u8> {
    let body = if compress {
        let comp = deflate_fixed_lz77(input);
        let stored_size = input.len() + (input.len() / 65535 + 1) * 5;
        if comp.len() < stored_size {
            comp
        } else {
            deflate_stored(input)
        }
    } else {
        deflate_stored(input)
    };
    let mut z = Vec::with_capacity(2 + body.len() + 4);
    z.push(0x78); // CMF: deflate, 32K window
    z.push(0x01); // FLG: no dict, check bits valid (0x7801 % 31 == 0)
    z.extend_from_slice(&body);
    z.extend_from_slice(&adler32(input).to_be_bytes());
    z
}

/// Encodes `img` to a standard-compliant PNG.
/// When `oxi_opt` is true, automatically reduces pure-grayscale images to color type 0,
/// selects the best PNG filter per scanline (None/Sub/Up/Avg/Paeth), and compresses with LZ77 DEFLATE.
pub fn encode_png(img: &Image, oxi_opt: bool) -> Option<Vec<u8>> {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 || img.pixels.len() != w * h {
        return None;
    }

    let gray_mode = oxi_opt && img.is_grayscale();
    let color_type: u8 = if gray_mode { 0 } else { 2 };
    let bpp: usize = if gray_mode { 1 } else { 3 };
    let stride = w * bpp;

    let mut filtered = Vec::new();
    filtered.try_reserve_exact((stride + 1).checked_mul(h)?).ok()?;
    let mut prev_row = vec![0u8; stride];
    let mut cur_row = vec![0u8; stride];
    let mut trial = vec![0u8; stride];
    let mut best_buf = vec![0u8; stride];

    for y in 0..h {
        let row_px = &img.pixels[y * w..(y + 1) * w];
        if gray_mode {
            for (x, &px) in row_px.iter().enumerate() {
                cur_row[x] = ((px >> 16) & 0xFF) as u8;
            }
        } else {
            for (x, &px) in row_px.iter().enumerate() {
                let (r, g, b) = Image::unpack(px);
                cur_row[x * 3] = r;
                cur_row[x * 3 + 1] = g;
                cur_row[x * 3 + 2] = b;
            }
        }

        if oxi_opt {
            let mut best_f = 0u8;
            let mut best_score = u64::MAX;
            for f in 0u8..=4 {
                let score = filter_row(f, &cur_row, &prev_row, bpp, &mut trial);
                if score < best_score {
                    best_score = score;
                    best_f = f;
                    best_buf.copy_from_slice(&trial);
                }
            }
            filtered.push(best_f);
            filtered.extend_from_slice(&best_buf);
        } else {
            // Fast mode: Sub filter on row + fast DEFLATE
            let _ = filter_row(1, &cur_row, &prev_row, bpp, &mut trial);
            filtered.push(1);
            filtered.extend_from_slice(&trial);
        }
        prev_row.copy_from_slice(&cur_row);
    }

    let idat = zlib_compress(&filtered, true);

    let mut png = Vec::with_capacity(64 + idat.len());
    png.extend_from_slice(&PNG_SIG);

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = color_type;
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace = none
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &idat);
    push_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

// ============================================================================
// RFC 1951 Inflate + PNG Decoder
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bitbuf: u32,
    bitcnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bitbuf: 0,
            bitcnt: 0,
        }
    }

    fn ensure(&mut self, n: u8) -> Option<()> {
        while self.bitcnt < n {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bitbuf |= (b as u32) << self.bitcnt;
            self.bitcnt += 8;
        }
        Some(())
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        self.ensure(n)?;
        let v = self.bitbuf & ((1u32 << n) - 1);
        self.bitbuf >>= n;
        self.bitcnt -= n;
        Some(v)
    }

    fn align_byte(&mut self) {
        let drop = self.bitcnt & 7;
        self.bitbuf >>= drop;
        self.bitcnt -= drop;
    }

    fn read_u16_aligned(&mut self) -> Option<u16> {
        let lo = self.read_bits(8)? as u8;
        let hi = self.read_bits(8)? as u8;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn read_byte_aligned(&mut self) -> Option<u8> {
        Some(self.read_bits(8)? as u8)
    }
}

struct HuffTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTree {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        let mut total = 0usize;
        for &l in lengths {
            if l > 15 {
                return None;
            }
            if l > 0 {
                counts[l as usize] = counts[l as usize].checked_add(1)?;
                total += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut acc = 0u16;
        for bits in 1..16 {
            offsets[bits] = acc;
            acc = acc.checked_add(counts[bits])?;
        }
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize] as usize;
                offsets[l as usize] += 1;
                if idx < symbols.len() {
                    symbols[idx] = sym as u16;
                }
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=15 {
            code |= br.read_bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

fn fixed_trees() -> Option<(HuffTree, HuffTree)> {
    let mut lit = [0u8; 288];
    lit[0..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    Some((HuffTree::from_lengths(&lit)?, HuffTree::from_lengths(&dist)?))
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 6 {
        return None;
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) << 8) | (flg as u16)) % 31 != 0 {
        return None;
    }
    let mut start = 2usize;
    if (flg & 0x20) != 0 {
        start += 4;
    }
    if start >= data.len() {
        return None;
    }

    let mut br = BitReader::new(&data[start..]);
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
                    return None;
                }
                if out.len().checked_add(len as usize)? > MAX_INFLATE_BYTES {
                    return None;
                }
                for _ in 0..len {
                    out.push(br.read_byte_aligned()?);
                }
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_trees()?
                } else {
                    const CL_ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    if hlit > 286 || hdist > 30 {
                        return None;
                    }
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let cl_tree = HuffTree::from_lengths(&cl_lens)?;
                    let total = hlit + hdist;
                    let mut lens = Vec::with_capacity(total);
                    while lens.len() < total {
                        let sym = cl_tree.decode(&mut br)?;
                        match sym {
                            0..=15 => lens.push(sym as u8),
                            16 => {
                                let prev = *lens.last()?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep {
                                    lens.push(prev);
                                }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep {
                                    lens.push(0);
                                }
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep {
                                    lens.push(0);
                                }
                            }
                            _ => return None,
                        }
                    }
                    if lens.len() != total {
                        return None;
                    }
                    (
                        HuffTree::from_lengths(&lens[..hlit])?,
                        HuffTree::from_lengths(&lens[hlit..])?,
                    )
                };

                loop {
                    let sym = lit_tree.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= MAX_INFLATE_BYTES {
                            return None;
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let lidx = (sym - 257) as usize;
                        let length = LEN_BASE[lidx] as usize + br.read_bits(LEN_EXTRA[lidx])? as usize;
                        let dsym = dist_tree.decode(&mut br)? as usize;
                        if dsym >= 30 {
                            return None;
                        }
                        let dist = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym])? as usize;
                        if dist == 0 || dist > out.len() {
                            return None;
                        }
                        if out.len().checked_add(length)? > MAX_INFLATE_BYTES {
                            return None;
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    } else {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        if bfinal != 0 {
            break;
        }
    }
    Some(out)
}

pub fn decode_png(bytes: &[u8]) -> Option<Image> {
    if bytes.len() < 33 || bytes[..8] != PNG_SIG {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut got_ihdr = false;
    let mut palette: Vec<(u8, u8, u8)> = Vec::new();
    let mut idat = Vec::new();

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        let crc_end = data_end.checked_add(4)?;
        if crc_end > bytes.len() {
            return None;
        }
        let chunk_data = &bytes[data_start..data_end];
        match ctype {
            b"IHDR" => {
                if len != 13 {
                    return None;
                }
                width = u32::from_be_bytes([chunk_data[0], chunk_data[1], chunk_data[2], chunk_data[3]]);
                height = u32::from_be_bytes([chunk_data[4], chunk_data[5], chunk_data[6], chunk_data[7]]);
                bit_depth = chunk_data[8];
                color_type = chunk_data[9];
                if chunk_data[10] != 0 || chunk_data[11] != 0 {
                    return None;
                }
                interlace = chunk_data[12];
                got_ihdr = true;
            }
            b"PLTE" => {
                if len % 3 != 0 {
                    return None;
                }
                palette.clear();
                for rgb in chunk_data.chunks_exact(3) {
                    palette.push((rgb[0], rgb[1], rgb[2]));
                }
            }
            b"IDAT" => {
                if idat.len().checked_add(len)? > MAX_INFLATE_BYTES {
                    return None;
                }
                idat.extend_from_slice(chunk_data);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = crc_end;
    }

    if !got_ihdr
        || width == 0
        || height == 0
        || width > MAX_IMAGE_DIM
        || height > MAX_IMAGE_DIM
        || bit_depth != 8
        || interlace != 0
    {
        return None;
    }

    let bpp = match color_type {
        0 => 1usize, // Grayscale
        2 => 3usize, // RGB
        3 => 1usize, // Indexed
        4 => 2usize, // Grayscale + Alpha
        6 => 4usize, // RGBA
        _ => return None,
    };

    let w = width as usize;
    let h = height as usize;
    let stride = w.checked_mul(bpp)?;
    let expected = (stride + 1).checked_mul(h)?;
    let raw = inflate_zlib(&idat)?;
    if raw.len() < expected {
        return None;
    }

    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(w.checked_mul(h)?).ok()?;

    for y in 0..h {
        let base = y * (stride + 1);
        let ftype = raw[base];
        let src = &raw[base + 1..base + 1 + stride];
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match ftype {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add((((a as u16) + (b as u16)) >> 1) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
        }

        match color_type {
            0 => {
                for &g in &cur {
                    pixels.push(Image::rgb(g, g, g));
                }
            }
            2 => {
                for rgb in cur.chunks_exact(3) {
                    pixels.push(Image::rgb(rgb[0], rgb[1], rgb[2]));
                }
            }
            3 => {
                for &idx in &cur {
                    let (r, g, b) = palette.get(idx as usize).copied().unwrap_or((0, 0, 0));
                    pixels.push(Image::rgb(r, g, b));
                }
            }
            4 => {
                for ga in cur.chunks_exact(2) {
                    let v = ((ga[0] as u16 * ga[1] as u16 + 127) / 255) as u8;
                    pixels.push(Image::rgb(v, v, v));
                }
            }
            6 => {
                for rgba in cur.chunks_exact(4) {
                    let a = rgba[3] as u16;
                    let bg = 24u16 * (255 - a);
                    let r = ((rgba[0] as u16 * a + bg + 127) / 255) as u8;
                    let g = ((rgba[1] as u16 * a + bg + 127) / 255) as u8;
                    let b = ((rgba[2] as u16 * a + bg + 127) / 255) as u8;
                    pixels.push(Image::rgb(r, g, b));
                }
            }
            _ => return None,
        }
        prev.copy_from_slice(&cur);
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}
