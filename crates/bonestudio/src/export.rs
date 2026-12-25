//! Real Industry Spine-Compatible Exporters & Importer:
//! 1. Spine-compatible Skeleton JSON (`rig.skel.json`): `"skeleton"`, `"bones"`,
//!    `"slots"`, `"ik"`, `"skins"` (3 skins), and `"animations"` (`Walk`, `Idle`, `Jump`).
//! 2. LibGDX / Spine Texture Atlas (`rig.atlas` + packed RGBA `rig.png`).
//! 3. Animated GIF89a (`anim.gif`) via `studio_io::encode_animated_gif`.
//! 4. 4x4 PNG Spritesheet (`sheet.png`) via `studio_io::encode_png`.

use alloc::{format, string::String, vec::Vec};
use gui_core::Rect;
use studio_io::{encode_animated_gif, encode_png, RgbaImage};

use crate::math::{fmt_fp_px, fmt_frame_time, fmt_hundredths, px_to_fp};
use crate::raster::{render_atlas_region_sprite, render_rig, StageView};
use crate::rig::{
    evaluate_pose, sorted_draw_order, AnimClip, BoneDef, CurveMode, IkConstraint, SkinId, SlotKind,
};

pub const ATLAS_W: u32 = 512;
pub const ATLAS_H: u32 = 256;

