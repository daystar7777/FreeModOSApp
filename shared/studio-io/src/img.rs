//! Pure-Rust `no_std + alloc` image codec: PNG (decode + heap-safe encode), BMP (24/32-bit),
//! PPM (P6/P3), and Baseline JPEG (SOF0 YCbCr/Grayscale Huffman decoder).
//!
//! Pixel format: straight-alpha `0xAARRGGBB` (`u32`).

use alloc::{format, string::String, vec, vec::Vec};

use crate::deflate::{crc32, zlib_compress_heap, zlib_decompress};

pub const MAX_IMAGE_DIM: u32 = 2048;
pub const MAX_IMAGE_PIXELS: usize = 2048 * 2048;
const MAX_PNG_INFLATED: usize = 24 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl RgbaImage {
    #[inline]
    pub const fn pack(r: u8, g: u8, b: u8, a: u8) -> u32 {
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    #[inline]
    pub const fn unpack(px: u32) -> (u8, u8, u8, u8) {
        (
            ((px >> 16) & 0xFF) as u8,
            ((px >> 8) & 0xFF) as u8,
            (px & 0xFF) as u8,
            ((px >> 24) & 0xFF) as u8,
        )
    }

    pub fn new(width: u32, height: u32, fill: u32) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
            return None;
        }
        let n = (width as usize).checked_mul(height as usize)?;
        if n > MAX_IMAGE_PIXELS {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: vec![fill; n],
        })
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u32 {
        if x < self.width && y < self.height {
            self.pixels[(y as usize) * (self.width as usize) + (x as usize)]
        } else {
            0
        }
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, px: u32) {
        if x < self.width && y < self.height {
            self.pixels[(y as usize) * (self.width as usize) + (x as usize)] = px;
        }
    }
}

