//! Standards-compliant Adobe Photoshop `.psd` (Version 1, 8-bit RGB/RGBA, PackBits RLE & Raw)
//! binary reader & writer for PhotoStudio Pro.
//!
//! 100% original MIT-licensed, `no_std + alloc`, heap-allocated (stack-safe for 64 KiB bare-metal).
//! Interoperates cleanly with Adobe Photoshop, macOS Preview, `psd-tools`, and Pillow (`PIL`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::canvas::{pack_argb, unpack_argb, BlendMode, Document, Layer, MAX_CANVAS_DIM, MAX_LAYERS};

const PSD_SIG: &[u8; 4] = b"8BPS";
const BIM_SIG: &[u8; 4] = b"8BIM";

// ============================================================================
// PackBits RLE Compression & Decompression (Apple / TIFF / Adobe PSD)
// ============================================================================

/// Encode one scanline with Adobe PackBits RLE.
pub fn packbits_encode_row(row: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut i = 0usize;
    while i < n {
        // Count identical run starting at i
        let mut run = 1usize;
        while i + run < n && run < 128 && row[i + run] == row[i] {
            run += 1;
        }
        if run >= 3 {
            out.push(((1 - run as i16) as i8) as u8);
            out.push(row[i]);
            i += run;
            continue;
        }
        // Collect literal bytes up to 128, stopping before any run of >= 3 identical bytes
        let lit_start = i;
        i += 1;
        while i < n && (i - lit_start) < 128 {
            if i + 2 < n && row[i] == row[i + 1] && row[i] == row[i + 2] {
                break;
            }
            i += 1;
        }
        let lit_len = i - lit_start;
        out.push((lit_len - 1) as u8);
        out.extend_from_slice(&row[lit_start..i]);
    }
}

/// Decode one PackBits RLE stream into `expected_len` bytes.
pub fn packbits_decode_row(data: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0usize;
    while i < data.len() && out.len() < expected_len {
        let header = data[i] as i8;
        i += 1;
        if header >= 0 {
            let count = (header as usize) + 1;
            if i + count > data.len() {
                return Err(String::from("PackBits literal overrun"));
            }
            let take = count.min(expected_len - out.len());
            out.extend_from_slice(&data[i..i + take]);
            i += count;
        } else if header != -128 {
            let count = (1 - header as isize) as usize;
            if i >= data.len() {
                return Err(String::from("PackBits repeat overrun"));
            }
            let val = data[i];
            i += 1;
            let take = count.min(expected_len - out.len());
            out.resize(out.len() + take, val);
        }
        // -128 is a no-op per TIFF/PSD PackBits spec
    }
    if out.len() < expected_len {
        out.resize(expected_len, 0);
    }
    Ok(out)
}

// ============================================================================
// PSD Binary Writer
// ============================================================================

fn encode_plane_rle(plane: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut row_counts: Vec<u16> = Vec::with_capacity(height);
    let mut body: Vec<u8> = Vec::with_capacity(plane.len() / 2 + height * 2);
    for y in 0..height {
        let start = body.len();
        packbits_encode_row(&plane[y * width..(y + 1) * width], &mut body);
        let len = body.len() - start;
        row_counts.push(len.min(u16::MAX as usize) as u16);
    }
    let mut out = Vec::with_capacity(2 + height * 2 + body.len());
    out.extend_from_slice(&1u16.to_be_bytes()); // Compression = 1 (PackBits RLE)
    for c in row_counts {
        out.extend_from_slice(&c.to_be_bytes());
    }
    out.extend_from_slice(&body);
    out
}

fn encode_plane_raw(plane: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + plane.len());
    out.extend_from_slice(&0u16.to_be_bytes()); // Compression = 0 (Raw)
    out.extend_from_slice(plane);
    out
}

fn encode_channel_data(plane: &[u8], width: usize, height: usize, use_rle: bool) -> Vec<u8> {
    if use_rle && width > 0 && width <= 32768 {
        let rle = encode_plane_rle(plane, width, height);
        // Only use RLE if smaller or equal, else fall back to raw (always valid PSD!)
        if rle.len() <= plane.len() + 2 {
            return rle;
        }
    }
    encode_plane_raw(plane)
}

