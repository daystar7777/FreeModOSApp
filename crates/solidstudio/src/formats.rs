//! Industry-standard 3D CAD file codecs (`no_std + alloc`, 100% heap-allocated):
//! - **Binary STL** (`.stl`) writer & reader (3D printing ready, exact normals & manifold triangles)
//! - **ASCII STL** (`.stl`) writer & reader
//! - **Wavefront OBJ** (`.obj`) writer & reader (`o`, `v`, `vn`, `f` with quad/n-gon fan triangulation)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::math3d::{abs_f32, Vec3};
use crate::model::{PartMesh, Tri, EDGE_ALL};

const MAX_IMPORT_TRIS: usize = 65_536;

/// Format an `f32` cleanly with 5 decimal places without scientific notation or NaN.
fn fmt_f32(v: f32) -> String {
    if !v.is_finite() {
        return String::from("0.00000");
    }
    let neg = v < 0.0;
    let a = abs_f32(v);
    let scaled = (a * 100_000.0 + 0.5) as u64;
    let whole = scaled / 100_000;
    let frac = scaled % 100_000;
    if neg && scaled > 0 {
        format!("-{}.{:05}", whole, frac)
    } else {
        format!("{}.{:05}", whole, frac)
    }
}

fn sanitize_ident(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else if ch == ' ' || ch == '+' {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from("SolidPart")
    } else {
        out
    }
}

// ============================================================================
// Binary STL Writer & Reader
// ============================================================================

/// Encode evaluated meshes into standard 80-byte-header Binary STL (little-endian).
/// Header intentionally does NOT begin with `"solid "` per STL specification best practice.
pub fn write_stl_binary(meshes: &[PartMesh]) -> Vec<u8> {
    let total_tris: usize = meshes.iter().map(|m| m.tris.len()).sum();
    let mut out = Vec::with_capacity(84 + total_tris * 50);

    let mut header = [0u8; 80];
    let banner = b"SolidStudio Pro Binary STL - FreeModOS Native CAD (units: mm)";
    header[..banner.len()].copy_from_slice(banner);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(total_tris as u32).to_le_bytes());

    for mesh in meshes {
        for tri in &mesh.tris {
            for c in [tri.n.x, tri.n.y, tri.n.z] {
                out.extend_from_slice(&c.to_le_bytes());
            }
            for vert in &tri.v {
                for c in [vert.x, vert.y, vert.z] {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    out
}

fn read_f32_le(data: &[u8], off: usize) -> Option<f32> {
    let b = data.get(off..off + 4)?;
    let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if v.is_finite() { Some(v) } else { None }
}

/// Decode a Binary STL file into triangles.
pub fn read_stl_binary(data: &[u8]) -> Result<Vec<Tri>, String> {
    if data.len() < 84 {
        return Err(String::from("Binary STL too short (<84 bytes)"));
    }
    let count = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
    if count == 0 {
        return Err(String::from("Binary STL contains 0 triangles"));
    }
    if count > MAX_IMPORT_TRIS {
        return Err(format!("Binary STL exceeds {} triangle limit", MAX_IMPORT_TRIS));
    }
    let expected = 84usize
        .checked_add(count.checked_mul(50).ok_or_else(|| String::from("STL size overflow"))?)
        .ok_or_else(|| String::from("STL size overflow"))?;
    if data.len() < expected {
        return Err(format!(
            "Binary STL truncated: need {} bytes for {} tris, got {}",
            expected,
            count,
            data.len()
        ));
    }

    let mut tris = Vec::with_capacity(count);
    for i in 0..count {
        let base = 84 + i * 50;
        let nx = read_f32_le(data, base).ok_or_else(|| String::from("Invalid normal float"))?;
        let ny = read_f32_le(data, base + 4).ok_or_else(|| String::from("Invalid normal float"))?;
        let nz = read_f32_le(data, base + 8).ok_or_else(|| String::from("Invalid normal float"))?;
        let mut verts = [Vec3::ZERO; 3];
        for k in 0..3 {
            let vo = base + 12 + k * 12;
            let x = read_f32_le(data, vo).ok_or_else(|| String::from("Invalid vertex float"))?;
            let y = read_f32_le(data, vo + 4).ok_or_else(|| String::from("Invalid vertex float"))?;
            let z = read_f32_le(data, vo + 8).ok_or_else(|| String::from("Invalid vertex float"))?;
            verts[k] = Vec3::new(x, y, z);
        }
        let stored_n = Vec3::new(nx, ny, nz);
        let geom_n = verts[1].sub(verts[0]).cross(verts[2].sub(verts[0]));
        let n = if geom_n.len_sq() > 1e-12 {
            geom_n.normalize()
        } else if stored_n.len_sq() > 1e-12 {
            stored_n.normalize()
        } else {
            Vec3::Y
        };
        tris.push(Tri {
            v: verts,
            n,
            sharp: EDGE_ALL,
        });
    }
    Ok(tris)
}

// ============================================================================
// ASCII STL Writer & Reader
// ============================================================================

/// Encode evaluated meshes into standard ASCII STL.
pub fn write_stl_ascii(meshes: &[PartMesh], solid_name: &str) -> Vec<u8> {
    let sname = sanitize_ident(solid_name);
    let total_tris: usize = meshes.iter().map(|m| m.tris.len()).sum();
    let mut out = String::with_capacity(64 + total_tris * 180);
    out.push_str(&format!("solid {}\n", sname));

    for mesh in meshes {
        for tri in &mesh.tris {
            out.push_str(&format!(
                "  facet normal {} {} {}\n    outer loop\n",
                fmt_f32(tri.n.x),
                fmt_f32(tri.n.y),
                fmt_f32(tri.n.z)
            ));
            for v in &tri.v {
                out.push_str(&format!(
                    "      vertex {} {} {}\n",
                    fmt_f32(v.x),
                    fmt_f32(v.y),
                    fmt_f32(v.z)
                ));
            }
            out.push_str("    endloop\n  endfacet\n");
        }
    }
    out.push_str(&format!("endsolid {}\n", sname));
    out.into_bytes()
}

/// Decode an ASCII STL text document into `(solid_name, triangles)`.
pub fn read_stl_ascii(data: &[u8]) -> Result<(String, Vec<Tri>), String> {
    let text = core::str::from_utf8(data).map_err(|_| String::from("ASCII STL is not valid UTF-8"))?;
    let mut solid_name = String::from("Imported_STL");
    let mut tris = Vec::new();
    let mut cur_verts: [Vec3; 3] = [Vec3::ZERO; 3];
    let mut v_idx = 0usize;
    let mut saw_solid = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut toks = line.split_whitespace();
        let Some(head) = toks.next() else {
            continue;
        };
        if head.eq_ignore_ascii_case("solid") && !saw_solid {
            saw_solid = true;
            if let Some(nm) = toks.next() {
                solid_name = String::from(nm);
            }
        } else if head.eq_ignore_ascii_case("vertex") {
            let x = toks
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| String::from("Invalid ASCII STL vertex X"))?;
            let y = toks
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| String::from("Invalid ASCII STL vertex Y"))?;
            let z = toks
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| String::from("Invalid ASCII STL vertex Z"))?;
            if v_idx < 3 {
                cur_verts[v_idx] = Vec3::new(x, y, z);
                v_idx += 1;
            }
        } else if head.eq_ignore_ascii_case("endfacet") {
            if v_idx == 3 {
                if tris.len() >= MAX_IMPORT_TRIS {
                    return Err(format!("ASCII STL exceeds {} triangle limit", MAX_IMPORT_TRIS));
                }
                tris.push(Tri::new(cur_verts[0], cur_verts[1], cur_verts[2], EDGE_ALL));
            }
            v_idx = 0;
        }
    }

    if tris.is_empty() {
        return Err(String::from("No facets found in ASCII STL"));
    }
    Ok((solid_name, tris))
}

