//! CADStudio Pro — Standards-compliant AutoCAD ASCII DXF R12/R2000 (`AC1015`)
//! Writer & Reader (`no_std + alloc`, strictly heap-allocated).
//!
//! Emits clean, complete DXF R2000 files (`HEADER`, `TABLES/LTYPE/LAYER/STYLE/DIMSTYLE/BLOCK_RECORD`,
//! `BLOCKS`, `ENTITIES` with `LINE`, `LWPOLYLINE`, `CIRCLE`, `ARC`, `DIMENSION`, `TEXT`,
//! `OBJECTS`, `EOF`) compatible with AutoCAD, LibreCAD, QCAD, and Python `ezdxf`.
//! Reads back both R2000 (`LWPOLYLINE`, `MTEXT`, `DIMENSION`) and legacy R12
//! (`POLYLINE` + `VERTEX` + `SEQEND`, `LINE`, `CIRCLE`, `ARC`, `TEXT`) ASCII DXF files.

use alloc::{format, string::String, vec, vec::Vec};

use crate::cad::{
    compute_dimension_geom, entity_bbox, rect_corners, BBox, CadEntity, CadLayer, EntityKind,
    LineType, Pt,
};

#[derive(Debug, Clone)]
pub struct ParsedDxf {
    pub layers: Vec<CadLayer>,
    pub entities: Vec<CadEntity>,
    pub version: String,
}

#[inline]
fn push_pair(out: &mut String, code: i32, val: &str) {
    out.push_str(&format!("{code:3}\n{val}\n"));
}

#[inline]
fn push_int(out: &mut String, code: i32, val: i32) {
    out.push_str(&format!("{code:3}\n{val}\n"));
}

#[inline]
fn push_f64(out: &mut String, code: i32, val: f64) {
    let clean = if libm::fabs(val) < 1e-9 { 0.0 } else { val };
    out.push_str(&format!("{code:3}\n{clean:.4}\n"));
}

#[inline]
fn push_handle(out: &mut String, h: u32) {
    out.push_str(&format!("  5\n{:X}\n", h));
}

