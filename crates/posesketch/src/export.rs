//! PoseSketch — Industry Format Interop:
//! 1. Studio Pose Reference PNG (`/home/pose_ref.png`) via `studio_io::encode_png`
//! 2. Clean Vector Line-Art SVG (`/home/pose_guide.svg`) with projected skeleton,
//!    tapered limb contours, head oval + Loomis face cross, and 7.5-head proportion lines
//! 3. `.pose.json` full pose + camera + key light + display settings round-trip (pure integer)

use alloc::{format, string::String, vec::Vec};
use studio_io::{encode_png, RgbaImage};

use crate::math3d::{isqrt64, CameraBasis, CameraState, LightState, Vec3, Q12};
use crate::render3d::DisplayMode;
use crate::skeleton::{
    EvaluatedPose, JointAngles, PoseData, JOINT_COUNT, JOINT_SPECS, J_CHEST, J_HEAD, J_L_ANKLE,
    J_L_ELBOW, J_L_HIP, J_L_KNEE, J_L_SHOULDER, J_L_WRIST, J_NECK, J_R_ANKLE, J_R_ELBOW,
    J_R_HIP, J_R_KNEE, J_R_SHOULDER, J_R_WRIST, SKELETON_BONES,
};

/// Encode a studio reference PNG from an `RgbaImage` (uses heap-safe `studio_io::encode_png`).
pub fn export_pose_png(img: &RgbaImage) -> Vec<u8> {
    encode_png(img)
}

/// Compute tapered 2D outer contour quad polygon `(p0, p1, p2, p3)` for a projected limb capsule.
fn projected_limb_contour(
    cam: &CameraBasis,
    a: Vec3,
    b: Vec3,
    ra_world: i32,
    rb_world: i32,
) -> Option<[(i32, i32); 4]> {
    let pa = cam.project(a)?;
    let pb = cam.project(b)?;
    let dx = (pb.sx - pa.sx) as i64;
    let dy = (pb.sy - pa.sy) as i64;
    let len = isqrt64((dx * dx + dy * dy) as u64) as i64;
    if len < 2 {
        return None;
    }
    // Perpendicular unit normal in screen space (scaled by Q12)
    let nx = (-dy << 12) / len;
    let ny = (dx << 12) / len;
    let ra = pa.radius_px(ra_world) as i64;
    let rb = pb.radius_px(rb_world) as i64;

    let a_l = (pa.sx + ((nx * ra) >> 12) as i32, pa.sy + ((ny * ra) >> 12) as i32);
    let b_l = (pb.sx + ((nx * rb) >> 12) as i32, pb.sy + ((ny * rb) >> 12) as i32);
    let b_r = (pb.sx - ((nx * rb) >> 12) as i32, pb.sy - ((ny * rb) >> 12) as i32);
    let a_r = (pa.sx - ((nx * ra) >> 12) as i32, pa.sy - ((ny * ra) >> 12) as i32);
    Some([a_l, b_l, b_r, a_r])
}

