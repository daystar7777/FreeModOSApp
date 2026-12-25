//! AniStudio Pro — Industry-standard exporters:
//! - Animated GIF89a (`.gif`) via `studio_io::encode_animated_gif`
//! - Standards-compliant Animated SVG 1.1 with SMIL `<animate>` (`.svg`) via `studio_io::XmlWriter`
//! - PNG Spritesheet (`_sheet.png`) via `studio_io::encode_png`

use alloc::{format, string::String, vec::Vec};
use studio_io::{encode_animated_gif, encode_png, RgbaImage, XmlWriter};

use crate::model::{
    star_poly_points, AnimShape, ColorRgba, Frame, LayerMeta, ShapeKind, LAYER_COUNT,
};
use crate::raster::{render_frame_rgba, render_stage, StageXform};

/// Convert FPS (`6`, `12`, `24`) to GIF89a delay in centiseconds (1/100 s).
#[inline]
pub fn fps_to_gif_delay_cs(fps: u8) -> u16 {
    match fps {
        0..=7 => 17,  // ~6 FPS (167 ms)
        8..=16 => 8,  // ~12 FPS (83 ms)
        _ => 4,       // ~24 FPS (42 ms)
    }
}

/// Export all frames as a standards-compliant Animated GIF89a byte stream.
pub fn export_animated_gif_bytes(
    width: u32,
    height: u32,
    bg: ColorRgba,
    frames: &[Frame],
    layers_meta: &[LayerMeta; LAYER_COUNT],
    fps: u8,
    loop_playback: bool,
) -> Option<Vec<u8>> {
    if frames.is_empty() {
        return None;
    }
    let delay_cs = fps_to_gif_delay_cs(fps);
    let mut rendered: Vec<RgbaImage> = Vec::with_capacity(frames.len());
    for i in 0..frames.len() {
        let img = render_frame_rgba(width, height, bg, frames, i, layers_meta, false, loop_playback)?;
        rendered.push(img);
    }
    let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|img| (img, delay_cs)).collect();
    Some(encode_animated_gif(&refs, loop_playback))
}

/// Export all frames tiled into a crisp RGBA PNG spritesheet (`<= 2048px` per axis).
/// Returns `(sheet_width, sheet_height, cols, rows, png_bytes)`.
pub fn export_spritesheet_png_bytes(
    stage_w: u32,
    stage_h: u32,
    bg: ColorRgba,
    frames: &[Frame],
    layers_meta: &[LayerMeta; LAYER_COUNT],
    loop_playback: bool,
) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    if frames.is_empty() {
        return None;
    }
    let count = frames.len() as u32;
    let cols = (libm::ceilf(libm::sqrtf(count as f32)) as u32).clamp(1, 6);
    let rows = count.div_ceil(cols).max(1);

    // Automatically fit within studio_io::MAX_IMAGE_DIM (2048) if many frames exist
    let max_scale_x = 2048.0 / ((cols * stage_w) as f32);
    let max_scale_y = 2048.0 / ((rows * stage_h) as f32);
    let scale = max_scale_x.min(max_scale_y).min(1.0);
    let cell_w = (libm::floorf(stage_w as f32 * scale) as u32).max(16);
    let cell_h = (libm::floorf(stage_h as f32 * scale) as u32).max(16);
    let sheet_w = cols * cell_w;
    let sheet_h = rows * cell_h;

    let mut sheet = RgbaImage::new(sheet_w, sheet_h, RgbaImage::pack(bg.r, bg.g, bg.b, 255))?;
    let mut cell = RgbaImage::new(cell_w, cell_h, RgbaImage::pack(bg.r, bg.g, bg.b, 255))?;
    let bg_px = RgbaImage::pack(bg.r, bg.g, bg.b, 255);
    let xf = StageXform {
        ox: 0.0,
        oy: 0.0,
        scale: (cell_w as f32) / (stage_w as f32),
    };

    for (idx, _) in frames.iter().enumerate() {
        cell.pixels.fill(bg_px);
        render_stage(&mut cell, frames, idx, layers_meta, false, loop_playback, xf);
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let dst_x0 = (col * cell_w) as usize;
        let dst_y0 = (row * cell_h) as usize;
        for y in 0..(cell_h as usize) {
            let src_row = &cell.pixels[y * (cell_w as usize)..(y + 1) * (cell_w as usize)];
            let dst_off = (dst_y0 + y) * (sheet_w as usize) + dst_x0;
            sheet.pixels[dst_off..dst_off + (cell_w as usize)].copy_from_slice(src_row);
        }
    }

    Some((sheet_w, sheet_h, cols, rows, encode_png(&sheet)))
}