fn read_u16_be(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn read_u32_be(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i32_le(b: &[u8], off: usize) -> Option<i32> {
    let s = b.get(off..off + 4)?;
    Some(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

// ============================================================================
// PNG Encoder & Decoder (100% stack-safe via zlib_compress_heap)
// ============================================================================

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn push_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let c = crc32(&out[start..]);
    out.extend_from_slice(&c.to_be_bytes());
}

/// Encode an `RgbaImage` as a standard 8-bit RGBA PNG (color type 6, Sub filter).
pub fn encode_png(img: &RgbaImage) -> Vec<u8> {
    let w = img.width as usize;
    let h = img.height as usize;
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw.push(1); // Filter 1 = Sub (improves compression dramatically for UI/graphics)
        let row = &img.pixels[y * w..(y + 1) * w];
        let mut prev = [0u8; 4];
        for &px in row {
            let (r, g, b, a) = RgbaImage::unpack(px);
            let cur = [r, g, b, a];
            raw.push(cur[0].wrapping_sub(prev[0]));
            raw.push(cur[1].wrapping_sub(prev[1]));
            raw.push(cur[2].wrapping_sub(prev[2]));
            raw.push(cur[3].wrapping_sub(prev[3]));
            prev = cur;
        }
    }
    let idat = zlib_compress_heap(&raw);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&img.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&img.height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;

    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(&PNG_SIG);
    push_png_chunk(&mut out, b"IHDR", &ihdr);
    push_png_chunk(&mut out, b"IDAT", &idat);
    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let ai = a as i32;
    let bi = b as i32;
    let ci = c as i32;
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decode standard PNG (non-interlaced; color types 0, 2, 3, 4, 6; bit depth 8/16; PLTE/tRNS).
pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 33 || bytes[0..8] != PNG_SIG {
        return Err(String::from("Invalid PNG signature"));
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut got_ihdr = false;

    while pos + 12 <= bytes.len() {
        let len = read_u32_be(bytes, pos).unwrap_or(0) as usize;
        let tag = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| String::from("PNG chunk overflow"))?;
        if data_end + 4 > bytes.len() {
            return Err(String::from("PNG truncated chunk"));
        }
        let data = &bytes[data_start..data_end];
        pos = data_end + 4;

        match tag {
            b"IHDR" => {
                if data.len() < 13 {
                    return Err(String::from("PNG short IHDR"));
                }
                width = read_u32_be(data, 0).unwrap_or(0);
                height = read_u32_be(data, 4).unwrap_or(0);
                bit_depth = data[8];
                color_type = data[9];
                interlace = data[12];
                got_ihdr = true;
            }
            b"PLTE" => {
                for c in data.chunks_exact(3) {
                    palette.push([c[0], c[1], c[2]]);
                }
            }
            b"tRNS" => {
                trns.extend_from_slice(data);
            }
            b"IDAT" => {
                if idat.len() + data.len() > 8 * 1024 * 1024 {
                    return Err(String::from("PNG IDAT exceeds limit"));
                }
                idat.extend_from_slice(data);
            }
            b"IEND" => break,
            _ => {}
        }
    }

    if !got_ihdr || width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(String::from("PNG invalid dimensions"));
    }
    if interlace != 0 {
        return Err(String::from("PNG Adam7 interlacing unsupported"));
    }
    if bit_depth != 8 && bit_depth != 16 {
        return Err(format!("PNG unsupported bit depth {bit_depth}"));
    }
    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(format!("PNG unsupported color type {color_type}")),
    };
    let bpp = channels * (bit_depth as usize / 8);
    let stride = (width as usize) * bpp;
    let raw = zlib_decompress(&idat, MAX_PNG_INFLATED)?;
    if raw.len() < (height as usize) * (stride + 1) {
        return Err(String::from("PNG decompressed stream truncated"));
    }

    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut pixels = vec![0u32; (width as usize) * (height as usize)];

    for y in 0..height as usize {
        let row_off = y * (stride + 1);
        let filter = raw[row_off];
        let src = &raw[row_off + 1..row_off + 1 + stride];
        match filter {
            0 => cur.copy_from_slice(src),
            1 => {
                for i in 0..stride {
                    let a = if i >= bpp { cur[i - bpp] } else { 0 };
                    cur[i] = src[i].wrapping_add(a);
                }
            }
            2 => {
                for i in 0..stride {
                    cur[i] = src[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 0..stride {
                    let a = if i >= bpp { cur[i - bpp] as u16 } else { 0 };
                    let b = prev[i] as u16;
                    cur[i] = src[i].wrapping_add(((a + b) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..stride {
                    let a = if i >= bpp { cur[i - bpp] } else { 0 };
                    let b = prev[i];
                    let c = if i >= bpp { prev[i - bpp] } else { 0 };
                    cur[i] = src[i].wrapping_add(paeth(a, b, c));
                }
            }
            _ => return Err(format!("PNG invalid filter {filter}")),
        }

        let dst_row = &mut pixels[y * (width as usize)..(y + 1) * (width as usize)];
        let step = if bit_depth == 16 { 2 } else { 1 };
        for x in 0..width as usize {
            let o = x * bpp;
            dst_row[x] = match color_type {
                0 => {
                    let g = cur[o];
                    RgbaImage::pack(g, g, g, 255)
                }
                2 => RgbaImage::pack(cur[o], cur[o + step], cur[o + step * 2], 255),
                3 => {
                    let idx = cur[o] as usize;
                    let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                    let a = trns.get(idx).copied().unwrap_or(255);
                    RgbaImage::pack(rgb[0], rgb[1], rgb[2], a)
                }
                4 => {
                    let g = cur[o];
                    let a = cur[o + step];
                    RgbaImage::pack(g, g, g, a)
                }
                6 => RgbaImage::pack(
                    cur[o],
                    cur[o + step],
                    cur[o + step * 2],
                    cur[o + step * 3],
                ),
                _ => 0xFF00_0000,
            };
        }
        core::mem::swap(&mut prev, &mut cur);
    }

    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// BMP 24/32-bit Reader & Writer
// ============================================================================

pub fn encode_bmp(img: &RgbaImage) -> Vec<u8> {
    let w = img.width as usize;
    let h = img.height as usize;
    let row_bytes = (w * 3 + 3) & !3;
    let img_bytes = row_bytes * h;
    let file_size = 54 + img_bytes;
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(img_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let pad = row_bytes - w * 3;
    for y in (0..h).rev() {
        for x in 0..w {
            let (r, g, b, _) = RgbaImage::unpack(img.pixels[y * w + x]);
            out.push(b);
            out.push(g);
            out.push(r);
        }
        for _ in 0..pad {
            out.push(0);
        }
    }
    out
}

pub fn decode_bmp(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return Err(String::from("Invalid BMP signature"));
    }
    let off = read_u32_le(bytes, 10).unwrap_or(54) as usize;
    let w_i = read_i32_le(bytes, 18).unwrap_or(0);
    let h_i = read_i32_le(bytes, 22).unwrap_or(0);
    let bpp = read_u16_le(bytes, 28).unwrap_or(0);
    let comp = read_u32_le(bytes, 30).unwrap_or(0);
    if w_i <= 0 || h_i == 0 || comp != 0 || (bpp != 24 && bpp != 32) {
        return Err(String::from("Unsupported BMP format"));
    }
    let width = w_i as u32;
    let top_down = h_i < 0;
    let height = h_i.unsigned_abs();
    if width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(String::from("BMP dimensions too large"));
    }
    let stride = if bpp == 24 {
        ((width as usize) * 3 + 3) & !3
    } else {
        (width as usize) * 4
    };
    let mut pixels = vec![0u32; (width as usize) * (height as usize)];
    for row in 0..height as usize {
        let src_y = if top_down { row } else { (height as usize) - 1 - row };
        let row_start = off + src_y * stride;
        if row_start + (width as usize) * (bpp as usize / 8) > bytes.len() {
            return Err(String::from("BMP truncated pixel data"));
        }
        for x in 0..width as usize {
            let p = row_start + x * (bpp as usize / 8);
            let b = bytes[p];
            let g = bytes[p + 1];
            let r = bytes[p + 2];
            let a = if bpp == 32 { bytes[p + 3] } else { 255 };
            pixels[row * (width as usize) + x] = RgbaImage::pack(r, g, b, if a == 0 && bpp == 32 { 255 } else { a });
        }
    }
    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// PPM P6 Reader & Writer
// ============================================================================

pub fn encode_ppm(img: &RgbaImage) -> Vec<u8> {
    let hdr = format!("P6\n{} {}\n255\n", img.width, img.height);
    let mut out = Vec::with_capacity(hdr.len() + img.pixels.len() * 3);
    out.extend_from_slice(hdr.as_bytes());
    for &px in &img.pixels {
        let (r, g, b, _) = RgbaImage::unpack(px);
        out.push(r);
        out.push(g);
        out.push(b);
    }
    out
}

pub fn decode_ppm(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 8 || bytes[0] != b'P' || (bytes[1] != b'6' && bytes[1] != b'3') {
        return Err(String::from("Invalid PPM header"));
    }
    let binary = bytes[1] == b'6';
    let mut pos = 2usize;
    let next_token = |b: &[u8], p: &mut usize| -> Option<usize> {
        loop {
            while *p < b.len() && b[*p].is_ascii_whitespace() {
                *p += 1;
            }
            if *p < b.len() && b[*p] == b'#' {
                while *p < b.len() && b[*p] != b'\n' {
                    *p += 1;
                }
            } else {
                break;
            }
        }
        let start = *p;
        while *p < b.len() && !b[*p].is_ascii_whitespace() {
            *p += 1;
        }
        core::str::from_utf8(&b[start..*p]).ok()?.parse().ok()
    };
    let w = next_token(bytes, &mut pos).ok_or_else(|| String::from("PPM missing width"))? as u32;
    let h = next_token(bytes, &mut pos).ok_or_else(|| String::from("PPM missing height"))? as u32;
    let maxv = next_token(bytes, &mut pos).ok_or_else(|| String::from("PPM missing maxval"))?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM || maxv == 0 || maxv > 255 {
        return Err(String::from("PPM invalid header"));
    }
    if pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    let count = (w as usize) * (h as usize);
    let mut pixels = vec![0u32; count];
    if binary {
        if pos + count * 3 > bytes.len() {
            return Err(String::from("PPM truncated"));
        }
        for i in 0..count {
            let o = pos + i * 3;
            pixels[i] = RgbaImage::pack(bytes[o], bytes[o + 1], bytes[o + 2], 255);
        }
    } else {
        for slot in &mut pixels {
            let r = next_token(bytes, &mut pos).unwrap_or(0) as u8;
            let g = next_token(bytes, &mut pos).unwrap_or(0) as u8;
            let b = next_token(bytes, &mut pos).unwrap_or(0) as u8;
            *slot = RgbaImage::pack(r, g, b, 255);
        }
    }
    Ok(RgbaImage {
        width: w,
        height: h,
        pixels,
    })
}

// ============================================================================
// Baseline JPEG (SOF0 8-bit YCbCr 4:4:4 / 4:2:0 / 4:2:2 & Grayscale) Decoder
// ============================================================================

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27,
    20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58,
    59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone, Default)]
struct HuffTable {
    codes: Vec<(u16, u8, u8)>, // (code, len, sym)
}

impl HuffTable {
    fn build(counts: &[u8; 16], syms: &[u8]) -> Self {
        let mut codes = Vec::with_capacity(syms.len());
        let mut code: u16 = 0;
        let mut si = 0usize;
        for (bits, &cnt) in counts.iter().enumerate() {
            let len = (bits + 1) as u8;
            for _ in 0..cnt {
                if si < syms.len() {
                    codes.push((code, len, syms[si]));
                    si += 1;
                }
                code = code.wrapping_add(1);
            }
            code <<= 1;
        }
        Self { codes }
    }
}

struct JpegBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
}

impl<'a> JpegBitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buf: 0,
            bits: 0,
        }
    }
    fn fill(&mut self) {
        while self.bits <= 24 && self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            if b == 0xFF {
                if self.pos < self.data.len() {
                    let next = self.data[self.pos];
                    if next == 0x00 {
                        self.pos += 1;
                    } else if (0xD0..=0xD7).contains(&next) {
                        self.pos += 1;
                        continue;
                    } else {
                        self.pos -= 1;
                        break;
                    }
                }
            }
            self.buf = (self.buf << 8) | (b as u32);
            self.bits += 8;
        }
    }
    fn read_bits(&mut self, n: u8) -> u32 {
        if n == 0 {
            return 0;
        }
        if self.bits < n {
            self.fill();
        }
        if self.bits < n {
            let v = self.buf << (n - self.bits);
            self.bits = 0;
            return v & ((1u32 << n) - 1);
        }
        self.bits -= n;
        (self.buf >> self.bits) & ((1u32 << n) - 1)
    }
    fn decode_huff(&mut self, tbl: &HuffTable) -> Option<u8> {
        let mut code: u16 = 0;
        let mut idx = 0usize;
        for len in 1..=16u8 {
            code = (code << 1) | (self.read_bits(1) as u16);
            while idx < tbl.codes.len() && tbl.codes[idx].1 < len {
                idx += 1;
            }
            let mut j = idx;
            while j < tbl.codes.len() && tbl.codes[j].1 == len {
                if tbl.codes[j].0 == code {
                    return Some(tbl.codes[j].2);
                }
                j += 1;
            }
        }
        None
    }
}

