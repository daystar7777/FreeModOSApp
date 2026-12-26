//! VoxelCraft — Authentic Industry Format Codecs (100% pure-integer, `no_std + alloc`):
//! 1. **MagicaVoxel Binary `.vox` v150** (`VOX ` + `150` + `MAIN` + `SIZE` + `XYZI` + `RGBA`)
//! 2. **Wavefront `.obj` + `.mtl`** (exposed-face culled quads, deduplicated vertices, `vn`, `usemtl`)
//! 3. **Native `.voxel.json`** lossless project round-trip
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec, vec::Vec};
use core::fmt::Write as _;

use crate::model::{
    DEFAULT_PALETTE, Face, GRID_DIM, PALETTE_LEN, Pitch, Swatch, VoxelGrid, Zoom,
};
use crate::renderer::face_corners;

// ============================================================================
// 1. MagicaVoxel Binary `.vox` v150 Codec
// ============================================================================

const VOX_MAGIC: &[u8; 4] = b"VOX ";
const VOX_VERSION: u32 = 150;

fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], content: &[u8], children: &[u8]) {
    out.extend_from_slice(tag);
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(children.len() as u32).to_le_bytes());
    out.extend_from_slice(content);
    out.extend_from_slice(children);
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Encode the `16×16×16` voxel model & 16-color palette into an authentic MagicaVoxel `.vox` v150
/// binary file (`VOX ` + `150` + `MAIN` -> `SIZE`, `XYZI`, `RGBA`).
///
/// Maps VoxelCraft Y-up `(x, y, z)` to MagicaVoxel Z-up `(vx = x, vy = z, vz = y)` so files open
/// upright in MagicaVoxel, Blender, and Godot while round-tripping 100% losslessly.
pub fn encode_vox(grid: &VoxelGrid, palette: &[Swatch; PALETTE_LEN]) -> Vec<u8> {
    // SIZE chunk (12 bytes): x, y, z dimensions
    let mut size_content = Vec::with_capacity(12);
    size_content.extend_from_slice(&(GRID_DIM as u32).to_le_bytes());
    size_content.extend_from_slice(&(GRID_DIM as u32).to_le_bytes());
    size_content.extend_from_slice(&(GRID_DIM as u32).to_le_bytes());

    // XYZI chunk: num_voxels (u32) + N * [vx, vy, vz, color_index]
    let mut voxels: Vec<[u8; 4]> = Vec::new();
    for y in 0..GRID_DIM {
        for z in 0..GRID_DIM {
            for x in 0..GRID_DIM {
                let c = grid.cells[VoxelGrid::idx(x, y, z)];
                if c != 0 {
                    // MagicaVoxel is Z-up: (vx=x, vy=z, vz=y)
                    voxels.push([x as u8, z as u8, y as u8, c]);
                }
            }
        }
    }
    let mut xyzi_content = Vec::with_capacity(4 + voxels.len() * 4);
    xyzi_content.extend_from_slice(&(voxels.len() as u32).to_le_bytes());
    for v in &voxels {
        xyzi_content.extend_from_slice(v);
    }

    // RGBA chunk (1024 bytes = 256 * 4): index i corresponds to color_index (i + 1)
    let mut rgba_content = vec![0u8; 256 * 4];
    for (i, sw) in palette.iter().enumerate() {
        let base = i * 4;
        rgba_content[base] = sw.r;
        rgba_content[base + 1] = sw.g;
        rgba_content[base + 2] = sw.b;
        rgba_content[base + 3] = 255;
    }

    // Assemble children of MAIN
    let mut children = Vec::with_capacity(12 + 12 + 12 + xyzi_content.len() + 12 + 1024);
    push_chunk(&mut children, b"SIZE", &size_content, &[]);
    push_chunk(&mut children, b"XYZI", &xyzi_content, &[]);
    push_chunk(&mut children, b"RGBA", &rgba_content, &[]);

    let mut out = Vec::with_capacity(8 + 12 + children.len());
    out.extend_from_slice(VOX_MAGIC);
    out.extend_from_slice(&VOX_VERSION.to_le_bytes());
    push_chunk(&mut out, b"MAIN", &[], &children);
    out
}