fn sanitize_dxf_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Serialize layers & entities to a standards-compliant AutoCAD DXF R2000 (`AC1015`) ASCII string.
pub fn write_dxf(layers: &[CadLayer], entities: &[CadEntity]) -> String {
    // Compute world extents
    let mut ext = BBox::EMPTY;
    for ent in entities {
        ext.merge(entity_bbox(ent));
    }
    if !ext.is_valid() {
        ext = BBox { min_x: 0.0, min_y: 0.0, max_x: 297.0, max_y: 210.0 };
    }

    // Ensure layer "0" is always present
    let mut out_layers: Vec<CadLayer> = Vec::with_capacity(layers.len() + 1);
    if !layers.iter().any(|l| l.name == "0") {
        out_layers.push(CadLayer::new("0", 7, LineType::Continuous, 0.25));
    }
    for l in layers {
        out_layers.push(l.clone());
    }

    // Pre-calculate handseed beyond all allocated handles (start dynamic handles at 0x100)
    let mut next_handle: u32 = 0x100;
    let est_handles = (out_layers.len() as u32) + (entities.len() as u32) + 32;
    let handseed = next_handle + est_handles;

    let mut out = String::with_capacity(4096 + entities.len() * 192);

    // ========================================================================
    // 1. HEADER SECTION
    // ========================================================================
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "HEADER");

    push_pair(&mut out, 9, "$ACADVER");
    push_pair(&mut out, 1, "AC1015");

    push_pair(&mut out, 9, "$DWGCODEPAGE");
    push_pair(&mut out, 3, "ANSI_1252");

    push_pair(&mut out, 9, "$INSUNITS");
    push_int(&mut out, 70, 4); // 4 = Millimeters

    push_pair(&mut out, 9, "$MEASUREMENT");
    push_int(&mut out, 70, 1); // 1 = Metric

    push_pair(&mut out, 9, "$CLAYER");
    push_pair(&mut out, 8, "0");

    push_pair(&mut out, 9, "$EXTMIN");
    push_f64(&mut out, 10, ext.min_x);
    push_f64(&mut out, 20, ext.min_y);
    push_f64(&mut out, 30, 0.0);

    push_pair(&mut out, 9, "$EXTMAX");
    push_f64(&mut out, 10, ext.max_x);
    push_f64(&mut out, 20, ext.max_y);
    push_f64(&mut out, 30, 0.0);

    push_pair(&mut out, 9, "$HANDSEED");
    push_pair(&mut out, 5, &format!("{handseed:X}"));

    push_pair(&mut out, 0, "ENDSEC");

    // ========================================================================
    // 2. TABLES SECTION (LTYPE, LAYER, STYLE, DIMSTYLE, BLOCK_RECORD)
    // ========================================================================
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "TABLES");

    // LTYPE Table (handle 0x05)
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "LTYPE");
    push_handle(&mut out, 0x05);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbSymbolTable");
    push_int(&mut out, 70, 5);

    // ByBlock, ByLayer, Continuous, Center, Dashed
    let ltypes: [(&str, u32, &str, &[f64]); 5] = [
        ("ByBlock", 0x14, "", &[]),
        ("ByLayer", 0x15, "", &[]),
        ("CONTINUOUS", 0x16, "Solid line", &[]),
        ("CENTER", 0x17, "Center ____ _ ____ _ ____", &[12.0, -3.0, 2.5, -3.0]),
        ("DASHED", 0x18, "Dashed __ __ __ __", &[6.0, -3.0]),
    ];
    for (name, h, desc, dashes) in ltypes {
        push_pair(&mut out, 0, "LTYPE");
        push_handle(&mut out, h);
        push_pair(&mut out, 330, "5");
        push_pair(&mut out, 100, "AcDbSymbolTableRecord");
        push_pair(&mut out, 100, "AcDbLinetypeTableRecord");
        push_pair(&mut out, 2, name);
        push_int(&mut out, 70, 0);
        push_pair(&mut out, 3, desc);
        push_int(&mut out, 72, 65);
        push_int(&mut out, 73, dashes.len() as i32);
        let pattern_len: f64 = dashes.iter().map(|d| libm::fabs(*d)).sum();
        push_f64(&mut out, 40, pattern_len);
        for &d in dashes {
            push_f64(&mut out, 49, d);
            push_int(&mut out, 74, 0);
        }
    }
    push_pair(&mut out, 0, "ENDTAB");

    // LAYER Table (handle 0x02)
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "LAYER");
    push_handle(&mut out, 0x02);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbSymbolTable");
    push_int(&mut out, 70, out_layers.len() as i32);

    for (idx, layer) in out_layers.iter().enumerate() {
        let lh = if idx == 0 && layer.name == "0" {
            0x10
        } else {
            let h = next_handle;
            next_handle += 1;
            h
        };
        push_pair(&mut out, 0, "LAYER");
        push_handle(&mut out, lh);
        push_pair(&mut out, 330, "2");
        push_pair(&mut out, 100, "AcDbSymbolTableRecord");
        push_pair(&mut out, 100, "AcDbLayerTableRecord");
        push_pair(&mut out, 2, &sanitize_dxf_text(&layer.name));
        push_int(&mut out, 70, if layer.locked { 4 } else { 0 });
        let aci = (layer.aci_color.clamp(1, 255)) as i32;
        push_int(&mut out, 62, if layer.visible { aci } else { -aci });
        push_pair(&mut out, 6, layer.linetype.dxf_name());
        push_int(&mut out, 290, 1);
        let lw = libm::round(layer.lineweight_mm * 100.0) as i32;
        push_int(&mut out, 370, lw.clamp(5, 211));
        push_pair(&mut out, 390, "F");
    }
    push_pair(&mut out, 0, "ENDTAB");

    // STYLE Table (handle 0x03)
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "STYLE");
    push_handle(&mut out, 0x03);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbSymbolTable");
    push_int(&mut out, 70, 1);

    push_pair(&mut out, 0, "STYLE");
    push_handle(&mut out, 0x11);
    push_pair(&mut out, 330, "3");
    push_pair(&mut out, 100, "AcDbSymbolTableRecord");
    push_pair(&mut out, 100, "AcDbTextStyleTableRecord");
    push_pair(&mut out, 2, "STANDARD");
    push_int(&mut out, 70, 0);
    push_f64(&mut out, 40, 0.0);
    push_f64(&mut out, 41, 1.0);
    push_f64(&mut out, 50, 0.0);
    push_int(&mut out, 71, 0);
    push_f64(&mut out, 42, 2.5);
    push_pair(&mut out, 3, "txt");
    push_pair(&mut out, 4, "");
    push_pair(&mut out, 0, "ENDTAB");

    // DIMSTYLE Table (handle 0x0A)
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "DIMSTYLE");
    push_handle(&mut out, 0x0A);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbSymbolTable");
    push_int(&mut out, 70, 1);
    push_pair(&mut out, 100, "AcDbDimStyleTable");

    push_pair(&mut out, 0, "DIMSTYLE");
    push_pair(&mut out, 105, "27");
    push_pair(&mut out, 330, "A");
    push_pair(&mut out, 100, "AcDbSymbolTableRecord");
    push_pair(&mut out, 100, "AcDbDimStyleTableRecord");
    push_pair(&mut out, 2, "STANDARD");
    push_int(&mut out, 70, 0);
    push_f64(&mut out, 40, 1.0);
    push_f64(&mut out, 41, 2.5);
    push_f64(&mut out, 140, 3.0);
    push_pair(&mut out, 0, "ENDTAB");

    // BLOCK_RECORD Table (handle 0x01)
    push_pair(&mut out, 0, "TABLE");
    push_pair(&mut out, 2, "BLOCK_RECORD");
    push_handle(&mut out, 0x01);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbSymbolTable");
    push_int(&mut out, 70, 2);

    push_pair(&mut out, 0, "BLOCK_RECORD");
    push_handle(&mut out, 0x1F);
    push_pair(&mut out, 330, "1");
    push_pair(&mut out, 100, "AcDbSymbolTableRecord");
    push_pair(&mut out, 100, "AcDbBlockTableRecord");
    push_pair(&mut out, 2, "*Model_Space");

    push_pair(&mut out, 0, "BLOCK_RECORD");
    push_handle(&mut out, 0x1B);
    push_pair(&mut out, 330, "1");
    push_pair(&mut out, 100, "AcDbSymbolTableRecord");
    push_pair(&mut out, 100, "AcDbBlockTableRecord");
    push_pair(&mut out, 2, "*Paper_Space");
    push_pair(&mut out, 0, "ENDTAB");

    push_pair(&mut out, 0, "ENDSEC");

    // ========================================================================
    // 3. BLOCKS SECTION (*Model_Space & *Paper_Space)
    // ========================================================================
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "BLOCKS");

    for (bname, owner, bh, eh) in [
        ("*Model_Space", "1F", 0x20u32, 0x21u32),
        ("*Paper_Space", "1B", 0x1Cu32, 0x1Du32),
    ] {
        push_pair(&mut out, 0, "BLOCK");
        push_handle(&mut out, bh);
        push_pair(&mut out, 330, owner);
        push_pair(&mut out, 100, "AcDbEntity");
        push_pair(&mut out, 8, "0");
        push_pair(&mut out, 100, "AcDbBlockBegin");
        push_pair(&mut out, 2, bname);
        push_int(&mut out, 70, 0);
        push_f64(&mut out, 10, 0.0);
        push_f64(&mut out, 20, 0.0);
        push_f64(&mut out, 30, 0.0);
        push_pair(&mut out, 3, bname);
        push_pair(&mut out, 1, "");

        push_pair(&mut out, 0, "ENDBLK");
        push_handle(&mut out, eh);
        push_pair(&mut out, 330, owner);
        push_pair(&mut out, 100, "AcDbEntity");
        push_pair(&mut out, 8, "0");
        push_pair(&mut out, 100, "AcDbBlockEnd");
    }

    push_pair(&mut out, 0, "ENDSEC");

    // ========================================================================
    // 4. ENTITIES SECTION
    // ========================================================================
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "ENTITIES");

    for ent in entities {
        let h = next_handle;
        next_handle += 1;
        let layer_name = sanitize_dxf_text(&ent.layer);
        let layer_ref = if layer_name.is_empty() { "0" } else { layer_name.as_str() };

        match &ent.kind {
            EntityKind::Line { p1, p2 } => {
                push_pair(&mut out, 0, "LINE");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbLine");
                push_f64(&mut out, 10, p1.x);
                push_f64(&mut out, 20, p1.y);
                push_f64(&mut out, 30, 0.0);
                push_f64(&mut out, 11, p2.x);
                push_f64(&mut out, 21, p2.y);
                push_f64(&mut out, 31, 0.0);
            }
            EntityKind::LwPolyline { points, closed } => {
                if points.len() < 2 {
                    continue;
                }
                push_pair(&mut out, 0, "LWPOLYLINE");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbPolyline");
                push_int(&mut out, 90, points.len() as i32);
                push_int(&mut out, 70, if *closed { 1 } else { 0 });
                push_f64(&mut out, 43, 0.0);
                for p in points {
                    push_f64(&mut out, 10, p.x);
                    push_f64(&mut out, 20, p.y);
                }
            }
            EntityKind::Rect { x, y, w, h: rh } => {
                let cs = rect_corners(*x, *y, *w, *rh);
                push_pair(&mut out, 0, "LWPOLYLINE");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbPolyline");
                push_int(&mut out, 90, 4);
                push_int(&mut out, 70, 1); // closed rectangle
                push_f64(&mut out, 43, 0.0);
                for c in cs {
                    push_f64(&mut out, 10, c.x);
                    push_f64(&mut out, 20, c.y);
                }
            }
            EntityKind::Circle { center, radius } => {
                push_pair(&mut out, 0, "CIRCLE");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbCircle");
                push_f64(&mut out, 10, center.x);
                push_f64(&mut out, 20, center.y);
                push_f64(&mut out, 30, 0.0);
                push_f64(&mut out, 40, libm::fabs(*radius));
            }
            EntityKind::Arc { center, radius, start_deg, end_deg } => {
                push_pair(&mut out, 0, "ARC");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbCircle");
                push_f64(&mut out, 10, center.x);
                push_f64(&mut out, 20, center.y);
                push_f64(&mut out, 30, 0.0);
                push_f64(&mut out, 40, libm::fabs(*radius));
                push_pair(&mut out, 100, "AcDbArc");
                push_f64(&mut out, 50, *start_deg);
                push_f64(&mut out, 51, *end_deg);
            }
            EntityKind::Dimension { p1, p2, offset, label_override } => {
                let dg = compute_dimension_geom(*p1, *p2, *offset, label_override.as_deref());
                push_pair(&mut out, 0, "DIMENSION");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbDimension");
                push_f64(&mut out, 10, dg.dim_b.x);
                push_f64(&mut out, 20, dg.dim_b.y);
                push_f64(&mut out, 30, 0.0);
                push_f64(&mut out, 11, dg.text_pos.x);
                push_f64(&mut out, 21, dg.text_pos.y);
                push_f64(&mut out, 31, 0.0);
                push_int(&mut out, 70, 1); // Aligned linear dimension
                push_pair(&mut out, 1, &sanitize_dxf_text(&dg.label));
                push_pair(&mut out, 3, "STANDARD");
                push_pair(&mut out, 100, "AcDbAlignedDimension");
                push_f64(&mut out, 13, p1.x);
                push_f64(&mut out, 23, p1.y);
                push_f64(&mut out, 33, 0.0);
                push_f64(&mut out, 14, p2.x);
                push_f64(&mut out, 24, p2.y);
                push_f64(&mut out, 34, 0.0);
            }
            EntityKind::Text { pos, height, rotation_deg, content } => {
                push_pair(&mut out, 0, "TEXT");
                push_handle(&mut out, h);
                push_pair(&mut out, 330, "1F");
                push_pair(&mut out, 100, "AcDbEntity");
                push_pair(&mut out, 8, layer_ref);
                if let Some(c) = ent.aci_override {
                    push_int(&mut out, 62, c as i32);
                }
                push_pair(&mut out, 100, "AcDbText");
                push_f64(&mut out, 10, pos.x);
                push_f64(&mut out, 20, pos.y);
                push_f64(&mut out, 30, 0.0);
                push_f64(&mut out, 40, height.max(0.5));
                push_pair(&mut out, 1, &sanitize_dxf_text(content));
                push_f64(&mut out, 50, *rotation_deg);
                push_pair(&mut out, 7, "STANDARD");
                push_pair(&mut out, 100, "AcDbText");
            }
        }
    }

    push_pair(&mut out, 0, "ENDSEC");

    // ========================================================================
    // 5. OBJECTS SECTION (Minimal Root Dictionary + ACAD_GROUP for R2000 compliance)
    // ========================================================================
    push_pair(&mut out, 0, "SECTION");
    push_pair(&mut out, 2, "OBJECTS");

    push_pair(&mut out, 0, "DICTIONARY");
    push_handle(&mut out, 0x0C);
    push_pair(&mut out, 330, "0");
    push_pair(&mut out, 100, "AcDbDictionary");
    push_int(&mut out, 281, 1);
    push_pair(&mut out, 3, "ACAD_GROUP");
    push_pair(&mut out, 350, "D");

    push_pair(&mut out, 0, "DICTIONARY");
    push_handle(&mut out, 0x0D);
    push_pair(&mut out, 330, "C");
    push_pair(&mut out, 100, "AcDbDictionary");
    push_int(&mut out, 281, 1);

    push_pair(&mut out, 0, "ENDSEC");

    // ========================================================================
    // 6. EOF
    // ========================================================================
    push_pair(&mut out, 0, "EOF");
    out
}