#[inline]
fn jpeg_extend(v: u32, bits: u8) -> i32 {
    if bits == 0 {
        0
    } else if v < (1u32 << (bits - 1)) {
        (v as i32) - ((1i32 << bits) - 1)
    } else {
        v as i32
    }
}

/// Integer 1D 8-point IDCT (fixed-point scaled by 2048, zero floats!).
fn idct_1d(s: &[i32; 8], d: &mut [i32; 8], shift: u32) {
    // Cosine table * 2048: c[k] = round(cos(k * pi / 16) * 2048)
    const C: [i32; 8] = [2048, 2009, 1892, 1703, 1448, 1138, 784, 399];
    // cos((2*x + 1) * u * pi / 16)
    for x in 0..8 {
        let mut sum = s[0] * 1448; // c0 = 1/sqrt(2) * 2048
        for u in 1..8 {
            let idx = ((2 * x + 1) * u) & 31;
            let (q, rem) = (idx / 8, idx % 8);
            let cos_val = match q {
                0 => C[rem],
                1 => -C[8 - rem],
                2 => -C[rem],
                _ => C[8 - rem],
            };
            sum += s[u] * cos_val;
        }
        d[x] = (sum + (1 << (shift - 1))) >> shift;
    }
}

fn idct_8x8(block: &[i32; 64], out: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    for r in 0..8 {
        let mut row = [0i32; 8];
        row.copy_from_slice(&block[r * 8..r * 8 + 8]);
        let mut res = [0i32; 8];
        idct_1d(&row, &mut res, 12);
        tmp[r * 8..r * 8 + 8].copy_from_slice(&res);
    }
    for c in 0..8 {
        let mut col = [0i32; 8];
        for r in 0..8 {
            col[r] = tmp[r * 8 + c];
        }
        let mut res = [0i32; 8];
        idct_1d(&col, &mut res, 12);
        for r in 0..8 {
            out[r * 8 + c] = (res[r] + 128).clamp(0, 255);
        }
    }
}