pub struct DecodedVox {
    pub grid: VoxelGrid,
    pub palette: [Swatch; PALETTE_LEN],
    pub voxel_count: usize,
    pub src_dims: (u32, u32, u32),
}

/// Decode a MagicaVoxel `.vox` binary file (`v150+`) back into a `16×16×16` `VoxelGrid` and
/// 16-color palette. Tolerates extra scene-graph chunks (`PACK`, `nTRN`, `nGRP`, `nSHP`, `MATL`).
pub fn decode_vox(data: &[u8]) -> Result<DecodedVox, String> {
    if data.len() < 20 || &data[0..4] != VOX_MAGIC {
        return Err(String::from("Invalid .vox header (expected 'VOX ')"));
    }
    let version = read_u32_le(data, 4).ok_or_else(|| String::from("Truncated .vox version"))?;
    if version < 150 {
        return Err(format!("Unsupported .vox version {version}"));
    }
    if &data[8..12] != b"MAIN" {
        return Err(String::from("Missing MAIN chunk in .vox"));
    }
    let main_content = read_u32_le(data, 12).ok_or_else(|| String::from("Truncated MAIN"))? as usize;
    let main_children = read_u32_le(data, 16).ok_or_else(|| String::from("Truncated MAIN"))? as usize;
    let start = 20usize.saturating_add(main_content);
    let end = start.saturating_add(main_children).min(data.len());
    if start > data.len() {
        return Err(String::from("Corrupt MAIN chunk bounds"));
    }

    let mut grid = VoxelGrid::new_empty();
    let mut palette = DEFAULT_PALETTE;
    let mut src_dims = (GRID_DIM as u32, GRID_DIM as u32, GRID_DIM as u32);
    let mut saw_xyzi = false;

    let mut pos = start;
    while pos + 12 <= end {
        let tag = &data[pos..pos + 4];
        let c_len = read_u32_le(data, pos + 4).unwrap_or(0) as usize;
        let ch_len = read_u32_le(data, pos + 8).unwrap_or(0) as usize;
        let c_start = pos + 12;
        let c_end = c_start.saturating_add(c_len);
        let next_pos = c_end.saturating_add(ch_len);
        if c_end > end || next_pos > end {
            break;
        }
        let content = &data[c_start..c_end];

        match tag {
            b"SIZE" if content.len() >= 12 => {
                let sx = read_u32_le(content, 0).unwrap_or(16);
                let sy = read_u32_le(content, 4).unwrap_or(16);
                let sz = read_u32_le(content, 8).unwrap_or(16);
                src_dims = (sx, sy, sz);
            }
            b"XYZI" if content.len() >= 4 && !saw_xyzi => {
                saw_xyzi = true;
                let n = read_u32_le(content, 0).unwrap_or(0) as usize;
                let max_n = (content.len() - 4) / 4;
                let count = n.min(max_n);
                for i in 0..count {
                    let off = 4 + i * 4;
                    let vx = content[off] as i32;
                    let vy = content[off + 1] as i32;
                    let vz = content[off + 2] as i32;
                    let ci = content[off + 3];
                    if ci == 0 {
                        continue;
                    }
                    // Inverse of Z-up export mapping: (x=vx, y=vz, z=vy)
                    if VoxelGrid::in_bounds(vx, vz, vy) {
                        let mapped_c = if (ci as usize) <= PALETTE_LEN {
                            ci
                        } else {
                            ((ci - 1) % (PALETTE_LEN as u8)) + 1
                        };
                        grid.set(vx, vz, vy, mapped_c);
                    }
                }
            }
            b"RGBA" if content.len() >= PALETTE_LEN * 4 => {
                for i in 0..PALETTE_LEN {
                    let off = i * 4;
                    palette[i].r = content[off];
                    palette[i].g = content[off + 1];
                    palette[i].b = content[off + 2];
                }
            }
            _ => {}
        }

        if next_pos <= pos {
            break;
        }
        pos = next_pos;
    }

    if !saw_xyzi {
        return Err(String::from("No XYZI voxel chunk found in .vox"));
    }

    let voxel_count = grid.voxel_count();
    Ok(DecodedVox {
        grid,
        palette,
        voxel_count,
        src_dims,
    })
}