const ATLAS_SLOT_KINDS: [SlotKind; 8] = [
    SlotKind::Pelvis,
    SlotKind::Torso,
    SlotKind::Head,
    SlotKind::UpperArm,
    SlotKind::Forearm,
    SlotKind::Thigh,
    SlotKind::Shin,
    SlotKind::Module,
];

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Export valid Spine 3.8-compatible `.skel.json` schema containing:
/// `"skeleton"`, `"bones"`, `"slots"`, `"ik"`, `"skins"`, and `"animations"`.
pub fn export_spine_skel_json(
    bones: &[BoneDef],
    ik_constraints: &[IkConstraint],
    clips: &[AnimClip],
) -> String {
    let fps = clips.first().map(|c| c.fps).unwrap_or(12);
    let mut out = String::with_capacity(16 * 1024);

    out.push_str("{\n");
    // 1. skeleton header
    out.push_str("  \"skeleton\": {\n");
    out.push_str("    \"hash\": \"bonestudio-v010\",\n");
    out.push_str("    \"spine\": \"3.8.99\",\n");
    out.push_str("    \"x\": -96,\n");
    out.push_str("    \"y\": 0,\n");
    out.push_str("    \"width\": 192,\n");
    out.push_str("    \"height\": 240,\n");
    out.push_str(&format!("    \"fps\": {fps},\n"));
    out.push_str("    \"images\": \"./\",\n");
    out.push_str("    \"audio\": \"\"\n");
    out.push_str("  },\n");

    // 2. bones hierarchy (+ IK target helper bones for strict Spine runtime compatibility)
    out.push_str("  \"bones\": [\n");
    let total_bone_entries = bones.len() + ik_constraints.len();
    for (i, b) in bones.iter().enumerate() {
        out.push_str("    { ");
        out.push_str(&format!("\"name\": \"{}\"", escape_json(&b.name)));
        if let Some(pidx) = b.parent {
            if let Some(pb) = bones.get(pidx) {
                out.push_str(&format!(", \"parent\": \"{}\"", escape_json(&pb.name)));
            }
        }
        if b.length_px > 0 {
            out.push_str(&format!(", \"length\": {}", b.length_px));
        }
        if b.x_fp != 0 {
            out.push_str(&format!(", \"x\": {}", fmt_fp_px(b.x_fp)));
        }
        if b.y_fp != 0 {
            out.push_str(&format!(", \"y\": {}", fmt_fp_px(b.y_fp)));
        }
        if b.rot_cdeg != 0 {
            out.push_str(&format!(", \"rotation\": {}", fmt_hundredths(b.rot_cdeg)));
        }
        if b.scale_pct != 100 {
            let sc = fmt_hundredths(b.scale_pct);
            out.push_str(&format!(", \"scaleX\": {sc}, \"scaleY\": {sc}"));
        }
        let (r, g, bl) = b.bone_color;
        out.push_str(&format!(", \"color\": \"{r:02x}{g:02x}{bl:02x}ff\" }}"));
        if i + 1 < total_bone_entries {
            out.push(',');
        }
        out.push('\n');
    }
    for (k, ik) in ik_constraints.iter().enumerate() {
        let entry_idx = bones.len() + k;
        out.push_str(&format!(
            "    {{ \"name\": \"{}_target\", \"parent\": \"root\", \"x\": {}, \"y\": {}, \"color\": \"22d3eeff\" }}",
            escape_json(&ik.name),
            fmt_fp_px(ik.target.x),
            fmt_fp_px(ik.target.y)
        ));
        if entry_idx + 1 < total_bone_entries {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ],\n");

    // 3. slots in painter's draw order
    let draw_slots: Vec<usize> = sorted_draw_order(bones)
        .into_iter()
        .filter(|&i| bones[i].slot_kind != SlotKind::None && !bones[i].slot_name.is_empty())
        .collect();
    out.push_str("  \"slots\": [\n");
    for (si, &bidx) in draw_slots.iter().enumerate() {
        let b = &bones[bidx];
        let region = b.slot_kind.atlas_region();
        out.push_str(&format!(
            "    {{ \"name\": \"{}\", \"bone\": \"{}\", \"attachment\": \"{}\" }}",
            escape_json(&b.slot_name),
            escape_json(&b.name),
            escape_json(region)
        ));
        if si + 1 < draw_slots.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ],\n");

    // 4. ik constraints
    out.push_str("  \"ik\": [\n");
    for (idx, ik) in ik_constraints.iter().enumerate() {
        let p_name = bones.get(ik.parent_bone).map(|b| b.name.as_str()).unwrap_or("thigh_l");
        let c_name = bones.get(ik.child_bone).map(|b| b.name.as_str()).unwrap_or("shin_l");
        let mix = if ik.enabled { "1" } else { "0" };
        out.push_str(&format!(
            "    {{ \"name\": \"{}\", \"order\": {}, \"bones\": [\"{}\", \"{}\"], \"target\": \"{}_target\", \"bendPositive\": {}, \"mix\": {} }}",
            escape_json(&ik.name),
            idx,
            escape_json(p_name),
            escape_json(c_name),
            escape_json(&ik.name),
            if ik.bend_positive { "true" } else { "false" },
            mix
        ));
        if idx + 1 < ik_constraints.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ],\n");

    // 5. skins (all 3 character skins mapped to packed atlas regions)
    out.push_str("  \"skins\": [\n");
    for (sk_i, skin) in SkinId::ALL.iter().copied().enumerate() {
        let prefix = skin.atlas_prefix();
        out.push_str("    {\n");
        out.push_str(&format!("      \"name\": \"{}\",\n", escape_json(skin.name())));
        out.push_str("      \"attachments\": {\n");
        for (si, &bidx) in draw_slots.iter().enumerate() {
            let b = &bones[bidx];
            let region = b.slot_kind.atlas_region();
            let (sw, sh) = b.slot_kind.sprite_dims();
            let cx = b.length_px / 2;
            out.push_str(&format!(
                "        \"{}\": {{ \"{}\": {{ \"name\": \"{}/{}\", \"x\": {}, \"y\": 0, \"rotation\": 0, \"width\": {}, \"height\": {} }} }}",
                escape_json(&b.slot_name),
                escape_json(region),
                prefix,
                escape_json(region),
                cx,
                sw,
                sh
            ));
            if si + 1 < draw_slots.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("      }\n");
        out.push_str("    }");
        if sk_i + 1 < SkinId::ALL.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ],\n");

    // 6. animations (per-bone rotate and translate timelines)
    out.push_str("  \"animations\": {\n");
    for (ci, clip) in clips.iter().enumerate() {
        out.push_str(&format!("    \"{}\": {{\n", escape_json(&clip.name)));
        out.push_str("      \"bones\": {\n");
        let active_tracks: Vec<(usize, &Vec<_>)> = clip
            .tracks
            .iter()
            .enumerate()
            .filter(|(bi, tr)| *bi < bones.len() && !tr.is_empty())
            .collect();

        for (ti, (bi, keys)) in active_tracks.iter().enumerate() {
            let bname = &bones[*bi].name;
            let has_translate = keys.iter().any(|k| k.dx_fp != 0 || k.dy_fp != 0);
            out.push_str(&format!("        \"{}\": {{\n", escape_json(bname)));

            // rotate timeline
            out.push_str("          \"rotate\": [\n");
            for (ki, k) in keys.iter().enumerate() {
                let t = fmt_frame_time(k.frame, clip.fps);
                let ang = fmt_hundredths(k.rot_delta_cdeg);
                let curve_part = match k.curve {
                    CurveMode::Linear => String::new(),
                    CurveMode::EaseInOut => String::from(", \"curve\": [0.25, 0, 0.75, 1]"),
                    CurveMode::Stepped => String::from(", \"curve\": \"stepped\""),
                };
                out.push_str(&format!(
                    "            {{ \"time\": {t}, \"angle\": {ang}{curve_part} }}"
                ));
                if ki + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str("          ]");

            // translate timeline if non-zero
            if has_translate {
                out.push_str(",\n          \"translate\": [\n");
                for (ki, k) in keys.iter().enumerate() {
                    let t = fmt_frame_time(k.frame, clip.fps);
                    let x = fmt_fp_px(k.dx_fp);
                    let y = fmt_fp_px(k.dy_fp);
                    let curve_part = match k.curve {
                        CurveMode::Linear => String::new(),
                        CurveMode::EaseInOut => String::from(", \"curve\": [0.25, 0, 0.75, 1]"),
                        CurveMode::Stepped => String::from(", \"curve\": \"stepped\""),
                    };
                    out.push_str(&format!(
                        "            {{ \"time\": {t}, \"x\": {x}, \"y\": {y}{curve_part} }}"
                    ));
                    if ki + 1 < keys.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str("          ]\n");
            } else {
                out.push('\n');
            }

            out.push_str("        }");
            if ti + 1 < active_tracks.len() {
                out.push(',');
            }
            out.push('\n');
        }

        out.push_str("      }\n");
        out.push_str("    }");
        if ci + 1 < clips.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  }\n");
    out.push_str("}\n");
    out
}

/// Pack all 3 skins' armor attachment sprites into a single RGBA `rig.png` texture atlas
/// and generate the matching LibGDX / Spine `.atlas` descriptor text.
pub fn export_texture_atlas(image_filename: &str) -> Option<(String, Vec<u8>)> {
    let mut atlas_img = RgbaImage::new(ATLAS_W, ATLAS_H, 0x0000_0000)?;
    let mut desc = String::with_capacity(4096);

    desc.push_str(&format!(
        "\n{image_filename}\nsize: {ATLAS_W},{ATLAS_H}\nformat: RGBA8888\nfilter: Linear,Linear\nrepeat: none\n"
    ));

    let pad = 2u32;
    let mut cur_x = pad;
    let mut cur_y = pad;
    let mut row_h = 0u32;

    for skin in SkinId::ALL {
        let prefix = skin.atlas_prefix();
        for kind in ATLAS_SLOT_KINDS {
            let sprite = render_atlas_region_sprite(kind, skin)?;
            let sw = sprite.width;
            let sh = sprite.height;

            if cur_x + sw + pad > ATLAS_W {
                cur_x = pad;
                cur_y += row_h + pad;
                row_h = 0;
            }
            if cur_y + sh + pad > ATLAS_H {
                break;
            }

            // Blit sprite into packed atlas sheet
            for sy in 0..sh {
                let src_off = (sy * sw) as usize;
                let dst_off = ((cur_y + sy) * ATLAS_W + cur_x) as usize;
                atlas_img.pixels[dst_off..dst_off + sw as usize]
                    .copy_from_slice(&sprite.pixels[src_off..src_off + sw as usize]);
            }

            desc.push_str(&format!(
                "{}/{}\n  rotate: false\n  xy: {}, {}\n  size: {}, {}\n  orig: {}, {}\n  offset: 0, 0\n  index: -1\n",
                prefix,
                kind.atlas_region(),
                cur_x,
                cur_y,
                sw,
                sh,
                sw,
                sh
            ));

            cur_x += sw + pad;
            if sh > row_h {
                row_h = sh;
            }
        }
    }

    let png_bytes = encode_png(&atlas_img);
    Some((desc, png_bytes))
}

/// Export all frames of the active clip as a looping Animated GIF89a (`anim.gif`).
pub fn export_animated_gif(
    bones: &[BoneDef],
    clip: &AnimClip,
    skin: SkinId,
    show_bones: bool,
    show_mesh: bool,
) -> Option<Vec<u8>> {
    let w = 280u32;
    let h = 260u32;
    let clip_rect = Rect::from_xywh(0, 0, w as i32, h as i32);
    let view = StageView {
        origin_x: (w / 2) as i32,
        ground_y: (h - 22) as i32,
        scale_pct: 90,
    };
    let delay_cs = ((100u32 + (clip.fps.max(1) as u32) / 2) / (clip.fps.max(1) as u32)).max(4) as u16;
    let mut frames: Vec<RgbaImage> = Vec::with_capacity(clip.frame_count as usize);

    for f in 0..clip.frame_count {
        let mut img = RgbaImage::new(w, h, RgbaImage::pack(14, 19, 32, 255))?;
        let (world, _) = evaluate_pose(bones, clip, f, &[], false);
        render_rig(
            &mut img,
            clip_rect,
            view,
            bones,
            &world,
            &[],
            skin,
            usize::MAX,
            usize::MAX,
            true,
            show_mesh,
            show_bones,
            false,
        );
        frames.push(img);
    }

    let refs: Vec<(&RgbaImage, u16)> = frames.iter().map(|img| (img, delay_cs)).collect();
    Some(encode_animated_gif(&refs, true))
}

/// Export all 16 frames of the active clip as a `4x4` RGBA PNG Spritesheet (`sheet.png`).
/// Returns `(sheet_w, sheet_h, png_bytes)`.
pub fn export_spritesheet_png(
    bones: &[BoneDef],
    clip: &AnimClip,
    skin: SkinId,
    show_bones: bool,
    show_mesh: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    let cols = 4u32;
    let rows = (clip.frame_count as u32).div_ceil(cols).max(1);
    let cell_w = 220u32;
    let cell_h = 220u32;
    let sheet_w = cols * cell_w;
    let sheet_h = rows * cell_h;

    let mut sheet = RgbaImage::new(sheet_w, sheet_h, RgbaImage::pack(14, 19, 32, 255))?;
    let mut cell = RgbaImage::new(cell_w, cell_h, RgbaImage::pack(14, 19, 32, 255))?;
    let cell_rect = Rect::from_xywh(0, 0, cell_w as i32, cell_h as i32);
    let view = StageView {
        origin_x: (cell_w / 2) as i32,
        ground_y: (cell_h - 18) as i32,
        scale_pct: 78,
    };

    for f in 0..clip.frame_count {
        let (world, _) = evaluate_pose(bones, clip, f, &[], false);
        render_rig(
            &mut cell,
            cell_rect,
            view,
            bones,
            &world,
            &[],
            skin,
            usize::MAX,
            usize::MAX,
            true,
            show_mesh,
            show_bones,
            false,
        );
        let col = (f as u32) % cols;
        let row = (f as u32) / cols;
        let dx0 = (col * cell_w) as usize;
        let dy0 = (row * cell_h) as usize;
        for y in 0..(cell_h as usize) {
            let src = &cell.pixels[y * cell_w as usize..(y + 1) * cell_w as usize];
            let dst = (dy0 + y) * sheet_w as usize + dx0;
            sheet.pixels[dst..dst + cell_w as usize].copy_from_slice(src);
        }
    }

    Some((sheet_w, sheet_h, encode_png(&sheet)))
}

/// Lightweight `.skel.json` bone transform loader (applies matching bone lengths, offsets,
/// rotations, and scales back onto the loaded rig for smooth Save/Load round-tripping).
pub fn apply_spine_skel_json(json: &str, bones: &mut [BoneDef]) -> Result<usize, String> {
    if !json.contains("\"skeleton\"") || !json.contains("\"bones\"") {
        return Err(String::from("Not a valid Spine .skel.json file"));
    }
    let Some(bones_pos) = json.find("\"bones\"") else {
        return Err(String::from("Missing bones section"));
    };
    let rest = &json[bones_pos..];
    let Some(arr_start) = rest.find('[') else {
        return Err(String::from("Malformed bones array"));
    };
    let Some(arr_end) = rest[arr_start..].find(']') else {
        return Err(String::from("Unterminated bones array"));
    };
    let section = &rest[arr_start + 1..arr_start + arr_end];

    let mut updated = 0usize;
    let mut cursor = 0usize;
    while let Some(obj_open) = section[cursor..].find('{') {
        let s = cursor + obj_open + 1;
        let Some(obj_close) = section[s..].find('}') else {
            break;
        };
        let obj = &section[s..s + obj_close];
        cursor = s + obj_close + 1;

        if let Some(name) = extract_json_str(obj, "name") {
            if let Some(b) = bones.iter_mut().find(|b| b.name == name) {
                if let Some(len) = extract_json_hundredths(obj, "length") {
                    b.length_px = (len / 100).clamp(0, 140);
                }
                if let Some(x) = extract_json_hundredths(obj, "x") {
                    b.x_fp = ((x as i64 * px_to_fp(1) as i64) / 100) as i32;
                }
                if let Some(y) = extract_json_hundredths(obj, "y") {
                    b.y_fp = ((y as i64 * px_to_fp(1) as i64) / 100) as i32;
                }
                if let Some(rot) = extract_json_hundredths(obj, "rotation") {
                    b.rot_cdeg = rot;
                }
                if let Some(sc) = extract_json_hundredths(obj, "scaleX") {
                    b.scale_pct = sc.clamp(50, 200);
                }
                updated += 1;
            }
        }
    }
    if updated == 0 {
        return Err(String::from("No matching rig bones found in .skel.json"));
    }
    Ok(updated)
}

fn extract_json_str<'a>(obj: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let after = &obj[pos + needle.len()..];
    let colon = after.find(':')?;
    let val = after[colon + 1..].trim_start();
    let stripped = val.strip_prefix('"')?;
    let end = stripped.find('"')?;
    Some(&stripped[..end])
}

/// Parse a JSON decimal number into scaled hundredths (`12.34` -> `1234`, `-5` -> `-500`).
fn extract_json_hundredths(obj: &str, key: &str) -> Option<i32> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let after = &obj[pos + needle.len()..];
    let colon = after.find(':')?;
    let mut s = after[colon + 1..].trim_start();
    let neg = if let Some(r) = s.strip_prefix('-') {
        s = r;
        true
    } else {
        false
    };
    let mut whole: i32 = 0;
    let mut frac: i32 = 0;
    let mut frac_digits = 0;
    let mut in_frac = false;
    let mut any_digit = false;
    for b in s.bytes() {
        if b.is_ascii_digit() {
            any_digit = true;
            let d = (b - b'0') as i32;
            if in_frac {
                if frac_digits == 0 {
                    frac += d * 10;
                } else if frac_digits == 1 {
                    frac += d;
                }
                frac_digits += 1;
            } else {
                whole = whole.saturating_mul(10).saturating_add(d);
            }
        } else if b == b'.' && !in_frac {
            in_frac = true;
        } else {
            break;
        }
    }
    if !any_digit {
        return None;
    }
    let val = whole.saturating_mul(100).saturating_add(frac);
    Some(if neg { -val } else { val })
}