fn fmt_svg_num(v: f32) -> String {
    let r = libm::roundf(v * 100.0) as i32;
    let neg = r < 0;
    let abs = r.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if frac == 0 {
        if neg { format!("-{whole}") } else { format!("{whole}") }
    } else if neg {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

fn fmt_svg_opacity(op: u8, alpha: u8) -> Option<String> {
    let combined = (op as f32 / 100.0) * (alpha as f32 / 255.0);
    if combined >= 0.995 {
        None
    } else {
        Some(fmt_svg_num(combined.clamp(0.0, 1.0)))
    }
}

fn emit_svg_shape(w: &mut XmlWriter, shape: &AnimShape) {
    let fill_str = match shape.fill {
        Some(c) => c.to_hex_string(),
        None => String::from("none"),
    };
    let stroke_str = match shape.stroke {
        Some(c) => c.to_hex_string(),
        None => String::from("none"),
    };
    let sw_str = fmt_svg_num(shape.stroke_width);
    let alpha_ref = shape
        .fill
        .or(shape.stroke)
        .map(|c| c.a)
        .unwrap_or(255);
    let op_opt = fmt_svg_opacity(shape.opacity, alpha_ref);

    match &shape.kind {
        ShapeKind::Brush { pts } => {
            if pts.is_empty() {
                return;
            }
            let mut d = String::with_capacity(pts.len() * 12);
            for (i, p) in pts.iter().enumerate() {
                if i == 0 {
                    d.push_str(&format!("M {} {}", fmt_svg_num(p.x), fmt_svg_num(p.y)));
                } else {
                    d.push_str(&format!(" L {} {}", fmt_svg_num(p.x), fmt_svg_num(p.y)));
                }
            }
            let col = shape
                .stroke
                .or(shape.fill)
                .map(|c| c.to_hex_string())
                .unwrap_or_else(|| String::from("#38BDF8"));
            let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(8);
            attrs.push(("d", &d));
            attrs.push(("fill", "none"));
            attrs.push(("stroke", &col));
            attrs.push(("stroke-width", &sw_str));
            attrs.push(("stroke-linecap", "round"));
            attrs.push(("stroke-linejoin", "round"));
            if let Some(ref op) = op_opt {
                attrs.push(("opacity", op));
            }
            w.empty("path", &attrs);
        }
        ShapeKind::Line { x1, y1, x2, y2 } => {
            let sx1 = fmt_svg_num(*x1);
            let sy1 = fmt_svg_num(*y1);
            let sx2 = fmt_svg_num(*x2);
            let sy2 = fmt_svg_num(*y2);
            let col = shape
                .stroke
                .or(shape.fill)
                .map(|c| c.to_hex_string())
                .unwrap_or_else(|| String::from("#F8FAFC"));
            let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(8);
            attrs.push(("x1", &sx1));
            attrs.push(("y1", &sy1));
            attrs.push(("x2", &sx2));
            attrs.push(("y2", &sy2));
            attrs.push(("stroke", &col));
            attrs.push(("stroke-width", &sw_str));
            attrs.push(("stroke-linecap", "round"));
            if let Some(ref op) = op_opt {
                attrs.push(("opacity", op));
            }
            w.empty("line", &attrs);
        }
        ShapeKind::Rect { x, y, w: rw, h: rh } => {
            let sx = fmt_svg_num(*x);
            let sy = fmt_svg_num(*y);
            let sw = fmt_svg_num(*rw);
            let sh = fmt_svg_num(*rh);
            let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(9);
            attrs.push(("x", &sx));
            attrs.push(("y", &sy));
            attrs.push(("width", &sw));
            attrs.push(("height", &sh));
            attrs.push(("fill", &fill_str));
            attrs.push(("stroke", &stroke_str));
            if shape.stroke.is_some() {
                attrs.push(("stroke-width", &sw_str));
            }
            if let Some(ref op) = op_opt {
                attrs.push(("opacity", op));
            }
            w.empty("rect", &attrs);
        }
        ShapeKind::Ellipse { cx, cy, rx, ry } => {
            let scx = fmt_svg_num(*cx);
            let scy = fmt_svg_num(*cy);
            let srx = fmt_svg_num(*rx);
            let sry = fmt_svg_num(*ry);
            let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(9);
            attrs.push(("cx", &scx));
            attrs.push(("cy", &scy));
            attrs.push(("rx", &srx));
            attrs.push(("ry", &sry));
            attrs.push(("fill", &fill_str));
            attrs.push(("stroke", &stroke_str));
            if shape.stroke.is_some() {
                attrs.push(("stroke-width", &sw_str));
            }
            if let Some(ref op) = op_opt {
                attrs.push(("opacity", op));
            }
            w.empty("ellipse", &attrs);
        }
        ShapeKind::StarPoly { cx, cy, outer_r, inner_r, points, rotation_deg } => {
            let verts = star_poly_points(*cx, *cy, *outer_r, *inner_r, *points, *rotation_deg);
            let mut pts_str = String::with_capacity(verts.len() * 14);
            for (i, p) in verts.iter().enumerate() {
                if i > 0 {
                    pts_str.push(' ');
                }
                pts_str.push_str(&format!("{},{}", fmt_svg_num(p.x), fmt_svg_num(p.y)));
            }
            let mut attrs: Vec<(&str, &str)> = Vec::with_capacity(7);
            attrs.push(("points", &pts_str));
            attrs.push(("fill", &fill_str));
            attrs.push(("stroke", &stroke_str));
            if shape.stroke.is_some() {
                attrs.push(("stroke-width", &sw_str));
                attrs.push(("stroke-linejoin", "round"));
            }
            if let Some(ref op) = op_opt {
                attrs.push(("opacity", op));
            }
            w.empty("polygon", &attrs);
        }
    }
}

/// Export all frames as a standards-compliant Animated SVG 1.1 with SMIL `<animate>`
/// frame-switching elements (readable by Chrome/Firefox/Safari, Inkscape, and `lxml`).
pub fn export_animated_svg_string(
    width: i32,
    height: i32,
    bg: ColorRgba,
    frames: &[Frame],
    layers_meta: &[LayerMeta; LAYER_COUNT],
    fps: u8,
    loop_playback: bool,
) -> String {
    let mut w = XmlWriter::with_decl();
    let w_str = format!("{width}");
    let h_str = format!("{height}");
    let vb = format!("0 0 {width} {height}");
    let fps_safe = fps.max(1) as f32;
    let frame_count = frames.len().max(1);
    let dur_s = (frame_count as f32) / fps_safe;
    let dur_str = format!("{:.3}s", dur_s);
    let repeat_str = if loop_playback { "indefinite" } else { "1" };

    w.open(
        "svg",
        &[
            ("xmlns", "http://www.w3.org/2000/svg"),
            ("version", "1.1"),
            ("width", &w_str),
            ("height", &h_str),
            ("viewBox", &vb),
        ],
    );
    w.raw("\n  ");
    w.elem_text("title", &[], "AniStudio Pro Animation");
    w.raw("\n  ");
    let desc = format!(
        "Exported by AniStudio Pro (FreeModOS) — {} frames at {} FPS",
        frame_count,
        fps.max(1)
    );
    w.elem_text("desc", &[], &desc);
    w.raw("\n  ");

    let bg_hex = bg.to_hex_string();
    w.empty(
        "rect",
        &[
            ("id", "stage-bg"),
            ("x", "0"),
            ("y", "0"),
            ("width", &w_str),
            ("height", &h_str),
            ("fill", &bg_hex),
        ],
    );

    // Precompute SMIL keyTimes for discrete frame display animation
    let mut key_times = String::new();
    if frame_count > 1 {
        for i in 0..frame_count {
            if i > 0 {
                key_times.push(';');
            }
            if i == 0 {
                key_times.push('0');
            } else {
                key_times.push_str(&format!("{:.4}", (i as f32) / (frame_count as f32)));
            }
        }
    }

    for (fi, frame) in frames.iter().enumerate() {
        let fid = format!("frame-{}", fi + 1);
        let init_disp = if fi == 0 { "inline" } else { "none" };
        w.raw("\n  ");
        w.open("g", &[("id", &fid), ("display", init_disp)]);

        if frame_count > 1 {
            let mut vals = String::with_capacity(frame_count * 7);
            for k in 0..frame_count {
                if k > 0 {
                    vals.push(';');
                }
                vals.push_str(if k == fi { "inline" } else { "none" });
            }
            w.raw("\n    ");
            w.empty(
                "animate",
                &[
                    ("attributeName", "display"),
                    ("values", &vals),
                    ("keyTimes", &key_times),
                    ("calcMode", "discrete"),
                    ("dur", &dur_str),
                    ("repeatCount", repeat_str),
                    ("fill", "freeze"),
                ],
            );
        }

        for li in 0..LAYER_COUNT {
            if !layers_meta[li].visible || frame.layers[li].is_empty() {
                continue;
            }
            let lid = format!("f{}-layer-{}", fi + 1, li + 1);
            w.raw("\n    ");
            w.open("g", &[("id", &lid), ("data-layer", &layers_meta[li].name)]);
            for sh in &frame.layers[li] {
                w.raw("\n      ");
                emit_svg_shape(&mut w, sh);
            }
            w.raw("\n    ");
            w.close("g");
        }

        w.raw("\n  ");
        w.close("g");
    }

    w.raw("\n");
    w.close("svg");
    w.raw("\n");
    w.finish()
}
