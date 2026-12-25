//! Heap-allocated `no_std + alloc` Animated GIF89a encoder (64 KiB bare-metal stack safe).
//!
//! Uses a deterministic 256-color Global Color Table (6×6×6 RGB cube + 40-step grayscale ramp)
//! and a standards-compliant variable-width LZW encoder with automatic 4096-code Clear resets
//! and NETSCAPE2.0 looping extension. Verified against Pillow (`PIL.Image`) and browsers.

use alloc::vec;
use alloc::vec::Vec;

use crate::img::RgbaImage;

/// Build the deterministic 256-color Global Color Table (768 bytes: R, G, B triples).
fn build_gct() -> Vec<u8> {
    let mut gct = Vec::with_capacity(256 * 3);
    // 0..215: 6x6x6 RGB cube
    const LEVELS: [u8; 6] = [0, 51, 102, 153, 204, 255];
    for &r in &LEVELS {
        for &g in &LEVELS {
            for &b in &LEVELS {
                gct.push(r);
                gct.push(g);
                gct.push(b);
            }
        }
    }
    // 216..255: 40 intermediate grayscale steps (excluding 0 and 255 already in cube)
    for i in 0..40u32 {
        let v = ((i + 1) * 255 / 41) as u8;
        gct.push(v);
        gct.push(v);
        gct.push(v);
    }
    gct
}