/// Write a multi-layer `Document` as a standards-compliant Adobe Photoshop `.psd` (v1, 8-bit RGBA).
///
/// Includes:
/// - File Header (`8BPS`, v1, 4 channels RGBA, 8-bit RGB mode)
/// - Color Mode Data (empty)
/// - Image Resources (72 PPI ResolutionInfo `0x03ED`)
/// - Layer and Mask Information (all layers with bounding rect, `-1/0/1/2` channels + optional `-2`
///   user layer mask channel & `MaskData`, `8BIM` blend mode keys, opacity, visibility flags,
///   4-byte-padded Pascal layer names, PackBits RLE/Raw channel pixel data)
/// - Merged Composite Image Data (planar R/G/B/A with PackBits RLE)
pub fn write_psd(doc: &Document) -> Vec<u8> {
    write_psd_with_compression(doc, true)
}

/// Write a `.psd` selecting PackBits RLE (`use_rle = true`) or Raw (`use_rle = false`).
pub fn write_psd_with_compression(doc: &Document, use_rle: bool) -> Vec<u8> {
    let w = doc.width as usize;
    let h = doc.height as usize;
    let n = w * h;

    let mut out = Vec::with_capacity(4096 + n * 4);

    // 1. File Header (26 bytes)
    out.extend_from_slice(PSD_SIG);
    out.extend_from_slice(&1u16.to_be_bytes()); // Version 1 (PSD)
    out.extend_from_slice(&[0u8; 6]); // Reserved
    out.extend_from_slice(&4u16.to_be_bytes()); // 4 channels: R, G, B, Alpha
    out.extend_from_slice(&doc.height.to_be_bytes());
    out.extend_from_slice(&doc.width.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes()); // 8 bits per channel
    out.extend_from_slice(&3u16.to_be_bytes()); // Color mode 3 = RGB

    // 2. Color Mode Data Section (empty for RGB)
    out.extend_from_slice(&0u32.to_be_bytes());

    // 3. Image Resources Section (ResolutionInfo 0x03ED = 72 PPI)
    let mut res = Vec::with_capacity(32);
    res.extend_from_slice(BIM_SIG);
    res.extend_from_slice(&0x03EDu16.to_be_bytes()); // ResolutionInfo
    res.extend_from_slice(&[0u8, 0u8]); // Empty Pascal name padded to even
    res.extend_from_slice(&16u32.to_be_bytes()); // Payload size = 16 bytes
    res.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72.0 DPI horizontal (16.16 fixed)
    res.extend_from_slice(&1u16.to_be_bytes()); // hResUnit = pixels/inch
    res.extend_from_slice(&1u16.to_be_bytes()); // widthUnit = inches
    res.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72.0 DPI vertical
    res.extend_from_slice(&1u16.to_be_bytes()); // vResUnit = pixels/inch
    res.extend_from_slice(&1u16.to_be_bytes()); // heightUnit = inches
    out.extend_from_slice(&(res.len() as u32).to_be_bytes());
    out.extend_from_slice(&res);

    // 4. Layer and Mask Information Section
    let mut layer_info = Vec::with_capacity(1024 + doc.layers.len() * (n / 2));

    // Negative layer count tells Photoshop/psd-tools that channel 4 of merged image is transparency!
    let layer_count_i16 = -(doc.layers.len().min(MAX_LAYERS) as i16);
    layer_info.extend_from_slice(&layer_count_i16.to_be_bytes());

    // Pre-encode all channel pixel blobs so we know exact channel lengths for Layer Records
    let mut all_layer_channels: Vec<Vec<(i16, Vec<u8>)>> = Vec::with_capacity(doc.layers.len());

    let mut ch_a = vec![0u8; n];
    let mut ch_r = vec![0u8; n];
    let mut ch_g = vec![0u8; n];
    let mut ch_b = vec![0u8; n];

    for layer in &doc.layers {
        // Bake non-destructive color adjustments into exported RGB channels; preserve mask as channel -2!
        let baked = layer.baked_pixels(false);
        for i in 0..n {
            let (r, g, b, a) = unpack_argb(baked[i]);
            ch_a[i] = a;
            ch_r[i] = r;
            ch_g[i] = g;
            ch_b[i] = b;
        }
        let mut channels: Vec<(i16, Vec<u8>)> = Vec::with_capacity(5);
        channels.push((-1i16, encode_channel_data(&ch_a, w, h, use_rle)));
        channels.push((0i16, encode_channel_data(&ch_r, w, h, use_rle)));
        channels.push((1i16, encode_channel_data(&ch_g, w, h, use_rle)));
        channels.push((2i16, encode_channel_data(&ch_b, w, h, use_rle)));
        if let Some(ref mask) = layer.mask {
            channels.push((-2i16, encode_channel_data(mask, w, h, use_rle)));
        }

        // Write Layer Record
        layer_info.extend_from_slice(&0i32.to_be_bytes()); // top
        layer_info.extend_from_slice(&0i32.to_be_bytes()); // left
        layer_info.extend_from_slice(&(doc.height as i32).to_be_bytes()); // bottom
        layer_info.extend_from_slice(&(doc.width as i32).to_be_bytes()); // right
        layer_info.extend_from_slice(&(channels.len() as u16).to_be_bytes());

        for (cid, blob) in &channels {
            layer_info.extend_from_slice(&cid.to_be_bytes());
            layer_info.extend_from_slice(&(blob.len() as u32).to_be_bytes());
        }

        layer_info.extend_from_slice(BIM_SIG);
        layer_info.extend_from_slice(&layer.blend_mode.psd_key());
        layer_info.push(layer.psd_opacity_u8());
        layer_info.push(0u8); // Clipping = base (0)
        // PSD flags: bit 0 = transparency protected, bit 1 = 1 means HIDDEN (0 = visible)
        let mut flags = 0u8;
        if layer.locked {
            flags |= 0x01;
        }
        if !layer.visible {
            flags |= 0x02;
        }
        layer_info.push(flags);
        layer_info.push(0u8); // Filler

        // Extra data field: Layer Mask Data + Blending Ranges + Pascal Name (padded to 4 bytes)
        let mut extra = Vec::with_capacity(64);
        if layer.mask.is_some() {
            // 20-byte MaskData matching channel -2 (top, left, bottom, right, default_color, flags, pad)
            extra.extend_from_slice(&20u32.to_be_bytes());
            extra.extend_from_slice(&0i32.to_be_bytes());
            extra.extend_from_slice(&0i32.to_be_bytes());
            extra.extend_from_slice(&(doc.height as i32).to_be_bytes());
            extra.extend_from_slice(&(doc.width as i32).to_be_bytes());
            extra.push(255u8); // Default color = white (revealed outside rect)
            extra.push(0u8); // Flags = 0 (enabled, absolute, non-inverted)
            extra.extend_from_slice(&0u16.to_be_bytes()); // 2-byte padding
        } else {
            extra.extend_from_slice(&0u32.to_be_bytes());
        }
        // Layer blending ranges data = empty
        extra.extend_from_slice(&0u32.to_be_bytes());
        // Pascal layer name padded to multiple of 4 bytes (ASCII-safe slice <= 255 bytes)
        let name_bytes = layer.name.as_bytes();
        let name_len = name_bytes.len().min(255);
        extra.push(name_len as u8);
        extra.extend_from_slice(&name_bytes[..name_len]);
        let pascal_total = 1 + name_len;
        let pad = (4 - (pascal_total % 4)) % 4;
        for _ in 0..pad {
            extra.push(0u8);
        }

        layer_info.extend_from_slice(&(extra.len() as u32).to_be_bytes());
        layer_info.extend_from_slice(&extra);

        all_layer_channels.push(channels);
    }

    // Channel Image Data for every layer in order
    for channels in &all_layer_channels {
        for (_, blob) in channels {
            layer_info.extend_from_slice(blob);
        }
    }

    // Layer Info length must be rounded up to multiple of 2
    if layer_info.len() % 2 != 0 {
        layer_info.push(0u8);
    }

    // Layer and Mask Info section wraps: [u32 layer_info_len][layer_info][u32 global_mask_len = 0]
    let lm_len = 4 + layer_info.len() + 4;
    out.extend_from_slice(&(lm_len as u32).to_be_bytes());
    out.extend_from_slice(&(layer_info.len() as u32).to_be_bytes());
    out.extend_from_slice(&layer_info);
    out.extend_from_slice(&0u32.to_be_bytes()); // Global layer mask info = empty

    // 5. Merged Composite Image Data Section (4 planar channels: R, G, B, A)
    let merged = doc.composite();
    for i in 0..n {
        let (r, g, b, a) = unpack_argb(merged.pixels[i]);
        ch_r[i] = r;
        ch_g[i] = g;
        ch_b[i] = b;
        ch_a[i] = a;
    }

    if use_rle {
        let planes: [&[u8]; 4] = [&ch_r, &ch_g, &ch_b, &ch_a];
        let mut counts: Vec<u16> = Vec::with_capacity(4 * h);
        let mut body: Vec<u8> = Vec::with_capacity(n * 2);
        for plane in planes {
            for y in 0..h {
                let start = body.len();
                packbits_encode_row(&plane[y * w..(y + 1) * w], &mut body);
                counts.push((body.len() - start).min(u16::MAX as usize) as u16);
            }
        }
        out.extend_from_slice(&1u16.to_be_bytes()); // Compression = 1 (PackBits RLE)
        for c in counts {
            out.extend_from_slice(&c.to_be_bytes());
        }
        out.extend_from_slice(&body);
    } else {
        out.extend_from_slice(&0u16.to_be_bytes()); // Compression = 0 (Raw)
        out.extend_from_slice(&ch_r);
        out.extend_from_slice(&ch_g);
        out.extend_from_slice(&ch_b);
        out.extend_from_slice(&ch_a);
    }

    out
}

