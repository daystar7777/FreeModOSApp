//! Pure-Rust `no_std + alloc` multi-format image decoder, pixel transforms,
//! RGB histogram calculator, and procedural showcase generator for PicView.
//!
//! Supported formats:
//! - PNG: IHDR, PLTE, tRNS, IDAT (zlib inflate via `miniz_oxide::inflate`),
//!   all 5 scanline filters (None, Sub, Up, Average, Paeth), color types
//!   0 (Gray), 2 (RGB), 3 (Indexed/PLTE), 4 (Gray+Alpha), 6 (RGBA), 8-bit
//!   (plus 1/2/4/16-bit normalization and Adam7 interlacing).
//! - BMP: 24-bit and 32-bit uncompressed `BI_RGB`, bottom-up and top-down.
//! - PPM / PGM: `P6` binary RGB, `P3` ASCII RGB, `P5` binary gray, `P2` ASCII gray.
//! - TGA: uncompressed 24/32-bit truecolor (type 2), grayscale (type 3), and RLE (type 10).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Upper dimension guard to prevent OOM on malformed headers.
pub const MAX_IMAGE_DIM: u32 = 2048;
/// Maximum total pixels per decoded image (~16 MiB unpacked RGBA).
pub const MAX_IMAGE_PIXELS: usize = 2048 * 2048;
/// Maximum raw IDAT compressed buffer accepted from a single PNG.
const MAX_PNG_IDAT_BYTES: usize = 8 * 1024 * 1024;
/// Maximum inflated PNG scanline buffer accepted (~24 MiB).
const MAX_PNG_INFLATED_BYTES: usize = 24 * 1024 * 1024;

/// Recognized image container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Bmp,
    Ppm,
    Tga,
    Generated,
}

impl ImageFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Bmp => "BMP",
            Self::Ppm => "PPM",
            Self::Tga => "TGA",
            Self::Generated => "GEN",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let dot = name.rfind('.')?;
        let ext = &name[dot + 1..];
        if ext.eq_ignore_ascii_case("png") {
            Some(Self::Png)
        } else if ext.eq_ignore_ascii_case("bmp") {
            Some(Self::Bmp)
        } else if ext.eq_ignore_ascii_case("ppm") || ext.eq_ignore_ascii_case("pgm") {
            Some(Self::Ppm)
        } else if ext.eq_ignore_ascii_case("tga") {
            Some(Self::Tga)
        } else {
            None
        }
    }
}

/// Resampling filter for scaling and viewport blitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleFilter {
    Nearest,
    Bilinear,
}

impl ScaleFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nearest => "Nearest",
            Self::Bilinear => "Bilinear",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::Nearest => Self::Bilinear,
            Self::Bilinear => Self::Nearest,
        }
    }
}

/// Unpacked straight-alpha RGBA image stored as `0xAARRGGBB` per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl Image {
    #[inline]
    pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    #[inline]
    pub const fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
        Self::pack_rgba(r, g, b, 255)
    }

    #[inline]
    pub const fn unpack_rgba(px: u32) -> (u8, u8, u8, u8) {
        (
            ((px >> 16) & 0xFF) as u8,
            ((px >> 8) & 0xFF) as u8,
            (px & 0xFF) as u8,
            ((px >> 24) & 0xFF) as u8,
        )
    }

    pub fn new_solid(width: u32, height: u32, r: u8, g: u8, b: u8, a: u8) -> Option<Self> {
        let count = checked_pixel_count(width, height)?;
        Some(Self {
            width,
            height,
            pixels: vec![Self::pack_rgba(r, g, b, a); count],
        })
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.pixels.get(idx).copied().unwrap_or(0)
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, px: u32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if let Some(slot) = self.pixels.get_mut(idx) {
            *slot = px;
        }
    }

    #[inline]
    pub fn blend_over(&mut self, x: u32, y: u32, r: u8, g: u8, b: u8, a: u8) {
        if a == 0 || x >= self.width || y >= self.height {
            return;
        }
        if a == 255 {
            self.set(x, y, Self::pack_rgb(r, g, b));
            return;
        }
        let (dr, dg, db, da) = Self::unpack_rgba(self.get(x, y));
        let sa = a as u32;
        let inv = 255 - sa;
        let or = ((r as u32 * sa + dr as u32 * inv + 127) / 255) as u8;
        let og = ((g as u32 * sa + dg as u32 * inv + 127) / 255) as u8;
        let ob = ((b as u32 * sa + db as u32 * inv + 127) / 255) as u8;
        let oa = da.max(a);
        self.set(x, y, Self::pack_rgba(or, og, ob, oa));
    }

    pub fn pixel_count(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }
}

#[inline]
fn checked_pixel_count(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return None;
    }
    let count = (width as usize).checked_mul(height as usize)?;
    if count > MAX_IMAGE_PIXELS {
        return None;
    }
    Some(count)
}

// ============================================================================
// Auto-Detection Entry Point
// ============================================================================

/// Detect format and decode image bytes without ever panicking.
pub fn decode_image(data: &[u8], hint: Option<ImageFormat>) -> Option<(Image, ImageFormat)> {
    if data.len() < 4 {
        return None;
    }
    // Check strong magic signatures first regardless of filename extension.
    if data.len() >= 8 && data[..8] == PNG_SIG {
        return decode_png(data).map(|img| (img, ImageFormat::Png));
    }
    if data.len() >= 54 && data[0] == b'B' && data[1] == b'M' {
        return decode_bmp(data).map(|img| (img, ImageFormat::Bmp));
    }
    if data[0] == b'P' && matches!(data[1], b'2' | b'3' | b'5' | b'6') {
        if let Some(img) = decode_ppm(data) {
            return Some((img, ImageFormat::Ppm));
        }
    }
    if hint == Some(ImageFormat::Tga) || hint.is_none() {
        if let Some(img) = decode_tga(data) {
            return Some((img, ImageFormat::Tga));
        }
    }
    None
}

// ============================================================================
// PNG Decoder (IHDR, PLTE, tRNS, IDAT, all 5 filters, color types 0/2/3/4/6)
// ============================================================================

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[inline]
fn read_be_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn read_be_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

#[inline]
fn read_le_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn read_le_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn read_le_i32(data: &[u8], off: usize) -> Option<i32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
pub fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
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

fn unfilter_scanline(filter: u8, src: &[u8], prev: &[u8], dst: &mut [u8], bpp: usize) -> Option<()> {
    if src.len() != dst.len() || prev.len() != dst.len() || bpp == 0 {
        return None;
    }
    match filter {
        0 => {
            // None
            dst.copy_from_slice(src);
        }
        1 => {
            // Sub
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(a);
            }
        }
        2 => {
            // Up
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            // Average
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] as u16 } else { 0 };
                let b = prev[i] as u16;
                dst[i] = src[i].wrapping_add(((a + b) >> 1) as u8);
            }
        }
        4 => {
            // Paeth
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth_predictor(a, b, c));
            }
        }
        _ => return None,
    }
    Some(())
}