/// Auto-detect and read either ASCII STL or Binary STL.
pub fn read_stl(data: &[u8]) -> Result<(String, Vec<Tri>), String> {
    // Check if binary exact-size match first when not clearly ASCII
    let looks_ascii = data.starts_with(b"solid")
        && core::str::from_utf8(data.get(..data.len().min(512)).unwrap_or(data))
            .map(|s| s.contains("facet") || s.contains("vertex"))
            .unwrap_or(false);
    if looks_ascii {
        if let Ok(res) = read_stl_ascii(data) {
            return Ok(res);
        }
    }
    // Check binary length validity
    if data.len() >= 84 {
        let count = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        if let Some(expected) = count.checked_mul(50).and_then(|n| n.checked_add(84)) {
            if data.len() == expected && count > 0 {
                let tris = read_stl_binary(data)?;
                return Ok((String::from("Imported_STL"), tris));
            }
        }
    }
    // Fallback try ASCII then Binary
    read_stl_ascii(data).or_else(|_| read_stl_binary(data).map(|t| (String::from("Imported_STL"), t)))
}

// ============================================================================
// Wavefront OBJ Writer & Reader (`o`, `v`, `vn`, `f`)
// ============================================================================

/// Encode evaluated meshes into Wavefront `.obj` preserving named `o` objects, `v`, `vn`, and `f`.
pub fn write_obj(meshes: &[PartMesh]) -> Vec<u8> {
    let total_tris: usize = meshes.iter().map(|m| m.tris.len()).sum();
    let mut out = String::with_capacity(128 + total_tris * 120);
    out.push_str("# SolidStudio Pro Wavefront OBJ (FreeModOS Native CAD, units: mm)\n");

    let mut v_offset: usize = 1;
    let mut vn_offset: usize = 1;

    for mesh in meshes {
        let oname = sanitize_ident(&mesh.name);
        out.push_str(&format!("\no {}\n", oname));
        for tri in &mesh.tris {
            for v in &tri.v {
                out.push_str(&format!(
                    "v {} {} {}\n",
                    fmt_f32(v.x),
                    fmt_f32(v.y),
                    fmt_f32(v.z)
                ));
            }
            out.push_str(&format!(
                "vn {} {} {}\n",
                fmt_f32(tri.n.x),
                fmt_f32(tri.n.y),
                fmt_f32(tri.n.z)
            ));
            let i0 = v_offset;
            let i1 = v_offset + 1;
            let i2 = v_offset + 2;
            let ni = vn_offset;
            out.push_str(&format!("f {}//{} {}//{} {}//{}\n", i0, ni, i1, ni, i2, ni));
            v_offset += 3;
            vn_offset += 1;
        }
    }
    out.into_bytes()
}