// ============================================================================
// PSD Binary Reader (Version 1, 8-bit RGB/Grayscale, Raw & PackBits RLE)
// ============================================================================

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| String::from("PSD offset overflow"))?;
        if end > self.data.len() {
            return Err(String::from("PSD unexpected EOF"));
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn skip(&mut self, n: usize) -> Result<(), String> {
        let _ = self.read_bytes(n)?;
        Ok(())
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self) -> Result<i16, String> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

struct ParsedLayerMeta {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
    channels: Vec<(i16, usize)>,
    blend_mode: BlendMode,
    opacity: u8,
    visible: bool,
    locked: bool,
    name: String,
    mask_rect: Option<(i32, i32, i32, i32, u8)>, // (top, left, bottom, right, default_color)
}

fn decode_channel_blob(blob: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Ok(Vec::new());
    }
    if blob.len() < 2 {
        return Err(String::from("PSD channel blob truncated"));
    }
    let comp = u16::from_be_bytes([blob[0], blob[1]]);
    let payload = &blob[2..];
    match comp {
        0 => {
            let need = w * h;
            if payload.len() < need {
                return Err(String::from("PSD raw channel truncated"));
            }
            Ok(payload[..need].to_vec())
        }
        1 => {
            let counts_bytes = h * 2;
            if payload.len() < counts_bytes {
                return Err(String::from("PSD RLE row counts truncated"));
            }
            let mut off = counts_bytes;
            let mut out = Vec::with_capacity(w * h);
            for row in 0..h {
                let rlen = u16::from_be_bytes([payload[row * 2], payload[row * 2 + 1]]) as usize;
                if off + rlen > payload.len() {
                    return Err(String::from("PSD RLE scanline truncated"));
                }
                let decoded = packbits_decode_row(&payload[off..off + rlen], w)?;
                out.extend_from_slice(&decoded);
                off += rlen;
            }
            Ok(out)
        }
        other => Err(format!("PSD unsupported channel compression {other}")),
    }
}