// ============================================================================
// ASCII DXF R12 / R2000 Parser
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Header,
    Tables,
    Entities,
    Skip,
}

fn parse_f64(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

fn parse_i32(s: &str) -> i32 {
    s.trim().parse::<i32>().unwrap_or(0)
}

fn clean_mtext(s: &str) -> String {
    // Strip common MTEXT formatting codes like \P -> space, \f...; -> skip
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            let nxt = chars[i + 1];
            match nxt {
                'P' | 'p' => {
                    out.push(' ');
                    i += 2;
                    continue;
                }
                'f' | 'F' | 'H' | 'C' | 'W' | 'Q' | 'T' | 'A' => {
                    i += 2;
                    while i < chars.len() && chars[i] != ';' {
                        i += 1;
                    }
                    if i < chars.len() {
                        i += 1;
                    }
                    continue;
                }
                '\\' | '{' | '}' => {
                    out.push(nxt);
                    i += 2;
                    continue;
                }
                _ => {
                    i += 2;
                    continue;
                }
            }
        } else if ch == '{' || ch == '}' {
            i += 1;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// Detect whether a 4-point closed polyline is an axis-aligned rectangle `(x, y, w, h)`.
fn detect_axis_aligned_rect(pts: &[Pt]) -> Option<(f64, f64, f64, f64)> {
    if pts.len() != 4 {
        return None;
    }
    let eps = 1e-3;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pts {
        if p.x < min_x { min_x = p.x; }
        if p.x > max_x { max_x = p.x; }
        if p.y < min_y { min_y = p.y; }
        if p.y > max_y { max_y = p.y; }
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    if w < eps || h < eps {
        return None;
    }
    // Every vertex must sit on one of the 4 corners, and consecutive edges must be axis-aligned
    for i in 0..4 {
        let p = pts[i];
        let q = pts[(i + 1) % 4];
        let on_x = libm::fabs(p.x - min_x) < eps || libm::fabs(p.x - max_x) < eps;
        let on_y = libm::fabs(p.y - min_y) < eps || libm::fabs(p.y - max_y) < eps;
        if !(on_x && on_y) {
            return None;
        }
        let horiz = libm::fabs(p.y - q.y) < eps && libm::fabs(p.x - q.x) > eps;
        let vert = libm::fabs(p.x - q.x) < eps && libm::fabs(p.y - q.y) > eps;
        if !(horiz || vert) {
            return None;
        }
    }
    Some((min_x, min_y, w, h))
}

/// Parse an ASCII DXF file (R12 / R2000+) into layers and CAD entities.
pub fn parse_dxf(src: &str) -> Result<ParsedDxf, &'static str> {
    let raw_lines: Vec<&str> = src.lines().collect();
    if raw_lines.len() < 4 {
        return Err("DXF file too short");
    }

    // Tokenize into (group_code, value) pairs
    let mut pairs: Vec<(i32, &str)> = Vec::with_capacity(raw_lines.len() / 2);
    let mut idx = 0usize;
    while idx + 1 < raw_lines.len() {
        let code_str = raw_lines[idx].trim();
        if code_str.is_empty() {
            idx += 1;
            continue;
        }
        let Ok(code) = code_str.parse::<i32>() else {
            return Err("Invalid DXF group code");
        };
        let val = raw_lines[idx + 1].trim_end_matches('\r');
        pairs.push((code, val));
        idx += 2;
    }

    if pairs.is_empty() {
        return Err("Empty DXF data");
    }

    let mut version = String::from("AC1015");
    let mut layers: Vec<CadLayer> = Vec::new();
    let mut entities: Vec<CadEntity> = Vec::new();
    let mut next_id: u32 = 1;

    let mut sec = Section::None;
    let mut seen_section = false;
    let mut i = 0usize;

    while i < pairs.len() {
        let (code, val) = pairs[i];
        let vtrim = val.trim();

        if code == 0 && vtrim.eq_ignore_ascii_case("EOF") {
            break;
        }

        if code == 0 && vtrim.eq_ignore_ascii_case("SECTION") {
            seen_section = true;
            if i + 1 < pairs.len() && pairs[i + 1].0 == 2 {
                let sname = pairs[i + 1].1.trim();
                sec = if sname.eq_ignore_ascii_case("HEADER") {
                    Section::Header
                } else if sname.eq_ignore_ascii_case("TABLES") {
                    Section::Tables
                } else if sname.eq_ignore_ascii_case("ENTITIES") {
                    Section::Entities
                } else {
                    Section::Skip
                };
                i += 2;
                continue;
            }
        }

        if code == 0 && vtrim.eq_ignore_ascii_case("ENDSEC") {
            sec = Section::None;
            i += 1;
            continue;
        }

        match sec {
            Section::Header => {
                if code == 9 && vtrim.eq_ignore_ascii_case("$ACADVER") && i + 1 < pairs.len() {
                    if pairs[i + 1].0 == 1 {
                        version = String::from(pairs[i + 1].1.trim());
                    }
                }
                i += 1;
            }
            Section::Tables => {
                if code == 0 && vtrim.eq_ignore_ascii_case("LAYER") {
                    // Collect LAYER table record up to next code 0
                    let mut name = String::new();
                    let mut aci: i32 = 7;
                    let mut flags: i32 = 0;
                    let mut ltype = LineType::Continuous;
                    let mut lw_mm: f64 = 0.25;
                    i += 1;
                    while i < pairs.len() && pairs[i].0 != 0 {
                        let (gc, gv) = pairs[i];
                        match gc {
                            2 => name = String::from(gv.trim()),
                            62 => aci = parse_i32(gv),
                            70 => flags = parse_i32(gv),
                            6 => ltype = LineType::from_dxf_name(gv),
                            370 => {
                                let raw_lw = parse_i32(gv);
                                if raw_lw > 0 {
                                    lw_mm = (raw_lw as f64) / 100.0;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    if !name.is_empty()
                        && !layers.iter().any(|l| l.name.eq_ignore_ascii_case(&name))
                    {
                        let visible = aci >= 0;
                        let color = (aci.unsigned_abs().clamp(1, 255)) as u8;
                        layers.push(CadLayer {
                            name,
                            aci_color: color,
                            visible,
                            locked: (flags & 4) != 0,
                            linetype: ltype,
                            lineweight_mm: lw_mm,
                        });
                    }
                    continue;
                }
                i += 1;
            }
            Section::Entities => {
                if code == 0 {
                    let etype = vtrim;
                    // Handle legacy R12 POLYLINE -> VERTEX* -> SEQEND
                    if etype.eq_ignore_ascii_case("POLYLINE") {
                        let mut layer = String::from("0");
                        let mut aci_ov: Option<u8> = None;
                        let mut closed = false;
                        i += 1;
                        while i < pairs.len() && pairs[i].0 != 0 {
                            match pairs[i].0 {
                                8 => layer = String::from(pairs[i].1.trim()),
                                62 => {
                                    let c = parse_i32(pairs[i].1);
                                    if c > 0 && c < 256 { aci_ov = Some(c as u8); }
                                }
                                70 => closed = (parse_i32(pairs[i].1) & 1) != 0,
                                _ => {}
                            }
                            i += 1;
                        }
                        let mut pts: Vec<Pt> = Vec::new();
                        while i < pairs.len() {
                            if pairs[i].0 == 0 && pairs[i].1.trim().eq_ignore_ascii_case("VERTEX") {
                                let mut vx = 0.0;
                                let mut vy = 0.0;
                                i += 1;
                                while i < pairs.len() && pairs[i].0 != 0 {
                                    match pairs[i].0 {
                                        10 => vx = parse_f64(pairs[i].1),
                                        20 => vy = parse_f64(pairs[i].1),
                                        _ => {}
                                    }
                                    i += 1;
                                }
                                pts.push(Pt::new(vx, vy));
                            } else if pairs[i].0 == 0
                                && pairs[i].1.trim().eq_ignore_ascii_case("SEQEND")
                            {
                                i += 1;
                                while i < pairs.len() && pairs[i].0 != 0 {
                                    i += 1;
                                }
                                break;
                            } else {
                                break;
                            }
                        }
                        if pts.len() >= 2 {
                            let mut ent = CadEntity::new(
                                next_id,
                                &layer,
                                EntityKind::LwPolyline { points: pts, closed },
                            );
                            ent.aci_override = aci_ov;
                            entities.push(ent);
                            next_id += 1;
                        }
                        continue;
                    }

                    // Collect all group codes belonging to this entity
                    let start = i + 1;
                    let mut end = start;
                    while end < pairs.len() && pairs[end].0 != 0 {
                        end += 1;
                    }
                    let slice = &pairs[start..end];
                    if let Some(ent) = decode_entity(etype, slice, next_id) {
                        entities.push(ent);
                        next_id += 1;
                    }
                    i = end;
                    continue;
                }
                i += 1;
            }
            Section::None | Section::Skip => {
                i += 1;
            }
        }
    }

    if !seen_section {
        return Err("Missing DXF SECTION header");
    }

    // Ensure layer "0" exists and any layer referenced by entities exists
    if !layers.iter().any(|l| l.name == "0") {
        layers.insert(0, CadLayer::new("0", 7, LineType::Continuous, 0.25));
    }
    for ent in &entities {
        if !layers.iter().any(|l| l.name.eq_ignore_ascii_case(&ent.layer)) {
            layers.push(CadLayer::new(&ent.layer, 7, LineType::Continuous, 0.25));
        }
    }

    Ok(ParsedDxf {
        layers,
        entities,
        version,
    })
}

fn decode_entity(etype: &str, pairs: &[(i32, &str)], id: u32) -> Option<CadEntity> {
    let mut layer = String::from("0");
    let mut aci_ov: Option<u8> = None;

    for &(gc, gv) in pairs {
        match gc {
            8 => {
                let s = gv.trim();
                if !s.is_empty() {
                    layer = String::from(s);
                }
            }
            62 => {
                let c = parse_i32(gv);
                if c > 0 && c < 256 {
                    aci_ov = Some(c as u8);
                }
            }
            _ => {}
        }
    }

    let kind = if etype.eq_ignore_ascii_case("LINE") {
        let (mut x1, mut y1, mut x2, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for &(gc, gv) in pairs {
            match gc {
                10 => x1 = parse_f64(gv),
                20 => y1 = parse_f64(gv),
                11 => x2 = parse_f64(gv),
                21 => y2 = parse_f64(gv),
                _ => {}
            }
        }
        EntityKind::Line {
            p1: Pt::new(x1, y1),
            p2: Pt::new(x2, y2),
        }
    } else if etype.eq_ignore_ascii_case("CIRCLE") {
        let (mut cx, mut cy, mut r) = (0.0, 0.0, 0.0);
        for &(gc, gv) in pairs {
            match gc {
                10 => cx = parse_f64(gv),
                20 => cy = parse_f64(gv),
                40 => r = libm::fabs(parse_f64(gv)),
                _ => {}
            }
        }
        if r <= 1e-6 {
            return None;
        }
        EntityKind::Circle {
            center: Pt::new(cx, cy),
            radius: r,
        }
    } else if etype.eq_ignore_ascii_case("ARC") {
        let (mut cx, mut cy, mut r, mut sa, mut ea) = (0.0, 0.0, 0.0, 0.0, 90.0);
        for &(gc, gv) in pairs {
            match gc {
                10 => cx = parse_f64(gv),
                20 => cy = parse_f64(gv),
                40 => r = libm::fabs(parse_f64(gv)),
                50 => sa = parse_f64(gv),
                51 => ea = parse_f64(gv),
                _ => {}
            }
        }
        if r <= 1e-6 {
            return None;
        }
        EntityKind::Arc {
            center: Pt::new(cx, cy),
            radius: r,
            start_deg: sa,
            end_deg: ea,
        }
    } else if etype.eq_ignore_ascii_case("LWPOLYLINE") {
        let mut closed = false;
        let mut pts: Vec<Pt> = Vec::new();
        let mut cur_x: Option<f64> = None;
        for &(gc, gv) in pairs {
            match gc {
                70 => closed = (parse_i32(gv) & 1) != 0,
                10 => {
                    if let Some(px) = cur_x.take() {
                        pts.push(Pt::new(px, 0.0));
                    }
                    cur_x = Some(parse_f64(gv));
                }
                20 => {
                    let py = parse_f64(gv);
                    let px = cur_x.take().unwrap_or(0.0);
                    pts.push(Pt::new(px, py));
                }
                _ => {}
            }
        }
        if let Some(px) = cur_x {
            pts.push(Pt::new(px, 0.0));
        }
        if pts.len() < 2 {
            return None;
        }
        if closed {
            if let Some((x, y, w, h)) = detect_axis_aligned_rect(&pts) {
                EntityKind::Rect { x, y, w, h }
            } else {
                EntityKind::LwPolyline { points: pts, closed: true }
            }
        } else {
            EntityKind::LwPolyline { points: pts, closed: false }
        }
    } else if etype.eq_ignore_ascii_case("DIMENSION") {
        let (mut d10, mut d20) = (0.0, 0.0);
        let (mut p1x, mut p1y, mut p2x, mut p2y) = (0.0, 0.0, 0.0, 0.0);
        let mut has_13 = false;
        let mut has_14 = false;
        let mut text = String::new();
        for &(gc, gv) in pairs {
            match gc {
                10 => d10 = parse_f64(gv),
                20 => d20 = parse_f64(gv),
                13 => { p1x = parse_f64(gv); has_13 = true; }
                23 => p1y = parse_f64(gv),
                14 => { p2x = parse_f64(gv); has_14 = true; }
                24 => p2y = parse_f64(gv),
                1 => text = String::from(gv.trim()),
                _ => {}
            }
        }
        if !(has_13 && has_14) {
            return None;
        }
        let p1 = Pt::new(p1x, p1y);
        let p2 = Pt::new(p2x, p2y);
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let len = libm::sqrt(dx * dx + dy * dy).max(1e-6);
        let nx = -dy / len;
        let ny = dx / len;
        let offset = (d10 - p2.x) * nx + (d20 - p2.y) * ny;
        let label_override = if text.is_empty() || text == "<>" {
            None
        } else {
            Some(text)
        };
        EntityKind::Dimension {
            p1,
            p2,
            offset: if libm::fabs(offset) < 0.5 { 12.0 } else { offset },
            label_override,
        }
    } else if etype.eq_ignore_ascii_case("TEXT") || etype.eq_ignore_ascii_case("MTEXT") {
        let (mut x, mut y, mut h, mut rot) = (0.0, 0.0, 4.0, 0.0);
        let mut content = String::new();
        for &(gc, gv) in pairs {
            match gc {
                10 => x = parse_f64(gv),
                20 => y = parse_f64(gv),
                40 => {
                    let v = parse_f64(gv);
                    if v > 0.1 { h = v; }
                }
                50 => rot = parse_f64(gv),
                1 | 3 => content.push_str(gv),
                _ => {}
            }
        }
        let clean = if etype.eq_ignore_ascii_case("MTEXT") {
            clean_mtext(&content)
        } else {
            content
        };
        if clean.trim().is_empty() {
            return None;
        }
        EntityKind::Text {
            pos: Pt::new(x, y),
            height: h,
            rotation_deg: rot,
            content: clean,
        }
    } else if etype.eq_ignore_ascii_case("SOLID") {
        let (mut x0, mut y0, mut x1, mut y1, mut x2, mut y2, mut x3, mut y3) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &(gc, gv) in pairs {
            match gc {
                10 => x0 = parse_f64(gv),
                20 => y0 = parse_f64(gv),
                11 => x1 = parse_f64(gv),
                21 => y1 = parse_f64(gv),
                12 => x2 = parse_f64(gv),
                22 => y2 = parse_f64(gv),
                13 => x3 = parse_f64(gv),
                23 => y3 = parse_f64(gv),
                _ => {}
            }
        }
        EntityKind::LwPolyline {
            points: vec![Pt::new(x0, y0), Pt::new(x1, y1), Pt::new(x3, y3), Pt::new(x2, y2)],
            closed: true,
        }
    } else {
        return None;
    };

    let mut ent = CadEntity::new(id, &layer, kind);
    ent.aci_override = aci_ov;
    Some(ent)
}