struct PngMeta<'a> {
    color_type: u8,
    bit_depth: u8,
    palette: &'a [[u8; 3]],
    trns: &'a [u8],
}

fn decode_png_row_pixel(row: &[u8], x: usize, meta: &PngMeta<'_>) -> Option<u32> {
    let bd = meta.bit_depth;
    match meta.color_type {
        0 => {
            // Grayscale (1, 2, 4, 8, or 16 bit)
            let (g, raw16) = match bd {
                8 => {
                    let v = *row.get(x)?;
                    (v, v as u16)
                }
                16 => {
                    let hi = *row.get(x * 2)?;
                    let lo = *row.get(x * 2 + 1)?;
                    (hi, u16::from_be_bytes([hi, lo]))
                }
                1 | 2 | 4 => {
                    let ppb = (8 / bd) as usize;
                    let byte = *row.get(x / ppb)?;
                    let shift = 8 - bd as usize - (x % ppb) * (bd as usize);
                    let mask = (1u8 << bd) - 1;
                    let v = (byte >> shift) & mask;
                    let scaled = ((v as u16 * 255) / (mask as u16)) as u8;
                    (scaled, v as u16)
                }
                _ => return None,
            };
            let a = if meta.trns.len() >= 2 {
                let tg = u16::from_be_bytes([meta.trns[0], meta.trns[1]]);
                if raw16 == tg { 0 } else { 255 }
            } else {
                255
            };
            Some(Image::pack_rgba(g, g, g, a))
        }
        2 => {
            // Truecolor RGB (8 or 16 bit)
            let (r, g, b, r16, g16, b16) = match bd {
                8 => {
                    let off = x * 3;
                    let r = *row.get(off)?;
                    let g = *row.get(off + 1)?;
                    let b = *row.get(off + 2)?;
                    (r, g, b, r as u16, g as u16, b as u16)
                }
                16 => {
                    let off = x * 6;
                    let r16 = read_be_u16(row, off)?;
                    let g16 = read_be_u16(row, off + 2)?;
                    let b16 = read_be_u16(row, off + 4)?;
                    ((r16 >> 8) as u8, (g16 >> 8) as u8, (b16 >> 8) as u8, r16, g16, b16)
                }
                _ => return None,
            };
            let a = if meta.trns.len() >= 6 {
                let tr = u16::from_be_bytes([meta.trns[0], meta.trns[1]]);
                let tg = u16::from_be_bytes([meta.trns[2], meta.trns[3]]);
                let tb = u16::from_be_bytes([meta.trns[4], meta.trns[5]]);
                if r16 == tr && g16 == tg && b16 == tb {
                    0
                } else {
                    255
                }
            } else {
                255
            };
            Some(Image::pack_rgba(r, g, b, a))
        }
        3 => {
            // Indexed PLTE (1, 2, 4, or 8 bit)
            let idx = match bd {
                8 => *row.get(x)? as usize,
                1 | 2 | 4 => {
                    let ppb = (8 / bd) as usize;
                    let byte = *row.get(x / ppb)?;
                    let shift = 8 - bd as usize - (x % ppb) * (bd as usize);
                    let mask = (1u8 << bd) - 1;
                    ((byte >> shift) & mask) as usize
                }
                _ => return None,
            };
            let [r, g, b] = *meta.palette.get(idx)?;
            let a = meta.trns.get(idx).copied().unwrap_or(255);
            Some(Image::pack_rgba(r, g, b, a))
        }
        4 => {
            // Grayscale + Alpha (8 or 16 bit)
            match bd {
                8 => {
                    let off = x * 2;
                    let g = *row.get(off)?;
                    let a = *row.get(off + 1)?;
                    Some(Image::pack_rgba(g, g, g, a))
                }
                16 => {
                    let off = x * 4;
                    let g = *row.get(off)?;
                    let a = *row.get(off + 2)?;
                    Some(Image::pack_rgba(g, g, g, a))
                }
                _ => None,
            }
        }
        6 => {
            // Truecolor RGBA (8 or 16 bit)
            match bd {
                8 => {
                    let off = x * 4;
                    let r = *row.get(off)?;
                    let g = *row.get(off + 1)?;
                    let b = *row.get(off + 2)?;
                    let a = *row.get(off + 3)?;
                    Some(Image::pack_rgba(r, g, b, a))
                }
                16 => {
                    let off = x * 8;
                    let r = *row.get(off)?;
                    let g = *row.get(off + 2)?;
                    let b = *row.get(off + 4)?;
                    let a = *row.get(off + 6)?;
                    Some(Image::pack_rgba(r, g, b, a))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn png_channels_and_valid_depth(color_type: u8, bit_depth: u8) -> Option<usize> {
    match color_type {
        0 => matches!(bit_depth, 1 | 2 | 4 | 8 | 16).then_some(1),
        2 => matches!(bit_depth, 8 | 16).then_some(3),
        3 => matches!(bit_depth, 1 | 2 | 4 | 8).then_some(1),
        4 => matches!(bit_depth, 8 | 16).then_some(2),
        6 => matches!(bit_depth, 8 | 16).then_some(4),
        _ => None,
    }
}

/// Pure-Rust PNG decoder supporting color types 0/2/3/4/6, all 5 filters, and Adam7.
pub fn decode_png(data: &[u8]) -> Option<Image> {
    if data.len() < 33 || data[..8] != PNG_SIG {
        return None;
    }

    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut saw_ihdr = false;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();

    while pos.checked_add(12).is_some_and(|end| end <= data.len()) {
        let len = read_be_u32(data, pos)? as usize;
        let ctype = data.get(pos + 4..pos + 8)?;
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        let next_pos = payload_end.checked_add(4)?;
        if next_pos > data.len() {
            return None;
        }
        let payload = &data[payload_start..payload_end];

        match ctype {
            b"IHDR" => {
                if saw_ihdr || len != 13 {
                    return None;
                }
                width = read_be_u32(payload, 0)?;
                height = read_be_u32(payload, 4)?;
                bit_depth = payload[8];
                color_type = payload[9];
                let compression = payload[10];
                let filter_method = payload[11];
                interlace = payload[12];
                if compression != 0 || filter_method != 0 || interlace > 1 {
                    return None;
                }
                checked_pixel_count(width, height)?;
                png_channels_and_valid_depth(color_type, bit_depth)?;
                saw_ihdr = true;
            }
            b"PLTE" => {
                if len == 0 || len % 3 != 0 || len > 256 * 3 {
                    return None;
                }
                palette.clear();
                for rgb in payload.chunks_exact(3) {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => {
                if len <= 256 {
                    trns.clear();
                    trns.extend_from_slice(payload);
                }
            }
            b"IDAT" => {
                if !saw_ihdr {
                    return None;
                }
                if idat.len().saturating_add(len) > MAX_PNG_IDAT_BYTES {
                    return None;
                }
                idat.extend_from_slice(payload);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = next_pos;
    }

    if !saw_ihdr || idat.is_empty() {
        return None;
    }
    if color_type == 3 && palette.is_empty() {
        return None;
    }

    let channels = png_channels_and_valid_depth(color_type, bit_depth)?;
    let bits_per_pixel = channels.checked_mul(bit_depth as usize)?;
    let filter_bpp = bits_per_pixel.div_ceil(8).max(1);

    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
        &idat,
        MAX_PNG_INFLATED_BYTES,
    )
    .ok()?;

    let pixel_count = checked_pixel_count(width, height)?;
    let mut pixels = vec![0u32; pixel_count];
    let meta = PngMeta {
        color_type,
        bit_depth,
        palette: &palette,
        trns: &trns,
    };

    if interlace == 0 {
        let row_bytes = (width as usize).checked_mul(bits_per_pixel)?.div_ceil(8);
        let stride = row_bytes.checked_add(1)?;
        let needed = (height as usize).checked_mul(stride)?;
        if raw.len() < needed {
            return None;
        }
        let mut prev = vec![0u8; row_bytes];
        let mut cur = vec![0u8; row_bytes];
        for y in 0..(height as usize) {
            let line = &raw[y * stride..(y + 1) * stride];
            unfilter_scanline(line[0], &line[1..], &prev, &mut cur, filter_bpp)?;
            let row_off = y * (width as usize);
            for x in 0..(width as usize) {
                pixels[row_off + x] = decode_png_row_pixel(&cur, x, &meta)?;
            }
            core::mem::swap(&mut prev, &mut cur);
        }
    } else {
        // Adam7 interlaced PNG
        const X_START: [usize; 7] = [0, 4, 0, 2, 0, 1, 0];
        const Y_START: [usize; 7] = [0, 0, 4, 0, 2, 0, 1];
        const X_STEP: [usize; 7] = [8, 8, 4, 4, 2, 2, 1];
        const Y_STEP: [usize; 7] = [8, 8, 8, 4, 4, 2, 2];

        let w = width as usize;
        let h = height as usize;
        let mut offset = 0usize;
        for pass in 0..7 {
            if X_START[pass] >= w || Y_START[pass] >= h {
                continue;
            }
            let pw = (w - X_START[pass]).div_ceil(X_STEP[pass]);
            let ph = (h - Y_START[pass]).div_ceil(Y_STEP[pass]);
            let row_bytes = pw.checked_mul(bits_per_pixel)?.div_ceil(8);
            let stride = row_bytes.checked_add(1)?;
            let pass_bytes = ph.checked_mul(stride)?;
            if offset.checked_add(pass_bytes)? > raw.len() {
                return None;
            }
            let mut prev = vec![0u8; row_bytes];
            let mut cur = vec![0u8; row_bytes];
            for py in 0..ph {
                let line = &raw[offset..offset + stride];
                offset += stride;
                unfilter_scanline(line[0], &line[1..], &prev, &mut cur, filter_bpp)?;
                let dy = Y_START[pass] + py * Y_STEP[pass];
                let row_off = dy * w;
                for px_i in 0..pw {
                    let dx = X_START[pass] + px_i * X_STEP[pass];
                    pixels[row_off + dx] = decode_png_row_pixel(&cur, px_i, &meta)?;
                }
                core::mem::swap(&mut prev, &mut cur);
            }
        }
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// BMP Decoder (24-bit & 32-bit uncompressed BI_RGB, top-down & bottom-up)
// ============================================================================

pub fn decode_bmp(data: &[u8]) -> Option<Image> {
    if data.len() < 54 || data[0] != b'B' || data[1] != b'M' {
        return None;
    }
    let pixel_off = read_le_u32(data, 10)? as usize;
    let dib_size = read_le_u32(data, 14)?;
    if dib_size < 40 {
        return None;
    }
    let raw_w = read_le_i32(data, 18)?;
    let raw_h = read_le_i32(data, 22)?;
    if raw_w <= 0 || raw_h == 0 {
        return None;
    }
    let top_down = raw_h < 0;
    let width = raw_w as u32;
    let height = raw_h.unsigned_abs();
    let count = checked_pixel_count(width, height)?;

    let planes = read_le_u16(data, 26)?;
    let bpp = read_le_u16(data, 28)?;
    let compression = read_le_u32(data, 30)?;
    if planes != 1 || (bpp != 24 && bpp != 32) {
        return None;
    }
    // BI_RGB = 0 (also accept BI_BITFIELDS = 3 for standard 32-bit BGRA headers)
    if compression != 0 && !(compression == 3 && bpp == 32) {
        return None;
    }

    let bytes_per_px = (bpp / 8) as usize;
    let unpadded = (width as usize).checked_mul(bytes_per_px)?;
    let row_stride = unpadded.checked_add(3)? & !3;
    let total_needed = pixel_off.checked_add(row_stride.checked_mul(height as usize)?)?;
    if total_needed > data.len() {
        return None;
    }

    let mut pixels = vec![0u32; count];
    let mut any_nonzero_alpha = false;
    for row in 0..(height as usize) {
        let src_row = pixel_off + row * row_stride;
        let dst_y = if top_down {
            row
        } else {
            (height as usize) - 1 - row
        };
        let dst_off = dst_y * (width as usize);
        if bpp == 24 {
            for x in 0..(width as usize) {
                let p = src_row + x * 3;
                let b = data[p];
                let g = data[p + 1];
                let r = data[p + 2];
                pixels[dst_off + x] = Image::pack_rgb(r, g, b);
            }
        } else {
            for x in 0..(width as usize) {
                let p = src_row + x * 4;
                let b = data[p];
                let g = data[p + 1];
                let r = data[p + 2];
                let a = data[p + 3];
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                pixels[dst_off + x] = Image::pack_rgba(r, g, b, a);
            }
        }
    }

    // Standard 32-bit BI_RGB BMPs frequently store 0x00 in the unused X channel.
    if bpp == 32 && !any_nonzero_alpha {
        for px in &mut pixels {
            *px |= 0xFF00_0000;
        }
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// PPM / PGM Decoder (P6 binary RGB, P3 ASCII RGB, P5 binary gray, P2 ASCII gray)
// ============================================================================

struct PnmCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> PnmCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn skip_ws_and_comments(&mut self) {
        while self.pos < self.data.len() {
            let b = self.data[self.pos];
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if b == b'#' {
                while self.pos < self.data.len() && self.data[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self) -> Option<&'a [u8]> {
        self.skip_ws_and_comments();
        let start = self.pos;
        while self.pos < self.data.len() {
            let b = self.data[self.pos];
            if b.is_ascii_whitespace() || b == b'#' {
                break;
            }
            self.pos += 1;
        }
        if self.pos > start {
            Some(&self.data[start..self.pos])
        } else {
            None
        }
    }

    fn next_u32(&mut self) -> Option<u32> {
        let tok = self.next_token()?;
        let s = core::str::from_utf8(tok).ok()?;
        s.parse::<u32>().ok()
    }
}

#[inline]
fn scale_pnm_sample(v: u32, maxval: u32) -> u8 {
    if maxval == 255 {
        v.min(255) as u8
    } else {
        let clamped = v.min(maxval);
        (((clamped as u64) * 255 + (maxval as u64) / 2) / (maxval as u64)).min(255) as u8
    }
}

pub fn decode_ppm(data: &[u8]) -> Option<Image> {
    let mut cur = PnmCursor::new(data);
    let magic = cur.next_token()?;
    let (is_binary, is_rgb) = match magic {
        b"P6" => (true, true),
        b"P3" => (false, true),
        b"P5" => (true, false),
        b"P2" => (false, false),
        _ => return None,
    };

    let width = cur.next_u32()?;
    let height = cur.next_u32()?;
    let maxval = cur.next_u32()?;
    if maxval == 0 || maxval > 65535 {
        return None;
    }
    let count = checked_pixel_count(width, height)?;
    let mut pixels = vec![0u32; count];

    if is_binary {
        // Exactly one whitespace byte separates the header from binary raster data
        // (allow skipping trailing comment before that whitespace if present).
        if cur.pos >= data.len() || !data[cur.pos].is_ascii_whitespace() {
            return None;
        }
        cur.pos += 1;

        let sample_bytes = if maxval > 255 { 2usize } else { 1usize };
        let channels = if is_rgb { 3usize } else { 1usize };
        let needed = count.checked_mul(channels)?.checked_mul(sample_bytes)?;
        let body = data.get(cur.pos..cur.pos.checked_add(needed)?)?;

        let read_sample = |off: usize| -> u8 {
            let v = if sample_bytes == 1 {
                body[off] as u32
            } else {
                u16::from_be_bytes([body[off], body[off + 1]]) as u32
            };
            scale_pnm_sample(v, maxval)
        };

        if is_rgb {
            let px_step = 3 * sample_bytes;
            for (i, slot) in pixels.iter_mut().enumerate() {
                let off = i * px_step;
                let r = read_sample(off);
                let g = read_sample(off + sample_bytes);
                let b = read_sample(off + 2 * sample_bytes);
                *slot = Image::pack_rgb(r, g, b);
            }
        } else {
            for (i, slot) in pixels.iter_mut().enumerate() {
                let g = read_sample(i * sample_bytes);
                *slot = Image::pack_rgb(g, g, g);
            }
        }
    } else if is_rgb {
        for slot in &mut pixels {
            let r = scale_pnm_sample(cur.next_u32()?, maxval);
            let g = scale_pnm_sample(cur.next_u32()?, maxval);
            let b = scale_pnm_sample(cur.next_u32()?, maxval);
            *slot = Image::pack_rgb(r, g, b);
        }
    } else {
        for slot in &mut pixels {
            let g = scale_pnm_sample(cur.next_u32()?, maxval);
            *slot = Image::pack_rgb(g, g, g);
        }
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// TGA Decoder (uncompressed 24/32-bit, grayscale, and RLE truecolor)
// ============================================================================

pub fn decode_tga(data: &[u8]) -> Option<Image> {
    if data.len() < 18 {
        return None;
    }
    let id_len = data[0] as usize;
    let color_map_type = data[1];
    let image_type = data[2];
    let cmap_len = read_le_u16(data, 5)? as usize;
    let cmap_depth = data[7] as usize;
    let width = read_le_u16(data, 12)? as u32;
    let height = read_le_u16(data, 14)? as u32;
    let bpp = data[16];
    let descriptor = data[17];

    if color_map_type > 1 {
        return None;
    }
    let is_rle = match image_type {
        2 => {
            if bpp != 24 && bpp != 32 {
                return None;
            }
            false
        }
        3 => {
            if bpp != 8 {
                return None;
            }
            false
        }
        10 => {
            if bpp != 24 && bpp != 32 {
                return None;
            }
            true
        }
        _ => return None,
    };

    let count = checked_pixel_count(width, height)?;
    let cmap_bytes = if color_map_type == 1 {
        cmap_len.checked_mul(cmap_depth.div_ceil(8))?
    } else {
        0
    };
    let mut pos = 18usize.checked_add(id_len)?.checked_add(cmap_bytes)?;
    if pos > data.len() {
        return None;
    }

    let bytes_per_px = (bpp / 8) as usize;
    let top_origin = (descriptor & 0x20) != 0;
    let right_origin = (descriptor & 0x10) != 0;
    let alpha_bits = descriptor & 0x0F;

    let mut raw_pixels = Vec::with_capacity(count);
    let mut any_nonzero_alpha = false;

    let read_px = |src: &[u8], off: usize, any_alpha: &mut bool| -> Option<u32> {
        let s = src.get(off..off.checked_add(bytes_per_px)?)?;
        match bytes_per_px {
            1 => Some(Image::pack_rgb(s[0], s[0], s[0])),
            3 => Some(Image::pack_rgb(s[2], s[1], s[0])),
            4 => {
                if s[3] != 0 {
                    *any_alpha = true;
                }
                Some(Image::pack_rgba(s[2], s[1], s[0], s[3]))
            }
            _ => None,
        }
    };

    if !is_rle {
        let needed = count.checked_mul(bytes_per_px)?;
        if pos.checked_add(needed)? > data.len() {
            return None;
        }
        for _ in 0..count {
            let px = read_px(data, pos, &mut any_nonzero_alpha)?;
            pos += bytes_per_px;
            raw_pixels.push(px);
        }
    } else {
        while raw_pixels.len() < count {
            let header = *data.get(pos)?;
            pos += 1;
            let run_len = ((header & 0x7F) as usize) + 1;
            if raw_pixels.len().checked_add(run_len)? > count {
                return None;
            }
            if (header & 0x80) != 0 {
                let px = read_px(data, pos, &mut any_nonzero_alpha)?;
                pos += bytes_per_px;
                for _ in 0..run_len {
                    raw_pixels.push(px);
                }
            } else {
                for _ in 0..run_len {
                    let px = read_px(data, pos, &mut any_nonzero_alpha)?;
                    pos += bytes_per_px;
                    raw_pixels.push(px);
                }
            }
        }
    }

    if bpp == 32 && alpha_bits == 0 && !any_nonzero_alpha {
        for px in &mut raw_pixels {
            *px |= 0xFF00_0000;
        }
    }

    let w = width as usize;
    let h = height as usize;
    let mut pixels = vec![0u32; count];
    for sy in 0..h {
        let dy = if top_origin { sy } else { h - 1 - sy };
        for sx in 0..w {
            let dx = if right_origin { w - 1 - sx } else { sx };
            pixels[dy * w + dx] = raw_pixels[sy * w + sx];
        }
    }

    Some(Image {
        width,
        height,
        pixels,
    })
}

// ============================================================================
// Pixel Transforms (Rotate 90° CW/CCW, Flip H/V, Nearest & Bilinear Scaling)
// ============================================================================

pub fn rotate_90_cw(img: &Image) -> Image {
    let sw = img.width as usize;
    let sh = img.height as usize;
    if sw == 0 || sh == 0 {
        return img.clone();
    }
    let dw = sh;
    let dh = sw;
    let mut out = vec![0u32; dw * dh];
    for y in 0..sh {
        let srow = y * sw;
        let dx = sh - 1 - y;
        for x in 0..sw {
            let dy = x;
            out[dy * dw + dx] = img.pixels[srow + x];
        }
    }
    Image {
        width: img.height,
        height: img.width,
        pixels: out,
    }
}

pub fn rotate_90_ccw(img: &Image) -> Image {
    let sw = img.width as usize;
    let sh = img.height as usize;
    if sw == 0 || sh == 0 {
        return img.clone();
    }
    let dw = sh;
    let dh = sw;
    let mut out = vec![0u32; dw * dh];
    for y in 0..sh {
        let srow = y * sw;
        let dx = y;
        for x in 0..sw {
            let dy = sw - 1 - x;
            out[dy * dw + dx] = img.pixels[srow + x];
        }
    }
    Image {
        width: img.height,
        height: img.width,
        pixels: out,
    }
}

pub fn flip_horizontal(img: &Image) -> Image {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 {
        return img.clone();
    }
    let mut out = vec![0u32; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            out[row + (w - 1 - x)] = img.pixels[row + x];
        }
    }
    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

pub fn flip_vertical(img: &Image) -> Image {
    let w = img.width as usize;
    let h = img.height as usize;
    if w == 0 || h == 0 {
        return img.clone();
    }
    let mut out = vec![0u32; w * h];
    for y in 0..h {
        let srow = y * w;
        let drow = (h - 1 - y) * w;
        out[drow..drow + w].copy_from_slice(&img.pixels[srow..srow + w]);
    }
    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

/// Bilinear integer sample at 8-bit fixed-point source coordinates `(sx_fp, sy_fp)`.
#[inline]
pub fn sample_bilinear_fp8(img: &Image, sx_fp: u32, sy_fp: u32) -> u32 {
    let sw = img.width as usize;
    let sh = img.height as usize;
    if sw == 0 || sh == 0 {
        return 0;
    }
    let x0 = ((sx_fp >> 8) as usize).min(sw - 1);
    let y0 = ((sy_fp >> 8) as usize).min(sh - 1);
    let x1 = (x0 + 1).min(sw - 1);
    let y1 = (y0 + 1).min(sh - 1);
    let fx = (sx_fp & 0xFF) as u32;
    let fy = (sy_fp & 0xFF) as u32;
    let inv_x = 256 - fx;
    let inv_y = 256 - fy;

    let w00 = inv_x * inv_y;
    let w10 = fx * inv_y;
    let w01 = inv_x * fy;
    let w11 = fx * fy;

    let p00 = img.pixels[y0 * sw + x0];
    let p10 = img.pixels[y0 * sw + x1];
    let p01 = img.pixels[y1 * sw + x0];
    let p11 = img.pixels[y1 * sw + x1];

    let lerp = |shift: u32| -> u8 {
        let c00 = (p00 >> shift) & 0xFF;
        let c10 = (p10 >> shift) & 0xFF;
        let c01 = (p01 >> shift) & 0xFF;
        let c11 = (p11 >> shift) & 0xFF;
        ((c00 * w00 + c10 * w10 + c01 * w01 + c11 * w11 + 32768) >> 16) as u8
    };

    Image::pack_rgba(lerp(16), lerp(8), lerp(0), lerp(24))
}

/// Scale image to `(new_w, new_h)` using pure-integer Nearest or Bilinear filtering.
pub fn scale_image(img: &Image, new_w: u32, new_h: u32, filter: ScaleFilter) -> Image {
    let nw = new_w.clamp(1, MAX_IMAGE_DIM);
    let nh = new_h.clamp(1, MAX_IMAGE_DIM);
    if img.width == 0 || img.height == 0 {
        return Image {
            width: nw,
            height: nh,
            pixels: vec![0u32; (nw as usize) * (nh as usize)],
        };
    }
    let sw = img.width as usize;
    let sh = img.height as usize;
    let dw = nw as usize;
    let dh = nh as usize;
    let mut out = vec![0u32; dw * dh];

    match filter {
        ScaleFilter::Nearest => {
            for y in 0..dh {
                let sy = (y * sh / dh).min(sh - 1);
                let srow = sy * sw;
                let drow = y * dw;
                for x in 0..dw {
                    let sx = (x * sw / dw).min(sw - 1);
                    out[drow + x] = img.pixels[srow + sx];
                }
            }
        }
        ScaleFilter::Bilinear => {
            let max_sx = ((sw - 1) as u64) << 8;
            let max_sy = ((sh - 1) as u64) << 8;
            for y in 0..dh {
                let sy_fp = if dh <= 1 {
                    0
                } else {
                    ((y as u64) * max_sy / ((dh - 1) as u64)) as u32
                };
                let drow = y * dw;
                for x in 0..dw {
                    let sx_fp = if dw <= 1 {
                        0
                    } else {
                        ((x as u64) * max_sx / ((dw - 1) as u64)) as u32
                    };
                    out[drow + x] = sample_bilinear_fp8(img, sx_fp, sy_fp);
                }
            }
        }
    }

    Image {
        width: nw,
        height: nh,
        pixels: out,
    }
}

/// Build an aspect-preserving thumbnail centered within `max_w x max_h`.
pub fn build_thumbnail(img: &Image, max_w: u32, max_h: u32) -> Image {
    if img.width == 0 || img.height == 0 || max_w == 0 || max_h == 0 {
        return Image {
            width: 1,
            height: 1,
            pixels: vec![Image::pack_rgb(20, 28, 42)],
        };
    }
    let iw = img.width as u64;
    let ih = img.height as u64;
    let mw = max_w as u64;
    let mh = max_h as u64;
    let (tw, th) = if iw * mh >= ih * mw {
        (mw as u32, ((ih * mw) / iw).max(1) as u32)
    } else {
        (((iw * mh) / ih).max(1) as u32, mh as u32)
    };
    scale_image(img, tw, th, ScaleFilter::Bilinear)
}

// ============================================================================
// RGB + Luminance Histogram (64 bins, pure integer math)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    pub r: [u32; 64],
    pub g: [u32; 64],
    pub b: [u32; 64],
    pub luma: [u32; 64],
    pub peak: u32,
    pub mean_r: u8,
    pub mean_g: u8,
    pub mean_b: u8,
    pub mean_luma: u8,
    pub opaque_pct: u8,
    pub total_pixels: u64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            r: [0; 64],
            g: [0; 64],
            b: [0; 64],
            luma: [0; 64],
            peak: 1,
            mean_r: 0,
            mean_g: 0,
            mean_b: 0,
            mean_luma: 0,
            opaque_pct: 100,
            total_pixels: 0,
        }
    }
}

pub fn compute_histogram(img: &Image) -> Histogram {
    let mut h = Histogram::default();
    let total = img.pixels.len() as u64;
    h.total_pixels = total;
    if total == 0 {
        return h;
    }

    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut sum_y = 0u64;
    let mut opaque = 0u64;

    for &px in &img.pixels {
        let (r, g, b, a) = Image::unpack_rgba(px);
        let y = (((r as u32) * 77 + (g as u32) * 150 + (b as u32) * 29) >> 8) as u8;
        h.r[(r >> 2) as usize] += 1;
        h.g[(g >> 2) as usize] += 1;
        h.b[(b >> 2) as usize] += 1;
        h.luma[(y >> 2) as usize] += 1;
        sum_r += r as u64;
        sum_g += g as u64;
        sum_b += b as u64;
        sum_y += y as u64;
        if a == 255 {
            opaque += 1;
        }
    }

    let mut peak = 1u32;
    for i in 0..64 {
        peak = peak.max(h.r[i]).max(h.g[i]).max(h.b[i]).max(h.luma[i]);
    }
    h.peak = peak;
    h.mean_r = (sum_r / total) as u8;
    h.mean_g = (sum_g / total) as u8;
    h.mean_b = (sum_b / total) as u8;
    h.mean_luma = (sum_y / total) as u8;
    h.opaque_pct = ((opaque * 100) / total) as u8;
    h
}

// ============================================================================
// Built-in Procedural Showcase Gallery (3 high-color zero-float generated images)
// ============================================================================

#[inline]
fn lerp_u8(a: u8, b: u8, num: i32, den: i32) -> u8 {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let v = (a as i32) + (((b as i32) - (a as i32)) * t) / den;
    v.clamp(0, 255) as u8
}

#[inline]
fn lerp_rgb(c0: (u8, u8, u8), c1: (u8, u8, u8), num: i32, den: i32) -> (u8, u8, u8) {
    (
        lerp_u8(c0.0, c1.0, num, den),
        lerp_u8(c0.1, c1.1, num, den),
        lerp_u8(c0.2, c1.2, num, den),
    )
}

/// Deterministic triangle wave in `[0..=amp]` with integer period `period`.
#[inline]
fn tri_wave(x: i32, period: i32, amp: i32) -> i32 {
    if period <= 1 || amp <= 0 {
        return 0;
    }
    let m = x.rem_euclid(period);
    let half = period / 2;
    let dist = if m <= half { m } else { period - m };
    (dist * amp) / half.max(1)
}

#[inline]
fn hash_u32(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7FEB_352D);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846C_A68B);
    v ^= v >> 16;
    v
}

/// Showcase 1: Vibrant twilight sunset over layered mountains and shimmering lake.
pub fn generate_sunset_landscape(w: u32, h: u32) -> Image {
    let mut img = Image::new_solid(w, h, 14, 18, 36, 255).unwrap_or(Image {
        width: 1,
        height: 1,
        pixels: vec![Image::pack_rgb(14, 18, 36)],
    });
    let wi = w as i32;
    let hi = h as i32;
    let horizon = (hi * 64) / 100;
    let sun_cx = (wi * 52) / 100;
    let sun_cy = horizon - (hi * 11) / 100;
    let sun_r = (hi * 12) / 100;
    let halo_r = sun_r * 4;

    // Sky & water base
    for y in 0..hi {
        for x in 0..wi {
            let (mut r, mut g, mut b) = if y < horizon {
                // 4-stop twilight sky gradient
                let s1 = horizon / 3;
                let s2 = (horizon * 2) / 3;
                if y < s1 {
                    lerp_rgb((14, 18, 52), (48, 28, 92), y, s1.max(1))
                } else if y < s2 {
                    lerp_rgb((48, 28, 92), (168, 46, 108), y - s1, (s2 - s1).max(1))
                } else {
                    lerp_rgb((168, 46, 108), (252, 166, 76), y - s2, (horizon - s2).max(1))
                }
            } else {
                // Lake reflection gradient with subtle horizontal water bands
                let wy = y - horizon;
                let wh = (hi - horizon).max(1);
                let ripple = tri_wave(wy * 3 + tri_wave(x, 40, 6), 14, 10) - 5;
                let base = lerp_rgb((186, 76, 98), (18, 26, 56), wy, wh);
                (
                    (base.0 as i32 + ripple).clamp(0, 255) as u8,
                    (base.1 as i32 + ripple / 2).clamp(0, 255) as u8,
                    (base.2 as i32 + ripple).clamp(0, 255) as u8,
                )
            };

            if y < horizon {
                // Soft solar glow & crisp glowing sun disc
                let dx = x - sun_cx;
                let dy = y - sun_cy;
                let d2 = dx * dx + dy * dy;
                if d2 <= sun_r * sun_r {
                    let core = lerp_rgb((255, 250, 210), (255, 198, 92), (dy + sun_r).max(0), (sun_r * 2).max(1));
                    r = core.0;
                    g = core.1;
                    b = core.2;
                } else if d2 < halo_r * halo_r {
                    let dist = (d2 as u64).isqrt() as i32;
                    let fade = (halo_r - dist).max(0);
                    let boost = (fade * fade * 95) / (halo_r * halo_r).max(1);
                    r = (r as i32 + boost).min(255) as u8;
                    g = (g as i32 + (boost * 65) / 100).min(255) as u8;
                    b = (b as i32 + (boost * 30) / 100).min(255) as u8;
                }

                // Crisp twilight stars in upper sky
                if y < (horizon * 45) / 100 {
                    let hv = hash_u32((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663));
                    if hv & 0x3FF == 0 {
                        let bright = (180 + (hv >> 12) % 75) as u8;
                        r = r.max(bright);
                        g = g.max(bright);
                        b = b.max(bright.saturating_add(16));
                    }
                }
            } else {
                // Shimmering vertical sun reflection column on the lake
                let wy = y - horizon;
                let spread = sun_r + (wy * 45) / 100;
                let wave = tri_wave(wy * 5, 18, 12) - 6;
                let dx = (x - sun_cx + wave).abs();
                if dx < spread && ((wy + (x / 7)) % 4 != 0) {
                    let strength = ((spread - dx) * 140) / spread.max(1);
                    r = (r as i32 + strength).min(255) as u8;
                    g = (g as i32 + (strength * 78) / 100).min(255) as u8;
                    b = (b as i32 + (strength * 28) / 100).min(255) as u8;
                }
            }

            img.set(x as u32, y as u32, Image::pack_rgb(r, g, b));
        }
    }

    // Three layered mountain ridges above the horizon
    for x in 0..wi {
        let far_h = horizon
            - 22
            - tri_wave(x + 35, 190, 48)
            - tri_wave(x + 11, 74, 18);
        let mid_h = horizon
            - 10
            - tri_wave(x + 110, 146, 38)
            - tri_wave(x + 29, 52, 14);
        let near_h = horizon
            - 2
            - tri_wave(x + 20, 108, 22)
            - tri_wave(x + 7, 36, 9);

        for y in far_h.max(0)..horizon {
            let col = lerp_rgb((78, 42, 92), (52, 32, 74), y - far_h, (horizon - far_h).max(1));
            img.set(x as u32, y as u32, Image::pack_rgb(col.0, col.1, col.2));
        }
        for y in mid_h.max(0)..horizon {
            let col = lerp_rgb((44, 30, 68), (28, 24, 52), y - mid_h, (horizon - mid_h).max(1));
            img.set(x as u32, y as u32, Image::pack_rgb(col.0, col.1, col.2));
        }
        for y in near_h.max(0)..horizon {
            let col = lerp_rgb((20, 22, 40), (12, 16, 30), y - near_h, (horizon - near_h).max(1));
            img.set(x as u32, y as u32, Image::pack_rgb(col.0, col.1, col.2));
        }
        // Subtle horizon highlight line
        if horizon >= 0 && horizon < hi {
            img.set(x as u32, horizon as u32, Image::pack_rgb(248, 178, 118));
        }
    }

    img
}

/// Showcase 2: Broadcast-style Color Calibration Chart (bars, ramps, swatches, sharpness grid).
pub fn generate_calibration_chart(w: u32, h: u32) -> Image {
    let mut img = Image::new_solid(w, h, 18, 20, 28, 255).unwrap_or(Image {
        width: 1,
        height: 1,
        pixels: vec![Image::pack_rgb(18, 20, 28)],
    });
    let wi = w as i32;
    let hi = h as i32;

    const BARS: [(u8, u8, u8); 7] = [
        (235, 235, 235), // White
        (235, 220, 32),  // Yellow
        (32, 220, 235),  // Cyan
        (36, 212, 88),   // Green
        (224, 52, 212),  // Magenta
        (232, 46, 56),   // Red
        (46, 92, 238),   // Blue
    ];

    let bar_h = (hi * 44) / 100;
    let strip_h = (hi * 12) / 100;
    let gray_y = bar_h;
    let rgb_y = gray_y + strip_h;
    let rgb_h = (hi * 18) / 100;
    let patch_y = rgb_y + rgb_h + 6;

    // 1. Top broadcast color bars
    for y in 0..bar_h {
        for x in 0..wi {
            let idx = ((x * BARS.len() as i32) / wi.max(1)).clamp(0, 6) as usize;
            let (r, g, b) = BARS[idx];
            img.set(x as u32, y as u32, Image::pack_rgb(r, g, b));
        }
    }

    // 2. 16-step neutral grayscale calibration strip
    for y in gray_y..(gray_y + strip_h).min(hi) {
        for x in 0..wi {
            let step = ((x * 16) / wi.max(1)).clamp(0, 15);
            let v = ((step * 255) / 15) as u8;
            img.set(x as u32, y as u32, Image::pack_rgb(v, v, v));
        }
    }

    // 3. Smooth R / G / B continuous gradient bands
    let band_h = (rgb_h / 3).max(1);
    for y in rgb_y..(rgb_y + rgb_h).min(hi) {
        let band = (y - rgb_y) / band_h;
        for x in 0..wi {
            let t = ((x * 255) / (wi - 1).max(1)).clamp(0, 255) as u8;
            let px = match band {
                0 => Image::pack_rgb(t, 24, 32),
                1 => Image::pack_rgb(24, t, 32),
                _ => Image::pack_rgb(24, 36, t),
            };
            img.set(x as u32, y as u32, px);
        }
    }

    // 4. Lower palette swatches (left) + 1px/2px resolution target (right)
    const SWATCHES: [(u8, u8, u8); 12] = [
        (115, 82, 68),
        (194, 150, 130),
        (98, 122, 157),
        (87, 108, 67),
        (133, 128, 177),
        (103, 189, 170),
        (214, 126, 44),
        (80, 91, 166),
        (193, 90, 99),
        (94, 60, 108),
        (157, 188, 64),
        (224, 163, 46),
    ];
    let left_w = (wi * 62) / 100;
    let pad = 8;
    let cols = 6;
    let rows = 2;
    let cell_w = ((left_w - pad * (cols + 1)) / cols).max(8);
    let cell_h = (((hi - patch_y - pad * (rows + 1)) / rows).max(8)).min(36);
    for r_i in 0..rows {
        for c_i in 0..cols {
            let sw = SWATCHES[(r_i * cols + c_i) as usize];
            let sx = pad + c_i * (cell_w + pad);
            let sy = patch_y + r_i * (cell_h + pad);
            for y in sy..(sy + cell_h).min(hi) {
                for x in sx..(sx + cell_w).min(wi) {
                    let border = x == sx || y == sy || x == sx + cell_w - 1 || y == sy + cell_h - 1;
                    let px = if border {
                        Image::pack_rgb(228, 236, 248)
                    } else {
                        Image::pack_rgb(sw.0, sw.1, sw.2)
                    };
                    img.set(x as u32, y as u32, px);
                }
            }
        }
    }

    // Right: Crisp sharpness & crosshair zone
    let rx0 = left_w + 8;
    let rx1 = wi - 10;
    let ry0 = patch_y;
    let ry1 = hi - 10;
    let rcx = (rx0 + rx1) / 2;
    let rcy = (ry0 + ry1) / 2;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let border = x == rx0 || y == ry0 || x == rx1 - 1 || y == ry1 - 1;
            let cross = x == rcx || y == rcy;
            let dx = x - rcx;
            let dy = y - rcy;
            let d2 = dx * dx + dy * dy;
            let px = if border {
                Image::pack_rgb(56, 189, 248)
            } else if cross {
                Image::pack_rgb(244, 114, 182)
            } else if (d2 - 22 * 22).abs() < 36 || (d2 - 11 * 11).abs() < 20 {
                Image::pack_rgb(248, 250, 252)
            } else if ((x - rx0) / 2 + (y - ry0) / 2) & 1 == 0 {
                Image::pack_rgb(36, 44, 60)
            } else {
                Image::pack_rgb(20, 24, 34)
            };
            img.set(x as u32, y as u32, px);
        }
    }

    img
}

/// Showcase 3: Geometric Vector Grid with concentric rings, diamond lattice, and Venn color mixing.
pub fn generate_geometric_grid(w: u32, h: u32) -> Image {
    let mut img = Image::new_solid(w, h, 11, 16, 28, 255).unwrap_or(Image {
        width: 1,
        height: 1,
        pixels: vec![Image::pack_rgb(11, 16, 28)],
    });
    let wi = w as i32;
    let hi = h as i32;
    let cx = wi / 2;
    let cy = hi / 2;

    // Subtle radial vignette + minor/major blueprint grid
    for y in 0..hi {
        for x in 0..wi {
            let dx = x - cx;
            let dy = y - cy;
            let d = ((dx * dx + dy * dy) as u64).isqrt() as i32;
            let max_d = ((cx * cx + cy * cy) as u64).isqrt().max(1) as i32;
            let bg = lerp_rgb((20, 32, 54), (9, 13, 22), d, max_d);
            let mut r = bg.0;
            let mut g = bg.1;
            let mut b = bg.2;

            if x % 16 == 0 || y % 16 == 0 {
                r = r.saturating_add(10);
                g = g.saturating_add(16);
                b = b.saturating_add(26);
            }
            if x % 64 == 0 || y % 64 == 0 {
                r = r.saturating_add(18);
                g = g.saturating_add(32);
                b = b.saturating_add(48);
            }
            if x == cx || y == cy {
                r = 56;
                g = 128;
                b = 188;
            }
            img.set(x as u32, y as u32, Image::pack_rgb(r, g, b));
        }
    }

    // Translucent overlapping CMY / Neon Venn discs around center
    let venn_r = (hi * 24) / 100;
    let off_x = (venn_r * 58) / 100;
    let off_y = (venn_r * 42) / 100;
    let discs: [(i32, i32, u8, u8, u8); 3] = [
        (cx - off_x, cy - off_y / 2, 56, 189, 248),  // Cyan
        (cx + off_x, cy - off_y / 2, 244, 114, 182), // Rose
        (cx, cy + off_y, 251, 191, 36),              // Amber
    ];
    for &(dcx, dcy, cr, cg, cb) in &discs {
        let r2 = venn_r * venn_r;
        let x0 = (dcx - venn_r).max(0);
        let x1 = (dcx + venn_r).min(wi - 1);
        let y0 = (dcy - venn_r).max(0);
        let y1 = (dcy + venn_r).min(hi - 1);
        for y in y0..=y1 {
            let dy = y - dcy;
            for x in x0..=x1 {
                let dx = x - dcx;
                let dist2 = dx * dx + dy * dy;
                if dist2 <= r2 {
                    let edge = dist2 >= (venn_r - 2) * (venn_r - 2);
                    img.blend_over(x as u32, y as u32, cr, cg, cb, if edge { 230 } else { 96 });
                }
            }
        }
    }

    // Concentric geometric rings + rotated diamond square frames
    let radii = [36, 72, 108, 140];
    let ring_cols = [
        (52, 211, 153),
        (56, 189, 248),
        (244, 114, 182),
        (167, 139, 250),
    ];
    for y in 0..hi {
        let dy = y - cy;
        for x in 0..wi {
            let dx = x - cx;
            let dist = ((dx * dx + dy * dy) as u64).isqrt() as i32;
            for (i, &rad) in radii.iter().enumerate() {
                if (dist - rad).abs() <= 1 {
                    let c = ring_cols[i];
                    img.blend_over(x as u32, y as u32, c.0, c.1, c.2, 210);
                }
            }
            // Crisp nested diamonds (|dx| + |dy| == d)
            let manhattan = dx.abs() + dy.abs();
            if (manhattan - 92).abs() <= 1 || (manhattan - 144).abs() <= 1 {
                img.blend_over(x as u32, y as u32, 240, 248, 255, 180);
            }
            // Corner registration brackets
            let near_l = x >= 12 && x < 36 && (y == 12 || y == 13 || x == 12 || x == 13);
            let near_r = x > wi - 36 && x <= wi - 12 && (y == 12 || y == 13 || x == wi - 12 || x == wi - 13);
            let near_bl = x >= 12 && x < 36 && (y == hi - 12 || y == hi - 13 || x == 12 || x == 13);
            let near_br = x > wi - 36 && x <= wi - 12 && (y == hi - 12 || y == hi - 13 || x == wi - 12 || x == wi - 13);
            let in_top_corner = y >= 12 && y < 36 && (near_l || near_r);
            let in_bot_corner = y > hi - 36 && y <= hi - 12 && (near_bl || near_br);
            if in_top_corner || in_bot_corner {
                img.set(x as u32, y as u32, Image::pack_rgb(244, 114, 182));
            }
        }
    }

    img
}

/// Specification of one built-in procedural showcase entry.
pub struct ShowcaseSpec {
    pub name: String,
    pub path: String,
    pub image: Image,
}

/// Generate the 3 built-in procedural showcase gallery images.
pub fn generate_showcase_gallery() -> Vec<ShowcaseSpec> {
    vec![
        ShowcaseSpec {
            name: String::from("FreeModOS Sunset Landscape"),
            path: String::from("built-in://sunset-landscape"),
            image: generate_sunset_landscape(480, 320),
        },
        ShowcaseSpec {
            name: String::from("Color Calibration Chart"),
            path: String::from("built-in://color-calibration"),
            image: generate_calibration_chart(480, 320),
        },
        ShowcaseSpec {
            name: String::from("Geometric Vector Grid"),
            path: String::from("built-in://geometric-grid"),
            image: generate_geometric_grid(480, 320),
        },
    ]
}