/// Parse an Adobe Photoshop `.psd` file (v1, 8-bit RGB/Grayscale, Raw & PackBits RLE)
/// into a multi-layer `Document`.
pub fn read_psd(bytes: &[u8]) -> Result<Document, String> {
    let mut c = Cursor::new(bytes);

    // 1. Header
    let sig = c.read_bytes(4)?;
    if sig != PSD_SIG {
        return Err(String::from("Not a PSD file (missing 8BPS signature)"));
    }
    let version = c.read_u16()?;
    if version != 1 {
        return Err(format!("Unsupported PSD version {version} (expected 1)"));
    }
    c.skip(6)?;
    let channels = c.read_u16()?;
    let height = c.read_u32()?;
    let width = c.read_u32()?;
    let depth = c.read_u16()?;
    let color_mode = c.read_u16()?;

    if width == 0 || height == 0 || width > MAX_CANVAS_DIM || height > MAX_CANVAS_DIM {
        return Err(format!(
            "PSD dimensions {}x{} exceed limit ({MAX_CANVAS_DIM}x{MAX_CANVAS_DIM})",
            width, height
        ));
    }
    if depth != 8 {
        return Err(format!("Unsupported PSD bit depth {depth} (expected 8)"));
    }
    if color_mode != 3 && color_mode != 1 {
        return Err(format!("Unsupported PSD color mode {color_mode} (expected RGB=3 or Gray=1)"));
    }
    if channels == 0 || channels > 56 {
        return Err(format!("Invalid PSD channel count {channels}"));
    }

    // 2. Color Mode Data
    let cm_len = c.read_u32()? as usize;
    c.skip(cm_len)?;

    // 3. Image Resources
    let res_len = c.read_u32()? as usize;
    c.skip(res_len)?;

    // 4. Layer and Mask Information Section
    let lm_len = c.read_u32()? as usize;
    let lm_end = c
        .pos
        .checked_add(lm_len)
        .ok_or_else(|| String::from("PSD layer section overflow"))?;
    if lm_end > bytes.len() {
        return Err(String::from("PSD layer section truncated"));
    }

    let mut parsed_layers: Vec<Layer> = Vec::new();
    let mut next_id = 1u32;

    if lm_len >= 4 {
        let layer_info_len = c.read_u32()? as usize;
        let li_end = c.pos.saturating_add(layer_info_len).min(lm_end);
        if layer_info_len >= 2 && c.pos + 2 <= li_end {
            let raw_count = c.read_i16()?;
            let layer_count = raw_count.unsigned_abs() as usize;
            let mut metas: Vec<ParsedLayerMeta> = Vec::with_capacity(layer_count.min(MAX_LAYERS));

            for idx in 0..layer_count {
                let top = c.read_i32()?;
                let left = c.read_i32()?;
                let bottom = c.read_i32()?;
                let right = c.read_i32()?;
                let nch = c.read_u16()? as usize;
                let mut ch_info = Vec::with_capacity(nch);
                for _ in 0..nch {
                    let cid = c.read_i16()?;
                    let clen = c.read_u32()? as usize;
                    ch_info.push((cid, clen));
                }
                let bsig = c.read_bytes(4)?;
                if bsig != BIM_SIG {
                    return Err(String::from("PSD invalid layer blend signature"));
                }
                let bkey_s = c.read_bytes(4)?;
                let blend_mode = BlendMode::from_psd_key([bkey_s[0], bkey_s[1], bkey_s[2], bkey_s[3]]);
                let opacity = c.read_u8()?;
                let _clipping = c.read_u8()?;
                let flags = c.read_u8()?;
                let _filler = c.read_u8()?;
                let visible = (flags & 0x02) == 0;
                let locked = (flags & 0x01) != 0;

                let extra_len = c.read_u32()? as usize;
                let extra_end = c.pos.saturating_add(extra_len).min(li_end);

                // Mask data
                let mut mask_rect = None;
                if c.pos + 4 <= extra_end {
                    let mask_len = c.read_u32()? as usize;
                    let mask_end = c.pos.saturating_add(mask_len).min(extra_end);
                    if mask_len >= 20 && c.pos + 18 <= mask_end {
                        let mt = c.read_i32()?;
                        let ml = c.read_i32()?;
                        let mb = c.read_i32()?;
                        let mr = c.read_i32()?;
                        let def_col = c.read_u8()?;
                        let _mflags = c.read_u8()?;
                        mask_rect = Some((mt, ml, mb, mr, def_col));
                    }
                    c.pos = mask_end;
                }

                // Blending ranges
                if c.pos + 4 <= extra_end {
                    let br_len = c.read_u32()? as usize;
                    c.pos = c.pos.saturating_add(br_len).min(extra_end);
                }

                // Pascal layer name padded to 4 bytes
                let mut name = format!("Layer {}", idx + 1);
                if c.pos < extra_end {
                    let nlen = c.read_u8()? as usize;
                    if c.pos + nlen <= extra_end {
                        let nb = c.read_bytes(nlen)?;
                        if let Ok(s) = core::str::from_utf8(nb) {
                            if !s.is_empty() {
                                name = String::from(s);
                            }
                        }
                        let pad = (4 - ((1 + nlen) % 4)) % 4;
                        c.pos = c.pos.saturating_add(pad).min(extra_end);
                    }
                }

                // Scan any additional layer info blocks inside extra_end for `luni` Unicode name
                while c.pos + 12 <= extra_end {
                    let sig4 = &bytes[c.pos..c.pos + 4];
                    if sig4 != b"8BIM" && sig4 != b"8B64" {
                        break;
                    }
                    let key4 = &bytes[c.pos + 4..c.pos + 8];
                    let blen = u32::from_be_bytes([
                        bytes[c.pos + 8],
                        bytes[c.pos + 9],
                        bytes[c.pos + 10],
                        bytes[c.pos + 11],
                    ]) as usize;
                    let bstart = c.pos + 12;
                    let bend = bstart.saturating_add(blen).min(extra_end);
                    if key4 == b"luni" && blen >= 4 && bstart + 4 <= bend {
                        let char_cnt = u32::from_be_bytes([
                            bytes[bstart],
                            bytes[bstart + 1],
                            bytes[bstart + 2],
                            bytes[bstart + 3],
                        ]) as usize;
                        let mut uname = String::new();
                        let mut p = bstart + 4;
                        for _ in 0..char_cnt.min(128) {
                            if p + 2 > bend {
                                break;
                            }
                            let cu = u16::from_be_bytes([bytes[p], bytes[p + 1]]);
                            p += 2;
                            if cu == 0 {
                                break;
                            }
                            if let Some(ch) = char::from_u32(cu as u32) {
                                uname.push(ch);
                            }
                        }
                        if !uname.is_empty() {
                            name = uname;
                        }
                    }
                    c.pos = bend + (blen & 1);
                }

                c.pos = extra_end;
                metas.push(ParsedLayerMeta {
                    top,
                    left,
                    bottom,
                    right,
                    channels: ch_info,
                    blend_mode,
                    opacity,
                    visible,
                    locked,
                    name,
                    mask_rect,
                });
            }

            // Read channel image data for each layer
            let cw = width as i32;
            let ch = height as i32;
            for meta in metas {
                let lw = (meta.right - meta.left).max(0) as usize;
                let lh = (meta.bottom - meta.top).max(0) as usize;
                let mut ch_r: Option<Vec<u8>> = None;
                let mut ch_g: Option<Vec<u8>> = None;
                let mut ch_b: Option<Vec<u8>> = None;
                let mut ch_a: Option<Vec<u8>> = None;
                let mut ch_m: Option<Vec<u8>> = None;

                for &(cid, clen) in &meta.channels {
                    let blob = c.read_bytes(clen)?;
                    if cid == -2 {
                        if let Some((mt, ml, mb, mr, _)) = meta.mask_rect {
                            let mw = (mr - ml).max(0) as usize;
                            let mh = (mb - mt).max(0) as usize;
                            if mw > 0 && mh > 0 && mw <= MAX_CANVAS_DIM as usize * 2 && mh <= MAX_CANVAS_DIM as usize * 2 {
                                ch_m = Some(decode_channel_blob(blob, mw, mh)?);
                            }
                        }
                    } else if lw > 0 && lh > 0 && lw <= MAX_CANVAS_DIM as usize * 2 && lh <= MAX_CANVAS_DIM as usize * 2 {
                        match cid {
                            -1 => ch_a = Some(decode_channel_blob(blob, lw, lh)?),
                            0 => ch_r = Some(decode_channel_blob(blob, lw, lh)?),
                            1 => ch_g = Some(decode_channel_blob(blob, lw, lh)?),
                            2 => ch_b = Some(decode_channel_blob(blob, lw, lh)?),
                            _ => {}
                        }
                    }
                }

                if parsed_layers.len() >= MAX_LAYERS {
                    continue;
                }

                let mut layer = Layer::new(next_id, meta.name, width, height, 0);
                next_id += 1;
                layer.blend_mode = meta.blend_mode;
                layer.set_opacity_from_u8(meta.opacity);
                layer.visible = meta.visible;
                layer.locked = meta.locked;

                if lw > 0 && lh > 0 {
                    for ly in 0..lh {
                        let cy = meta.top + ly as i32;
                        if cy < 0 || cy >= ch {
                            continue;
                        }
                        for lx in 0..lw {
                            let cx = meta.left + lx as i32;
                            if cx < 0 || cx >= cw {
                                continue;
                            }
                            let si = ly * lw + lx;
                            let r = ch_r.as_ref().and_then(|v| v.get(si).copied()).unwrap_or(0);
                            let g = if color_mode == 1 {
                                r
                            } else {
                                ch_g.as_ref().and_then(|v| v.get(si).copied()).unwrap_or(0)
                            };
                            let b = if color_mode == 1 {
                                r
                            } else {
                                ch_b.as_ref().and_then(|v| v.get(si).copied()).unwrap_or(0)
                            };
                            let a = ch_a.as_ref().and_then(|v| v.get(si).copied()).unwrap_or(255);
                            layer.pixels[(cy as usize) * (width as usize) + (cx as usize)] =
                                pack_argb(r, g, b, a);
                        }
                    }
                }

                if let (Some((mt, ml, mb, mr, def_col)), Some(mbytes)) = (meta.mask_rect, ch_m) {
                    let mw = (mr - ml).max(0) as usize;
                    let mh = (mb - mt).max(0) as usize;
                    let mut full_mask = vec![def_col; (width as usize) * (height as usize)];
                    for my in 0..mh {
                        let cy = mt + my as i32;
                        if cy < 0 || cy >= ch {
                            continue;
                        }
                        for mx in 0..mw {
                            let cx = ml + mx as i32;
                            if cx < 0 || cx >= cw {
                                continue;
                            }
                            full_mask[(cy as usize) * (width as usize) + (cx as usize)] =
                                mbytes[my * mw + mx];
                        }
                    }
                    layer.mask = Some(full_mask);
                }

                parsed_layers.push(layer);
            }
        }
    }
    c.pos = lm_end;

    // 5. Fallback to Merged Image Data if no layers were present (flat PSD)
    if parsed_layers.is_empty() && c.remaining() >= 2 {
        let comp = c.read_u16()?;
        let w = width as usize;
        let h = height as usize;
        let n_ch = channels as usize;
        let mut planes: Vec<Vec<u8>> = Vec::with_capacity(n_ch.min(4));
        match comp {
            0 => {
                for ch_i in 0..n_ch {
                    let p = c.read_bytes(w * h)?;
                    if ch_i < 4 {
                        planes.push(p.to_vec());
                    }
                }
            }
            1 => {
                let total_rows = n_ch * h;
                let mut counts = Vec::with_capacity(total_rows);
                for _ in 0..total_rows {
                    counts.push(c.read_u16()? as usize);
                }
                for ch_i in 0..n_ch {
                    let mut plane = Vec::with_capacity(w * h);
                    for row in 0..h {
                        let rlen = counts[ch_i * h + row];
                        let rdata = c.read_bytes(rlen)?;
                        if ch_i < 4 {
                            let dec = packbits_decode_row(rdata, w)?;
                            plane.extend_from_slice(&dec);
                        }
                    }
                    if ch_i < 4 {
                        planes.push(plane);
                    }
                }
            }
            other => return Err(format!("PSD unsupported merged compression {other}")),
        }

        let mut bg = Layer::new(1, "Background", width, height, pack_argb(0, 0, 0, 255));
        for i in 0..(w * h) {
            let r = planes.first().and_then(|p| p.get(i).copied()).unwrap_or(0);
            let g = if color_mode == 1 {
                r
            } else {
                planes.get(1).and_then(|p| p.get(i).copied()).unwrap_or(0)
            };
            let b = if color_mode == 1 {
                r
            } else {
                planes.get(2).and_then(|p| p.get(i).copied()).unwrap_or(0)
            };
            let a = if color_mode == 1 {
                planes.get(1).and_then(|p| p.get(i).copied()).unwrap_or(255)
            } else {
                planes.get(3).and_then(|p| p.get(i).copied()).unwrap_or(255)
            };
            bg.pixels[i] = pack_argb(r, g, b, a);
        }
        parsed_layers.push(bg);
    }

    if parsed_layers.is_empty() {
        return Err(String::from("PSD contained neither layers nor merged image data"));
    }

    Ok(Document::from_layers(width, height, parsed_layers))
}