// ============================================================================
// 2. Wavefront `.obj` + `.mtl` Exporter (Exposed-Face Culled, Zero Floats!)
// ============================================================================

/// Format a `0..=255` channel value as a normalized decimal `0.000`..`1.000` using pure integers.
fn fmt_norm_u8(v: u8) -> String {
    let milli = ((v as u32) * 1000 + 127) / 255;
    let whole = milli / 1000;
    let frac = milli % 1000;
    format!("{whole}.{frac:03}")
}

pub struct ObjExport {
    pub obj_text: String,
    pub mtl_text: String,
    pub vertex_count: usize,
    pub quad_count: usize,
}

/// Export the `16×16×16` voxel model to exposed-face-culled Wavefront `.obj` + `.mtl` ready for
/// Blender, Godot, and Unity. Strictly zero floating-point arithmetic.
pub fn export_obj_mtl(
    grid: &VoxelGrid,
    palette: &[Swatch; PALETTE_LEN],
    mtl_filename: &str,
) -> ObjExport {
    // 1. Build Wavefront `.mtl` material library (`mat_1`..`mat_16`)
    let mut mtl = String::with_capacity(2048);
    let _ = writeln!(mtl, "# VoxelCraft Wavefront MTL Material Library");
    for (i, sw) in palette.iter().enumerate() {
        let idx = i + 1;
        let kr = fmt_norm_u8(sw.r);
        let kg = fmt_norm_u8(sw.g);
        let kb = fmt_norm_u8(sw.b);
        let _ = writeln!(mtl, "\nnewmtl mat_{idx}");
        let _ = writeln!(mtl, "# {}", sw.name);
        let _ = writeln!(mtl, "Ka 0.150 0.150 0.150");
        let _ = writeln!(mtl, "Kd {kr} {kg} {kb}");
        let _ = writeln!(mtl, "Ks 0.080 0.080 0.080");
        let _ = writeln!(mtl, "Ns 32");
        let _ = writeln!(mtl, "d 1.000");
        let _ = writeln!(mtl, "illum 2");
    }

    // 2. Collect exposed quads grouped by palette material (`1..=16`) with vertex deduplication
    const CORNERS_PER_AXIS: usize = GRID_DIM + 1; // 17
    let mut vert_map = vec![0u32; CORNERS_PER_AXIS * CORNERS_PER_AXIS * CORNERS_PER_AXIS];
    let mut vertices: Vec<(i32, i32, i32)> = Vec::new();
    let mut faces_by_mat: Vec<Vec<([u32; 4], usize)>> = vec![Vec::new(); PALETTE_LEN];

    let mut get_or_add_vert = |vx: i32, vy: i32, vz: i32| -> u32 {
        let key = (vy as usize) * (CORNERS_PER_AXIS * CORNERS_PER_AXIS)
            + (vz as usize) * CORNERS_PER_AXIS
            + (vx as usize);
        let existing = vert_map[key];
        if existing != 0 {
            return existing;
        }
        vertices.push((vx, vy, vz));
        let new_id = vertices.len() as u32; // 1-based OBJ index
        vert_map[key] = new_id;
        new_id
    };

    let mut quad_count = 0usize;
    for y in 0..GRID_DIM as i32 {
        for z in 0..GRID_DIM as i32 {
            for x in 0..GRID_DIM as i32 {
                let col = grid.get(x, y, z);
                if col == 0 {
                    continue;
                }
                let mat_slot = ((col - 1) as usize) % PALETTE_LEN;
                for face in Face::ALL {
                    let (nx, ny, nz) = face.normal();
                    if grid.is_solid(x + nx, y + ny, z + nz) {
                        continue;
                    }
                    let c = face_corners(x, y, z, face);
                    let v0 = get_or_add_vert(c[0].0, c[0].1, c[0].2);
                    let v1 = get_or_add_vert(c[1].0, c[1].1, c[1].2);
                    let v2 = get_or_add_vert(c[2].0, c[2].1, c[2].2);
                    let v3 = get_or_add_vert(c[3].0, c[3].1, c[3].2);
                    faces_by_mat[mat_slot].push(([v0, v1, v2, v3], face.obj_normal_idx()));
                    quad_count += 1;
                }
            }
        }
    }

    // 3. Emit `.obj` text
    let mut obj = String::with_capacity(vertices.len() * 14 + quad_count * 28 + 256);
    let _ = writeln!(obj, "# VoxelCraft Wavefront OBJ Export (Exposed-Face Culled)");
    let _ = writeln!(obj, "mtllib {mtl_filename}");
    let _ = writeln!(obj, "o VoxelCraftModel");
    for &(vx, vy, vz) in &vertices {
        let _ = writeln!(obj, "v {vx} {vy} {vz}");
    }
    // 6 exact unit normals matching `Face::obj_normal_idx()` (1..=6)
    let _ = writeln!(obj, "vn 1 0 0");
    let _ = writeln!(obj, "vn -1 0 0");
    let _ = writeln!(obj, "vn 0 1 0");
    let _ = writeln!(obj, "vn 0 -1 0");
    let _ = writeln!(obj, "vn 0 0 1");
    let _ = writeln!(obj, "vn 0 0 -1");

    for (mat_i, quads) in faces_by_mat.iter().enumerate() {
        if quads.is_empty() {
            continue;
        }
        let _ = writeln!(obj, "usemtl mat_{}", mat_i + 1);
        for &(vs, vn) in quads {
            let _ = writeln!(
                obj,
                "f {}//{} {}//{} {}//{} {}//{}",
                vs[0], vn, vs[1], vn, vs[2], vn, vs[3], vn
            );
        }
    }

    ObjExport {
        obj_text: obj,
        mtl_text: mtl,
        vertex_count: vertices.len(),
        quad_count,
    }
}