/// Export a clean vector line-art SVG (`/home/pose_guide.svg`) ready for VectorStudio / Illustrator / Inkscape.
pub fn export_pose_svg(
    pose: &EvaluatedPose,
    cam: &CameraBasis,
    vp_w: i32,
    vp_h: i32,
    pose_name: &str,
    mode: DisplayMode,
    grid_visible: bool,
) -> String {
    let mut svg = String::with_capacity(8192);
    svg.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\">\n",
        vp_w, vp_h, vp_w, vp_h
    ));
    svg.push_str(&format!(
        "  <title>PoseSketch Guide — {} ({})</title>\n",
        escape_svg(pose_name),
        mode.name()
    ));

    // Subtle light artboard background for clean tracing
    svg.push_str("  <g id=\"background\">\n");
    svg.push_str(&format!(
        "    <rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"#F8FAFC\"/>\n",
        vp_w, vp_h
    ));
    svg.push_str("  </g>\n");

    // 1. 7.5-Head Anatomy Proportion Lines
    svg.push_str("  <g id=\"proportions\" stroke=\"#0EA5E9\" stroke-opacity=\"0.45\" stroke-width=\"1\" stroke-dasharray=\"6 4\" fill=\"#0369A1\" font-family=\"sans-serif\" font-size=\"10\">\n");
    const HEAD_MARKS: [(i32, &str); 9] = [
        (0, "0.0H Ground"),
        (10, "1.0H Shin"),
        (20, "2.0H Knee"),
        (30, "3.0H Thigh"),
        (40, "4.0H Pelvis"),
        (50, "5.0H Waist"),
        (60, "6.0H Chest"),
        (65, "6.5H Chin"),
        (75, "7.5H Crown"),
    ];
    for &(tenths, lbl) in &HEAD_MARKS {
        let wy = (tenths * Q12) / 10;
        if let Some(pr) = cam.project(Vec3::new(0, wy, 0)) {
            if pr.sy >= 8 && pr.sy <= vp_h - 8 {
                svg.push_str(&format!(
                    "    <line x1=\"62\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>\n",
                    pr.sy,
                    vp_w - 12,
                    pr.sy
                ));
                svg.push_str(&format!(
                    "    <text x=\"6\" y=\"{}\" stroke=\"none\">{}</text>\n",
                    pr.sy + 3,
                    lbl
                ));
            }
        }
    }
    if let (Some(bot), Some(top)) = (
        cam.project(Vec3::new(0, 0, 0)),
        cam.project(Vec3::new(0, (78 * Q12) / 10, 0)),
    ) {
        svg.push_str(&format!(
            "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#D97706\" stroke-opacity=\"0.45\"/>\n",
            bot.sx, bot.sy, top.sx, top.sy
        ));
    }
    svg.push_str("  </g>\n");

    // 2. Perspective Studio Floor Grid
    if grid_visible {
        svg.push_str("  <g id=\"floor-grid\" stroke=\"#CBD5E1\" stroke-width=\"1\" fill=\"none\">\n");
        let half = 4;
        let ext = half * Q12;
        for i in -half..=half {
            let c = i * Q12;
            if let (Some(p0), Some(p1)) = (
                cam.project(Vec3::new(c, 0, -ext)),
                cam.project(Vec3::new(c, 0, ext)),
            ) {
                svg.push_str(&format!(
                    "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>\n",
                    p0.sx, p0.sy, p1.sx, p1.sy
                ));
            }
            if let (Some(p0), Some(p1)) = (
                cam.project(Vec3::new(-ext, 0, c)),
                cam.project(Vec3::new(ext, 0, c)),
            ) {
                svg.push_str(&format!(
                    "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>\n",
                    p0.sx, p0.sy, p1.sx, p1.sy
                ));
            }
        }
        svg.push_str("  </g>\n");
    }

    // 3. Sculpted Limb Contours, Torso Trapezoid, Pelvis & Head Oval
    let p = &pose.pos;
    svg.push_str("  <g id=\"limb-contours\" stroke=\"#1E293B\" stroke-width=\"2\" stroke-linejoin=\"round\" stroke-linecap=\"round\" fill=\"#E2E8F0\" fill-opacity=\"0.38\">\n");

    // Torso ribcage quad
    if let (Some(ls), Some(rs), Some(rh), Some(lh)) = (
        cam.project(p[J_L_SHOULDER]),
        cam.project(p[J_R_SHOULDER]),
        cam.project(p[J_R_HIP]),
        cam.project(p[J_L_HIP]),
    ) {
        svg.push_str(&format!(
            "    <polygon points=\"{},{} {},{} {},{} {},{}\"/>\n",
            ls.sx, ls.sy, rs.sx, rs.sy, rh.sx, rh.sy, lh.sx, lh.sy
        ));
    }

    // Tapered limb contour polygons
    let limbs: [(Vec3, Vec3, i32, i32); 13] = [
        (p[J_CHEST], p[J_NECK], 680, 580),
        (p[J_L_SHOULDER], p[J_L_ELBOW], 780, 580),
        (p[J_L_ELBOW], p[J_L_WRIST], 600, 400),
        (p[J_L_WRIST], pose.l_hand_tip, 420, 290),
        (p[J_R_SHOULDER], p[J_R_ELBOW], 780, 580),
        (p[J_R_ELBOW], p[J_R_WRIST], 600, 400),
        (p[J_R_WRIST], pose.r_hand_tip, 420, 290),
        (p[J_L_HIP], p[J_L_KNEE], 1080, 720),
        (p[J_L_KNEE], p[J_L_ANKLE], 780, 480),
        (pose.l_heel, pose.l_toe, 480, 360),
        (p[J_R_HIP], p[J_R_KNEE], 1080, 720),
        (p[J_R_KNEE], p[J_R_ANKLE], 780, 480),
        (pose.r_heel, pose.r_toe, 480, 360),
    ];
    for &(a, b, ra, rb) in &limbs {
        if let Some(q) = projected_limb_contour(cam, a, b, ra, rb) {
            svg.push_str(&format!(
                "    <polygon points=\"{},{} {},{} {},{} {},{}\"/>\n",
                q[0].0, q[0].1, q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1
            ));
        }
    }

    // Head oval + Loomis cross-lines
    if let Some(ph) = cam.project(p[J_HEAD]) {
        let rx = ph.radius_px(1420);
        let ry = ph.radius_px(1880);
        svg.push_str(&format!(
            "    <ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"/>\n",
            ph.sx, ph.sy, rx, ry
        ));
    }
    let hr = pose.rot[J_HEAD];
    let brow_l = p[J_HEAD].add(hr.mul_vec(Vec3::new(1150, 120, 1220)));
    let brow_r = p[J_HEAD].add(hr.mul_vec(Vec3::new(-1150, 120, 1220)));
    if let (Some(bl), Some(br)) = (cam.project(brow_l), cam.project(brow_r)) {
        svg.push_str(&format!(
            "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#0284C7\" stroke-width=\"1\"/>\n",
            bl.sx, bl.sy, br.sx, br.sy
        ));
    }
    if let (Some(cr), Some(ch)) = (cam.project(pose.head_crown), cam.project(pose.head_chin)) {
        svg.push_str(&format!(
            "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#0284C7\" stroke-width=\"1\"/>\n",
            cr.sx, cr.sy, ch.sx, ch.sy
        ));
    }
    svg.push_str("  </g>\n");

    // 4. Clean Projected Centerline Skeleton & Joint Markers
    svg.push_str("  <g id=\"skeleton\" stroke=\"#2563EB\" stroke-width=\"1.5\" stroke-linecap=\"round\" fill=\"#FFFFFF\">\n");
    for &(a, b) in &SKELETON_BONES {
        if let (Some(pa), Some(pb)) = (cam.project(p[a]), cam.project(p[b])) {
            svg.push_str(&format!(
                "    <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>\n",
                pa.sx, pa.sy, pb.sx, pb.sy
            ));
        }
    }
    for (idx, &wp) in p.iter().enumerate() {
        if let Some(pr) = cam.project(wp) {
            svg.push_str(&format!(
                "    <circle cx=\"{}\" cy=\"{}\" r=\"3\"><title>{}</title></circle>\n",
                pr.sx,
                pr.sy,
                escape_svg(JOINT_SPECS[idx].name)
            ));
        }
    }
    svg.push_str("  </g>\n");
    svg.push_str("</svg>\n");
    svg
}