fn resolve_obj_index(raw: i64, len: usize) -> Option<usize> {
    if raw > 0 {
        let idx = (raw - 1) as usize;
        if idx < len { Some(idx) } else { None }
    } else if raw < 0 {
        let back = (-raw) as usize;
        if back <= len { Some(len - back) } else { None }
    } else {
        None
    }
}

/// Decode a Wavefront `.obj` document into named object groups `(name, Vec<Tri>)`.
pub fn read_obj(data: &[u8]) -> Result<Vec<(String, Vec<Tri>)>, String> {
    let text = core::str::from_utf8(data).map_err(|_| String::from("OBJ is not valid UTF-8"))?;
    let mut verts: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut groups: Vec<(String, Vec<Tri>)> = Vec::new();
    let mut cur_name = String::from("OBJ_Object");
    let mut cur_tris: Vec<Tri> = Vec::new();
    let mut total_tris = 0usize;

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut toks = line.split_whitespace();
        let Some(head) = toks.next() else {
            continue;
        };
        match head {
            "o" | "g" => {
                if !cur_tris.is_empty() {
                    groups.push((cur_name.clone(), core::mem::take(&mut cur_tris)));
                }
                if let Some(nm) = toks.next() {
                    cur_name = String::from(nm);
                }
            }
            "v" => {
                let x = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                let y = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                let z = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                if let (Some(x), Some(y), Some(z)) = (x, y, z) {
                    verts.push(Vec3::new(x, y, z));
                }
            }
            "vn" => {
                let x = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                let y = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                let z = toks.next().and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
                if let (Some(x), Some(y), Some(z)) = (x, y, z) {
                    normals.push(Vec3::new(x, y, z).normalize());
                }
            }
            "f" => {
                let mut face_v: Vec<Vec3> = Vec::new();
                let mut face_n: Option<Vec3> = None;
                for tok in toks {
                    let mut parts = tok.split('/');
                    let Some(v_str) = parts.next() else { continue };
                    let Ok(v_raw) = v_str.parse::<i64>() else { continue };
                    let Some(vi) = resolve_obj_index(v_raw, verts.len()) else { continue };
                    face_v.push(verts[vi]);
                    let _vt = parts.next();
                    if let Some(vn_str) = parts.next() {
                        if !vn_str.is_empty() {
                            if let Ok(vn_raw) = vn_str.parse::<i64>() {
                                if let Some(ni) = resolve_obj_index(vn_raw, normals.len()) {
                                    face_n = Some(normals[ni]);
                                }
                            }
                        }
                    }
                }
                if face_v.len() >= 3 {
                    // Fan triangulation for triangles, quads, and n-gons
                    for k in 1..(face_v.len() - 1) {
                        if total_tris >= MAX_IMPORT_TRIS {
                            return Err(format!("OBJ exceeds {} triangle limit", MAX_IMPORT_TRIS));
                        }
                        let mut tri = Tri::new(face_v[0], face_v[k], face_v[k + 1], EDGE_ALL);
                        if let Some(vn) = face_n {
                            if tri.n.dot(vn) < 0.0 {
                                // Respect explicit normal orientation if reversed
                                tri.n = vn;
                            }
                        }
                        cur_tris.push(tri);
                        total_tris += 1;
                    }
                }
            }
            _ => {}
        }
    }

    if !cur_tris.is_empty() {
        groups.push((cur_name, cur_tris));
    }
    if groups.is_empty() {
        return Err(String::from("No faces found in Wavefront OBJ"));
    }
    Ok(groups)
}