// ============================================================================
// 3. Native `.voxel.json` Lossless Project Serializer & Parser
// ============================================================================

#[derive(Debug, Clone)]
pub struct VoxelProjectJson {
    pub grid: VoxelGrid,
    pub palette: [Swatch; PALETTE_LEN],
    pub yaw_idx: u8,
    pub pitch: Pitch,
    pub zoom: Zoom,
    pub y_slice: u8,
    pub sym_x: bool,
    pub sym_z: bool,
    pub show_grid: bool,
    pub show_slice_guide: bool,
    pub ao_shading: bool,
}

pub fn encode_project_json(proj: &VoxelProjectJson) -> String {
    let mut s = String::with_capacity(4096);
    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"format\": \"voxelcraft-v1\",");
    let _ = writeln!(s, "  \"dim\": {GRID_DIM},");
    let _ = writeln!(s, "  \"yaw\": {},", proj.yaw_idx & 7);
    let _ = writeln!(s, "  \"pitch\": {},", proj.pitch.as_u8());
    let _ = writeln!(s, "  \"zoom\": {},", proj.zoom.as_u8());
    let _ = writeln!(s, "  \"y_slice\": {},", proj.y_slice);
    let _ = writeln!(s, "  \"sym_x\": {},", if proj.sym_x { "true" } else { "false" });
    let _ = writeln!(s, "  \"sym_z\": {},", if proj.sym_z { "true" } else { "false" });
    let _ = writeln!(s, "  \"grid\": {},", if proj.show_grid { "true" } else { "false" });
    let _ = writeln!(
        s,
        "  \"slice_guide\": {},",
        if proj.show_slice_guide { "true" } else { "false" }
    );
    let _ = writeln!(s, "  \"ao\": {},", if proj.ao_shading { "true" } else { "false" });

    let _ = write!(s, "  \"palette\": [");
    for (i, sw) in proj.palette.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "\"#{:02X}{:02X}{:02X}\"", sw.r, sw.g, sw.b);
    }
    let _ = writeln!(s, "],");

    let _ = write!(s, "  \"voxels\": [");
    let mut first = true;
    for y in 0..GRID_DIM {
        for z in 0..GRID_DIM {
            for x in 0..GRID_DIM {
                let c = proj.grid.cells[VoxelGrid::idx(x, y, z)];
                if c != 0 {
                    if !first {
                        s.push(',');
                    }
                    first = false;
                    let _ = write!(s, "[{x},{y},{z},{c}]");
                }
            }
        }
    }
    let _ = writeln!(s, "]");
    let _ = writeln!(s, "}}");
    s
}