#[inline]
fn quantize_rgb(r: u8, g: u8, b: u8) -> u8 {
    // Nearest in 6x6x6 cube
    let ri = ((r as u32 * 5 + 127) / 255) as usize;
    let gi = ((g as u32 * 5 + 127) / 255) as usize;
    let bi = ((b as u32 * 5 + 127) / 255) as usize;
    let cr = (ri * 51) as i32;
    let cg = (gi * 51) as i32;
    let cb = (bi * 51) as i32;
    let dr = r as i32 - cr;
    let dg = g as i32 - cg;
    let db = b as i32 - cb;
    let cube_err = dr * dr + dg * dg + db * db;
    let cube_idx = (ri * 36 + gi * 6 + bi) as u8;

    // Check 40-step grayscale ramp for near-neutral colors
    let max_c = r.max(g).max(b) as i32;
    let min_c = r.min(g).min(b) as i32;
    if max_c - min_c <= 24 {
        let luma = (r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8;
        let gi_ramp = ((luma * 41 + 127) / 255).clamp(1, 40) - 1;
        let gv = ((gi_ramp + 1) * 255 / 41) as i32;
        let gdr = r as i32 - gv;
        let gdg = g as i32 - gv;
        let gdb = b as i32 - gv;
        let gray_err = gdr * gdr + gdg * gdg + gdb * gdb;
        if gray_err < cube_err {
            return (216 + gi_ramp) as u8;
        }
    }
    cube_idx
}

/// Heap-only GIF LZW encoder (`min_code_size = 8`).
fn lzw_encode_subblocks(indices: &[u8], out: &mut Vec<u8>) {
    const MIN_BITS: u8 = 8;
    const CLEAR: u16 = 256;
    const EOI: u16 = 257;
    const HASH_SIZE: usize = 8192;

    out.push(MIN_BITS);

    let mut sub = Vec::with_capacity(256);
    let mut bit_buf: u32 = 0;
    let mut bit_count: u8 = 0;

    let emit_code = |code: u16, code_size: u8, bit_buf: &mut u32, bit_count: &mut u8, sub: &mut Vec<u8>, out: &mut Vec<u8>| {
        *bit_buf |= (code as u32) << (*bit_count as u32);
        *bit_count += code_size;
        while *bit_count >= 8 {
            sub.push((*bit_buf & 0xFF) as u8);
            *bit_buf >>= 8;
            *bit_count -= 8;
            if sub.len() == 255 {
                out.push(255);
                out.extend_from_slice(sub);
                sub.clear();
            }
        }
    };

    // Open-addressed hash table on heap: key = (prefix << 8) | suffix, val = code (0 = empty)
    let mut ht_keys = vec![0u32; HASH_SIZE];
    let mut ht_vals = vec![0u16; HASH_SIZE];

    let mut next_code: u16 = 258;
    let mut code_size: u8 = 9;
    let mut max_code: u16 = 512;

    emit_code(CLEAR, code_size, &mut bit_buf, &mut bit_count, &mut sub, out);

    if let Some(&first) = indices.first() {
        let mut prefix: u16 = first as u16;
        for &byte in &indices[1..] {
            let key = ((prefix as u32) << 8) | (byte as u32) | 0x8000_0000;
            let mut slot = (((prefix as usize) << 5) ^ (byte as usize) ^ ((prefix as usize) >> 3)) & (HASH_SIZE - 1);
            let mut found: u16 = 0;
            loop {
                let k = ht_keys[slot];
                if k == 0 {
                    break;
                }
                if k == key {
                    found = ht_vals[slot];
                    break;
                }
                slot = (slot + 1) & (HASH_SIZE - 1);
            }

            if found != 0 {
                prefix = found;
            } else {
                emit_code(prefix, code_size, &mut bit_buf, &mut bit_count, &mut sub, out);
                if next_code < 4096 {
                    ht_keys[slot] = key;
                    ht_vals[slot] = next_code;
                    next_code += 1;
                    if next_code > max_code && code_size < 12 {
                        code_size += 1;
                        max_code <<= 1;
                    }
                } else {
                    emit_code(CLEAR, code_size, &mut bit_buf, &mut bit_count, &mut sub, out);
                    ht_keys.fill(0);
                    next_code = 258;
                    code_size = 9;
                    max_code = 512;
                }
                prefix = byte as u16;
            }
        }
        emit_code(prefix, code_size, &mut bit_buf, &mut bit_count, &mut sub, out);
    }

    emit_code(EOI, code_size, &mut bit_buf, &mut bit_count, &mut sub, out);
    if bit_count > 0 {
        sub.push((bit_buf & 0xFF) as u8);
        if sub.len() == 255 {
            out.push(255);
            out.extend_from_slice(&sub);
            sub.clear();
        }
    }
    if !sub.is_empty() {
        out.push(sub.len() as u8);
        out.extend_from_slice(&sub);
    }
    out.push(0); // block terminator
}

/// Encode one or more RGBA frames as a standards-compliant Animated GIF89a.
/// Each frame tuple is `(image, delay_centiseconds)` (e.g. `10` = 100 ms = 10 FPS).
pub fn encode_animated_gif(frames: &[(&RgbaImage, u16)], loop_forever: bool) -> Vec<u8> {
    if frames.is_empty() {
        return Vec::new();
    }
    let w = frames[0].0.width.min(u16::MAX as u32) as u16;
    let h = frames[0].0.height.min(u16::MAX as u32) as u16;
    if w == 0 || h == 0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(1024 + frames.len() * (w as usize * h as usize / 2));
    // Header
    out.extend_from_slice(b"GIF89a");
    // Logical Screen Descriptor
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.push(0xF7); // Global Color Table flag=1, Color Res=7, Sort=0, Size=7 (256 entries)
    out.push(0);    // Background color index
    out.push(0);    // Pixel aspect ratio
    // Global Color Table (768 bytes)
    let gct = build_gct();
    out.extend_from_slice(&gct);

    // NETSCAPE2.0 Application Extension for looping animation
    if frames.len() > 1 && loop_forever {
        out.extend_from_slice(&[
            0x21, 0xFF, 0x0B,
            b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
            0x03, 0x01, 0x00, 0x00, 0x00,
        ]);
    }

    let mut indices = vec![0u8; w as usize * h as usize];
    for &(img, delay_cs) in frames {
        // Graphics Control Extension
        let d = delay_cs.max(2);
        out.extend_from_slice(&[
            0x21, 0xF9, 0x04,
            0x04, // disposal=1 (do not dispose), no transparency
            (d & 0xFF) as u8,
            (d >> 8) as u8,
            0x00,
            0x00,
        ]);
        // Image Descriptor
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.push(0x00); // No local color table, non-interlaced

        for y in 0..(h as u32) {
            for x in 0..(w as u32) {
                let px = if x < img.width && y < img.height {
                    img.get(x, y)
                } else {
                    0xFF00_0000
                };
                let (r, g, b, _) = RgbaImage::unpack(px);
                indices[(y as usize) * (w as usize) + (x as usize)] = quantize_rgb(r, g, b);
            }
        }
        lzw_encode_subblocks(&indices, &mut out);
    }

    out.push(0x3B); // GIF Trailer
    out
}