fn escape_svg(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Complete `.pose.json` payload for lossless save/load round-trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseFileData {
    pub pose_name: String,
    pub pose: PoseData,
    pub camera: CameraState,
    pub light: LightState,
    pub display_mode: DisplayMode,
    pub grid_visible: bool,
    pub show_handles: bool,
}

fn escape_json_str(s: &str) -> String {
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

/// Serialize complete PoseSketch scene to `.pose.json`.
pub fn serialize_pose_json(data: &PoseFileData) -> String {
    let mut out = String::with_capacity(1400);
    out.push_str("{\n");
    out.push_str("  \"format\": \"posesketch-v1\",\n");
    out.push_str(&format!("  \"pose_name\": \"{}\",\n", escape_json_str(&data.pose_name)));
    out.push_str(&format!("  \"air_lift\": {},\n", data.pose.air_lift));
    out.push_str(&format!(
        "  \"camera\": {{\"yaw\": {}, \"pitch\": {}, \"zoom\": {}, \"target_y\": {}}},\n",
        data.camera.yaw_deg, data.camera.pitch_deg, data.camera.zoom_pct, data.camera.target_y
    ));
    out.push_str(&format!(
        "  \"light\": {{\"azimuth\": {}, \"elevation\": {}}},\n",
        data.light.azimuth_deg, data.light.elevation_deg
    ));
    out.push_str(&format!("  \"display_mode\": \"{}\",\n", data.display_mode.short_label()));
    out.push_str(&format!("  \"grid_visible\": {},\n", data.grid_visible));
    out.push_str(&format!("  \"show_handles\": {},\n", data.show_handles));
    out.push_str("  \"joints\": [\n");
    for i in 0..JOINT_COUNT {
        let a = data.pose.angles[i];
        let comma = if i + 1 < JOINT_COUNT { "," } else { "" };
        out.push_str(&format!(
            "    {{\"name\": \"{}\", \"pitch\": {}, \"yaw\": {}, \"roll\": {}}}{}\n",
            JOINT_SPECS[i].name, a.pitch, a.yaw, a.roll, comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Lightweight pure-integer `.pose.json` parser (no_std, zero external crates).
pub fn parse_pose_json(text: &str) -> Result<PoseFileData, String> {
    if !text.contains("\"posesketch-v1\"") && !text.contains("\"joints\"") {
        return Err(String::from("Invalid .pose.json header"));
    }

    let pose_name = extract_json_string(text, "pose_name").unwrap_or_else(|| String::from("Custom"));
    let air_lift = extract_json_i32(text, "air_lift").unwrap_or(0).clamp(-4096, 16384);

    let mut camera = CameraState::HERO_34;
    if let Some(cam_block) = extract_json_object(text, "camera") {
        if let Some(v) = extract_json_i32(cam_block, "yaw") {
            camera.yaw_deg = v;
        }
        if let Some(v) = extract_json_i32(cam_block, "pitch") {
            camera.pitch_deg = v;
        }
        if let Some(v) = extract_json_i32(cam_block, "zoom") {
            camera.zoom_pct = v;
        }
        if let Some(v) = extract_json_i32(cam_block, "target_y") {
            camera.target_y = v.clamp(4096, 28672);
        }
        camera.clamp();
    }

    let mut light = LightState::REMBRANDT;
    if let Some(l_block) = extract_json_object(text, "light") {
        if let Some(v) = extract_json_i32(l_block, "azimuth") {
            light.azimuth_deg = v;
        }
        if let Some(v) = extract_json_i32(l_block, "elevation") {
            light.elevation_deg = v;
        }
        light.clamp();
    }

    let display_mode = extract_json_string(text, "display_mode")
        .and_then(|s| DisplayMode::from_key(&s))
        .unwrap_or(DisplayMode::ShadedClay);
    let grid_visible = extract_json_bool(text, "grid_visible").unwrap_or(true);
    let show_handles = extract_json_bool(text, "show_handles").unwrap_or(true);

    let joints_arr = extract_json_array(text, "joints")
        .ok_or_else(|| String::from("Missing joints array in .pose.json"))?;

    let mut angles = [JointAngles::ZERO; JOINT_COUNT];
    let mut parsed_count = 0usize;
    let bytes = joints_arr.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i;
            let mut depth = 0i32;
            let mut in_str = false;
            let mut esc = false;
            while i < bytes.len() {
                let b = bytes[i];
                if in_str {
                    if esc {
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else if b == b'"' {
                    in_str = true;
                } else if b == b'{' {
                    depth += 1;
                } else if b == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        let obj = &joints_arr[start..=i];
                        let pitch = extract_json_i32(obj, "pitch").unwrap_or(0) as i16;
                        let yaw = extract_json_i32(obj, "yaw").unwrap_or(0) as i16;
                        let roll = extract_json_i32(obj, "roll").unwrap_or(0) as i16;
                        let ja = JointAngles::new(pitch, yaw, roll).clamped();
                        // Match by joint name if present, otherwise by positional index
                        let target_idx = extract_json_string(obj, "name")
                            .and_then(|nm| {
                                JOINT_SPECS.iter().position(|sp| sp.name.eq_ignore_ascii_case(&nm))
                            })
                            .or(if parsed_count < JOINT_COUNT {
                                Some(parsed_count)
                            } else {
                                None
                            });
                        if let Some(idx) = target_idx {
                            angles[idx] = ja;
                            parsed_count += 1;
                        }
                        break;
                    }
                }
                i += 1;
            }
        }
        i += 1;
    }

    if parsed_count == 0 {
        return Err(String::from("No valid joints found in .pose.json"));
    }

    Ok(PoseFileData {
        pose_name,
        pose: PoseData { angles, air_lift },
        camera,
        light,
        display_mode,
        grid_visible,
        show_handles,
    })
}

fn find_key_value_start<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{}\"", key);
    let mut offset = 0usize;
    while let Some(pos) = text[offset..].find(&needle) {
        let after = &text[offset + pos + needle.len()..];
        let trimmed = after.trim_start();
        if let Some(rest) = trimmed.strip_prefix(':') {
            return Some(rest.trim_start());
        }
        offset += pos + needle.len();
    }
    None
}

fn extract_json_string(text: &str, key: &str) -> Option<String> {
    let rest = find_key_value_start(text, key)?;
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    other => out.push(other),
                }
            }
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_json_i32(text: &str, key: &str) -> Option<i32> {
    let rest = find_key_value_start(text, key)?;
    let bytes = rest.as_bytes();
    let mut end = 0usize;
    if end < bytes.len() && (bytes[end] == b'-' || bytes[end] == b'+') {
        end += 1;
    }
    let digits_start = end;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == digits_start {
        return None;
    }
    rest[..end].parse::<i32>().ok()
}

fn extract_json_bool(text: &str, key: &str) -> Option<bool> {
    let rest = find_key_value_start(text, key)?;
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_delimited<'a>(text: &'a str, key: &str, open: u8, close: u8) -> Option<&'a str> {
    let rest = find_key_value_start(text, key)?;
    let bytes = rest.as_bytes();
    if bytes.first().copied() != Some(open) {
        return None;
    }
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(&rest[..=i]);
            }
        }
    }
    None
}

fn extract_json_object<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    extract_json_delimited(text, key, b'{', b'}')
}

fn extract_json_array<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    extract_json_delimited(text, key, b'[', b']')
}