fn find_json_field<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let idx = src.find(&needle)?;
    let rest = &src[idx + needle.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn parse_u32_prefix(s: &str) -> Option<u32> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    s[..i].parse::<u32>().ok()
}

fn parse_bool_prefix(s: &str) -> Option<bool> {
    if s.starts_with("true") {
        Some(true)
    } else if s.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn decode_project_json(src: &str) -> Result<VoxelProjectJson, String> {
    if !src.contains("\"voxels\"") {
        return Err(String::from("Invalid .voxel.json (missing voxels)"));
    }
    let yaw_idx = find_json_field(src, "yaw")
        .and_then(parse_u32_prefix)
        .unwrap_or(1) as u8
        & 7;
    let pitch = Pitch::from_u8(
        find_json_field(src, "pitch")
            .and_then(parse_u32_prefix)
            .unwrap_or(1) as u8,
    );
    let zoom = Zoom::from_u8(
        find_json_field(src, "zoom")
            .and_then(parse_u32_prefix)
            .unwrap_or(1) as u8,
    );
    let y_slice = (find_json_field(src, "y_slice")
        .and_then(parse_u32_prefix)
        .unwrap_or(4) as u8)
        .min((GRID_DIM - 1) as u8);
    let sym_x = find_json_field(src, "sym_x")
        .and_then(parse_bool_prefix)
        .unwrap_or(false);
    let sym_z = find_json_field(src, "sym_z")
        .and_then(parse_bool_prefix)
        .unwrap_or(false);
    let show_grid = find_json_field(src, "grid")
        .and_then(parse_bool_prefix)
        .unwrap_or(true);
    let show_slice_guide = find_json_field(src, "slice_guide")
        .and_then(parse_bool_prefix)
        .unwrap_or(true);
    let ao_shading = find_json_field(src, "ao")
        .and_then(parse_bool_prefix)
        .unwrap_or(true);

    let mut palette = DEFAULT_PALETTE;
    if let Some(pal_rest) = find_json_field(src, "palette") {
        if let (Some(lb), Some(rb)) = (pal_rest.find('['), pal_rest.find(']')) {
            if rb > lb {
                let inner = &pal_rest[lb + 1..rb];
                for (i, tok) in inner.split(',').enumerate() {
                    if i >= PALETTE_LEN {
                        break;
                    }
                    let clean = tok.trim().trim_matches('"');
                    if let Some((r, g, b)) = parse_hex_rgb(clean) {
                        palette[i].r = r;
                        palette[i].g = g;
                        palette[i].b = b;
                    }
                }
            }
        }
    }

    let mut grid = VoxelGrid::new_empty();
    let vox_rest = find_json_field(src, "voxels")
        .ok_or_else(|| String::from("Missing voxels array"))?;
    let lb = vox_rest
        .find('[')
        .ok_or_else(|| String::from("Malformed voxels array"))?;
    // Scan nested `[x,y,z,c]` tuples cleanly without recursion
    let bytes = vox_rest.as_bytes();
    let mut i = lb + 1;
    while i < bytes.len() {
        match bytes[i] {
            b']' => break,
            b'[' => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != b']' {
                    j += 1;
                }
                if j >= bytes.len() {
                    break;
                }
                let tuple = &vox_rest[i + 1..j];
                let mut nums = [0i32; 4];
                let mut n_idx = 0;
                for part in tuple.split(',') {
                    if n_idx < 4 {
                        if let Ok(v) = part.trim().parse::<i32>() {
                            nums[n_idx] = v;
                            n_idx += 1;
                        }
                    }
                }
                if n_idx == 4 && nums[3] > 0 {
                    grid.set(nums[0], nums[1], nums[2], nums[3] as u8);
                }
                i = j + 1;
            }
            _ => i += 1,
        }
    }

    Ok(VoxelProjectJson {
        grid,
        palette,
        yaw_idx,
        pitch,
        zoom,
        y_slice,
        sym_x,
        sym_z,
        show_grid,
        show_slice_guide,
        ao_shading,
    })
}