/// Decode a standard Baseline DCT JPEG (`SOF0`) into an `RgbaImage`.
pub fn decode_jpeg(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(String::from("Invalid JPEG SOI"));
    }
    let mut pos = 2usize;
    let mut qtables = vec![[16u16; 64]; 4];
    let mut dc_huff: Vec<HuffTable> = vec![HuffTable::default(); 4];
    let mut ac_huff: Vec<HuffTable> = vec![HuffTable::default(); 4];
    let mut width = 0u32;
    let mut height = 0u32;
    // (id, h_samp, v_samp, qt_id, dc_tbl, ac_tbl)
    let mut comps: Vec<(u8, u8, u8, usize, usize, usize)> = Vec::new();
    let mut restart_interval = 0u16;
    let mut sos_data_start = None;

    while pos + 4 <= bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0x00 {
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        let seg_len = read_u16_be(bytes, pos).ok_or_else(|| String::from("JPEG short segment"))? as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err(String::from("JPEG truncated segment"));
        }
        let seg = &bytes[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xDB => {
                // DQT
                let mut i = 0usize;
                while i < seg.len() {
                    let pq = seg[i] >> 4;
                    let tq = (seg[i] & 0x0F) as usize;
                    i += 1;
                    if tq >= 4 {
                        break;
                    }
                    if pq == 0 && i + 64 <= seg.len() {
                        for k in 0..64 {
                            qtables[tq][ZIGZAG[k]] = seg[i + k] as u16;
                        }
                        i += 64;
                    } else if pq == 1 && i + 128 <= seg.len() {
                        for k in 0..64 {
                            qtables[tq][ZIGZAG[k]] = read_u16_be(seg, i + k * 2).unwrap_or(16);
                        }
                        i += 128;
                    } else {
                        break;
                    }
                }
            }
            0xC4 => {
                // DHT
                let mut i = 0usize;
                while i + 17 <= seg.len() {
                    let tc = seg[i] >> 4;
                    let th = (seg[i] & 0x0F) as usize;
                    i += 1;
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[i..i + 16]);
                    i += 16;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    if i + total > seg.len() {
                        break;
                    }
                    let tbl = HuffTable::build(&counts, &seg[i..i + total]);
                    i += total;
                    if th < 4 {
                        if tc == 0 {
                            dc_huff[th] = tbl;
                        } else {
                            ac_huff[th] = tbl;
                        }
                    }
                }
            }
            0xDD => {
                if seg.len() >= 2 {
                    restart_interval = read_u16_be(seg, 0).unwrap_or(0);
                }
            }
            0xC0 => {
                // SOF0 Baseline DCT
                if seg.len() < 6 || seg[0] != 8 {
                    return Err(String::from("JPEG unsupported precision"));
                }
                height = read_u16_be(seg, 1).unwrap_or(0) as u32;
                width = read_u16_be(seg, 3).unwrap_or(0) as u32;
                let nf = seg[5] as usize;
                if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM || (nf != 1 && nf != 3) {
                    return Err(String::from("JPEG unsupported dimensions or channels"));
                }
                comps.clear();
                for c in 0..nf {
                    let o = 6 + c * 3;
                    if o + 3 > seg.len() {
                        return Err(String::from("JPEG short SOF0"));
                    }
                    let cid = seg[o];
                    let hs = (seg[o + 1] >> 4).max(1);
                    let vs = (seg[o + 1] & 0x0F).max(1);
                    let qt = (seg[o + 2] as usize).min(3);
                    comps.push((cid, hs, vs, qt, 0, 0));
                }
            }
            0xC2 => return Err(String::from("Progressive JPEG (SOF2) not supported; use baseline JPEG or PNG")),
            0xDA => {
                // SOS
                if seg.is_empty() {
                    return Err(String::from("JPEG empty SOS"));
                }
                let ns = seg[0] as usize;
                for c in 0..ns {
                    let o = 1 + c * 2;
                    if o + 2 > seg.len() {
                        break;
                    }
                    let cid = seg[o];
                    let td = ((seg[o + 1] >> 4) as usize).min(3);
                    let ta = ((seg[o + 1] & 0x0F) as usize).min(3);
                    if let Some(comp) = comps.iter_mut().find(|x| x.0 == cid) {
                        comp.4 = td;
                        comp.5 = ta;
                    }
                }
                sos_data_start = Some(pos);
                break;
            }
            _ => {}
        }
    }

    let data_start = sos_data_start.ok_or_else(|| String::from("JPEG missing SOS"))?;
    if comps.is_empty() || width == 0 || height == 0 {
        return Err(String::from("JPEG missing SOF0"));
    }
    let max_h = comps.iter().map(|c| c.1).max().unwrap_or(1) as usize;
    let max_v = comps.iter().map(|c| c.2).max().unwrap_or(1) as usize;
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcus_x = (width as usize).div_ceil(mcu_w);
    let mcus_y = (height as usize).div_ceil(mcu_h);

    let mut br = JpegBitReader::new(bytes, data_start);
    let mut dc_pred = [0i32; 4];
    let mut pixels = vec![0xFF00_0000u32; (width as usize) * (height as usize)];
    let mut mcu_idx = 0usize;

    // Heap scratch for one MCU (max 4x4 blocks per component)
    let mut comp_buf = vec![vec![0i32; mcu_w * mcu_h]; comps.len()];

    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0 && mcu_idx > 0 && (mcu_idx % restart_interval as usize) == 0 {
                dc_pred = [0; 4];
                br.bits = 0;
                br.buf = 0;
            }
            mcu_idx += 1;

            for (ci, &(_, hs, vs, qt, td, ta)) in comps.iter().enumerate() {
                let bw = (hs as usize) * 8;
                let bh = (vs as usize) * 8;
                let mut plane = vec![128i32; bw * bh];
                for by in 0..vs as usize {
                    for bx in 0..hs as usize {
                        let mut coeffs = [0i32; 64];
                        let s = br.decode_huff(&dc_huff[td]).unwrap_or(0);
                        let diff = jpeg_extend(br.read_bits(s & 0x0F), s & 0x0F);
                        dc_pred[ci] += diff;
                        coeffs[0] = dc_pred[ci] * (qtables[qt][0] as i32);

                        let mut k = 1usize;
                        while k < 64 {
                            let rs = br.decode_huff(&ac_huff[ta]).unwrap_or(0);
                            if rs == 0 {
                                break;
                            }
                            let run = (rs >> 4) as usize;
                            let sz = rs & 0x0F;
                            if sz == 0 {
                                if run == 15 {
                                    k += 16;
                                    continue;
                                }
                                break;
                            }
                            k += run;
                            if k >= 64 {
                                break;
                            }
                            let val = jpeg_extend(br.read_bits(sz), sz);
                            let z = ZIGZAG[k];
                            coeffs[z] = val * (qtables[qt][z] as i32);
                            k += 1;
                        }

                        let mut spatial = [0i32; 64];
                        idct_8x8(&coeffs, &mut spatial);
                        for py in 0..8 {
                            for px in 0..8 {
                                plane[(by * 8 + py) * bw + (bx * 8 + px)] = spatial[py * 8 + px];
                            }
                        }
                    }
                }
                // Upsample to MCU resolution (nearest neighbor)
                for y in 0..mcu_h {
                    let sy = (y * bh) / mcu_h;
                    for x in 0..mcu_w {
                        let sx = (x * bw) / mcu_w;
                        comp_buf[ci][y * mcu_w + x] = plane[sy * bw + sx];
                    }
                }
            }

            for y in 0..mcu_h {
                let gy = my * mcu_h + y;
                if gy >= height as usize {
                    break;
                }
                for x in 0..mcu_w {
                    let gx = mx * mcu_w + x;
                    if gx >= width as usize {
                        break;
                    }
                    let idx = y * mcu_w + x;
                    let px = if comps.len() == 1 {
                        let l = comp_buf[0][idx].clamp(0, 255) as u8;
                        RgbaImage::pack(l, l, l, 255)
                    } else {
                        let yy = comp_buf[0][idx];
                        let cb = comp_buf[1][idx] - 128;
                        let cr = comp_buf[2][idx] - 128;
                        let r = (yy + ((359 * cr) >> 8)).clamp(0, 255) as u8;
                        let g = (yy - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u8;
                        let b = (yy + ((454 * cb) >> 8)).clamp(0, 255) as u8;
                        RgbaImage::pack(r, g, b, 255)
                    };
                    pixels[gy * (width as usize) + gx] = px;
                }
            }
        }
    }

    Ok(RgbaImage {
        width,
        height,
        pixels,
    })
}

/// Auto-detect and decode PNG, BMP, PPM, or Baseline JPEG.
pub fn decode_image(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() >= 8 && bytes[0..8] == PNG_SIG {
        decode_png(bytes)
    } else if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
        decode_bmp(bytes)
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        decode_jpeg(bytes)
    } else if bytes.len() >= 2 && bytes[0] == b'P' && (bytes[1] == b'6' || bytes[1] == b'3') {
        decode_ppm(bytes)
    } else {
        Err(String::from("Unrecognized image format (expected PNG/BMP/PPM/JPEG)"))
    }
}
