//! Standards-compliant ECMA-376 OOXML (`.xlsx`) multi-sheet Reader & Writer,
//! RFC 4180 CSV/TSV Reader & Writer, and A4 PDF 1.4 Table + Chart Report Export.
//!
//! 100% original MIT-licensed, `no_std + alloc`, heap-allocated (safe on 64 KiB stack).

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use libm::{fabs, round};
use studio_io::{
    parse_xml, parse_zip, write_zip, zip_find, PdfColor, PdfDoc, PdfFont, PdfPage, XmlElem,
    XmlNode, XmlWriter, ZipMethod,
};

use crate::{
    engine::{Cell, CellTint, NumberFormat, Sheet, TextAlign, Workbook},
    formula::{clean_zero, format_number_general, CellAddr, CellValue},
};

const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_REL_DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_REL_PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

// ============================================================================
// 1. ECMA-376 OOXML `.xlsx` WRITER
// ============================================================================

/// Style index mapping matching `build_styles_xml()`.
fn cell_style_index(cell: &Cell) -> usize {
    if cell.tint == CellTint::Header && cell.bold && cell.fmt == NumberFormat::Auto {
        return 10;
    }
    if cell.tint == CellTint::Accent && !cell.bold && cell.fmt == NumberFormat::Auto {
        return 11;
    }
    let fmt_off = match cell.fmt {
        NumberFormat::Auto => 0,
        NumberFormat::Fixed => 1,
        NumberFormat::Currency => 2,
        NumberFormat::Percent => 3,
        NumberFormat::Integer => 4,
    };
    if cell.bold {
        5 + fmt_off
    } else {
        fmt_off
    }
}

/// Format an `f64` for OOXML `<v>` with clean integer output or full IEEE-754 precision.
fn format_xml_num(raw: f64) -> String {
    let v = clean_zero(raw);
    if v == 0.0 {
        return String::from("0");
    }
    if fabs(v) < 1e14 && fabs(v - round(v)) < 1e-11 {
        return format!("{}", round(v) as i64);
    }
    format!("{v}")
}

struct SharedStrings {
    map: BTreeMap<String, usize>,
    list: Vec<String>,
    total_refs: usize,
}

impl SharedStrings {
    fn new() -> Self {
        Self {
            map: BTreeMap::new(),
            list: Vec::new(),
            total_refs: 0,
        }
    }

    fn intern(&mut self, s: &str) -> usize {
        self.total_refs += 1;
        if let Some(&idx) = self.map.get(s) {
            return idx;
        }
        let idx = self.list.len();
        self.map.insert(String::from(s), idx);
        self.list.push(String::from(s));
        idx
    }

    fn to_xml(&self) -> Vec<u8> {
        let mut w = XmlWriter::with_decl();
        let cnt = self.total_refs.to_string();
        let uniq = self.list.len().to_string();
        w.open(
            "sst",
            &[
                ("xmlns", NS_MAIN),
                ("count", &cnt),
                ("uniqueCount", &uniq),
            ],
        );
        for s in &self.list {
            w.open("si", &[]);
            if s.starts_with(' ') || s.ends_with(' ') || s.contains('\n') {
                w.elem_text("t", &[("xml:space", "preserve")], s);
            } else {
                w.elem_text("t", &[], s);
            }
            w.close("si");
        }
        w.close("sst");
        w.finish_bytes()
    }
}

fn build_content_types_xml(sheet_count: usize) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Types", &[("xmlns", NS_CT)]);
    w.empty(
        "Default",
        &[
            ("Extension", "rels"),
            (
                "ContentType",
                "application/vnd.openxmlformats-package.relationships+xml",
            ),
        ],
    );
    w.empty(
        "Default",
        &[("Extension", "xml"), ("ContentType", "application/xml")],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/xl/workbook.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
            ),
        ],
    );
    for i in 1..=sheet_count {
        let part = format!("/xl/worksheets/sheet{i}.xml");
        w.empty(
            "Override",
            &[
                ("PartName", &part),
                (
                    "ContentType",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
                ),
            ],
        );
    }
    w.empty(
        "Override",
        &[
            ("PartName", "/xl/styles.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/xl/sharedStrings.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/docProps/core.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-package.core-properties+xml",
            ),
        ],
    );
    w.close("Types");
    w.finish_bytes()
}

fn build_root_rels_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_REL_PKG)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
            ),
            ("Target", "xl/workbook.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId2"),
            (
                "Type",
                "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
            ),
            ("Target", "docProps/core.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn build_core_props_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "cp:coreProperties",
        &[
            (
                "xmlns:cp",
                "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
            ),
            ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
            ("xmlns:dcterms", "http://purl.org/dc/terms/"),
            ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
        ],
    );
    w.elem_text("dc:title", &[], "GridStudio Pro Workbook");
    w.elem_text("dc:creator", &[], "GridStudio Pro (FreeModOS)");
    w.elem_text(
        "dcterms:created",
        &[("xsi:type", "dcterms:W3CDTF")],
        "2026-01-01T00:00:00Z",
    );
    w.close("cp:coreProperties");
    w.finish_bytes()
}

fn build_workbook_xml(wb: &Workbook) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "workbook",
        &[("xmlns", NS_MAIN), ("xmlns:r", NS_REL_DOC)],
    );
    w.open("bookViews", &[]);
    let active_tab = wb.active_sheet.to_string();
    w.empty("workbookView", &[("activeTab", &active_tab)]);
    w.close("bookViews");
    w.open("sheets", &[]);
    for (i, sheet) in wb.sheets.iter().enumerate() {
        let sid = (i + 1).to_string();
        let rid = format!("rId{}", i + 1);
        w.empty(
            "sheet",
            &[("name", &sheet.name), ("sheetId", &sid), ("r:id", &rid)],
        );
    }
    w.close("sheets");
    w.close("workbook");
    w.finish_bytes()
}

fn build_workbook_rels_xml(sheet_count: usize) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_REL_PKG)]);
    for i in 1..=sheet_count {
        let rid = format!("rId{i}");
        let target = format!("worksheets/sheet{i}.xml");
        w.empty(
            "Relationship",
            &[
                ("Id", &rid),
                (
                    "Type",
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet",
                ),
                ("Target", &target),
            ],
        );
    }
    let style_rid = format!("rId{}", sheet_count + 1);
    w.empty(
        "Relationship",
        &[
            ("Id", &style_rid),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles",
            ),
            ("Target", "styles.xml"),
        ],
    );
    let sst_rid = format!("rId{}", sheet_count + 2);
    w.empty(
        "Relationship",
        &[
            ("Id", &sst_rid),
            (
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings",
            ),
            ("Target", "sharedStrings.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn build_styles_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("styleSheet", &[("xmlns", NS_MAIN)]);

    // Custom number formats (164 = Currency, 165 = Percent 1-decimal)
    w.open("numFmts", &[("count", "2")]);
    w.empty(
        "numFmt",
        &[("numFmtId", "164"), ("formatCode", "$#,##0.00")],
    );
    w.empty("numFmt", &[("numFmtId", "165"), ("formatCode", "0.0%")]);
    w.close("numFmts");

    // Fonts: 0 = Regular, 1 = Bold
    w.open("fonts", &[("count", "2")]);
    w.open("font", &[]);
    w.empty("sz", &[("val", "11")]);
    w.empty("name", &[("val", "Calibri")]);
    w.close("font");
    w.open("font", &[]);
    w.empty("b", &[]);
    w.empty("sz", &[("val", "11")]);
    w.empty("name", &[("val", "Calibri")]);
    w.close("font");
    w.close("fonts");

    // Fills: 0 = none, 1 = gray125 (OOXML mandatory), 2 = Header mint tint, 3 = Accent soft tint
    w.open("fills", &[("count", "4")]);
    w.open("fill", &[]);
    w.empty("patternFill", &[("patternType", "none")]);
    w.close("fill");
    w.open("fill", &[]);
    w.empty("patternFill", &[("patternType", "gray125")]);
    w.close("fill");
    w.open("fill", &[]);
    w.open("patternFill", &[("patternType", "solid")]);
    w.empty("fgColor", &[("rgb", "FFE6F4EA")]);
    w.empty("bgColor", &[("indexed", "64")]);
    w.close("patternFill");
    w.close("fill");
    w.open("fill", &[]);
    w.open("patternFill", &[("patternType", "solid")]);
    w.empty("fgColor", &[("rgb", "FFEEF2FF")]);
    w.empty("bgColor", &[("indexed", "64")]);
    w.close("patternFill");
    w.close("fill");
    w.close("fills");

    // Borders: 0 = none, 1 = subtle header bottom border
    w.open("borders", &[("count", "2")]);
    w.open("border", &[]);
    w.empty("left", &[]);
    w.empty("right", &[]);
    w.empty("top", &[]);
    w.empty("bottom", &[]);
    w.empty("diagonal", &[]);
    w.close("border");
    w.open("border", &[]);
    w.empty("left", &[]);
    w.empty("right", &[]);
    w.empty("top", &[]);
    w.open("bottom", &[("style", "thin")]);
    w.empty("color", &[("rgb", "FF94A3B8")]);
    w.close("bottom");
    w.empty("diagonal", &[]);
    w.close("border");
    w.close("borders");

    w.open("cellStyleXfs", &[("count", "1")]);
    w.empty(
        "xf",
        &[
            ("numFmtId", "0"),
            ("fontId", "0"),
            ("fillId", "0"),
            ("borderId", "0"),
        ],
    );
    w.close("cellStyleXfs");

    // 12 cellXfs matching `cell_style_index()`:
    // 0..4 = Regular (Auto, Fixed, Currency, Percent, Integer)
    // 5..9 = Bold    (Auto, Fixed, Currency, Percent, Integer)
    // 10   = Bold Header (tint fillId=2, borderId=1)
    // 11   = Accent Regular (tint fillId=3)
    let xfs: [(&str, &str, &str, &str); 12] = [
        ("0", "0", "0", "0"),
        ("2", "0", "0", "0"),
        ("164", "0", "0", "0"),
        ("165", "0", "0", "0"),
        ("3", "0", "0", "0"),
        ("0", "1", "0", "0"),
        ("2", "1", "0", "0"),
        ("164", "1", "0", "0"),
        ("165", "1", "0", "0"),
        ("3", "1", "0", "0"),
        ("0", "1", "2", "1"),
        ("0", "0", "3", "0"),
    ];
    w.open("cellXfs", &[("count", "12")]);
    for &(nf, fn_id, fill_id, brd_id) in &xfs {
        let mut attrs = vec![
            ("numFmtId", nf),
            ("fontId", fn_id),
            ("fillId", fill_id),
            ("borderId", brd_id),
            ("xfId", "0"),
        ];
        if nf != "0" {
            attrs.push(("applyNumberFormat", "1"));
        }
        if fn_id != "0" {
            attrs.push(("applyFont", "1"));
        }
        if fill_id != "0" {
            attrs.push(("applyFill", "1"));
        }
        if brd_id != "0" {
            attrs.push(("applyBorder", "1"));
        }
        w.empty("xf", &attrs);
    }
    w.close("cellXfs");

    w.open("cellStyles", &[("count", "1")]);
    w.empty(
        "cellStyle",
        &[("name", "Normal"), ("xfId", "0"), ("builtinId", "0")],
    );
    w.close("cellStyles");

    w.close("styleSheet");
    w.finish_bytes()
}

fn build_worksheet_xml(sheet: &Sheet, is_active: bool, sst: &mut SharedStrings) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("worksheet", &[("xmlns", NS_MAIN)]);

    let (used_r, used_c) = sheet.used_bounds();
    let dim_ref = if used_r == 0 || used_c == 0 {
        String::from("A1")
    } else {
        let end = CellAddr {
            col: used_c - 1,
            row: used_r - 1,
        }
        .format_a1();
        format!("A1:{end}")
    };
    w.empty("dimension", &[("ref", &dim_ref)]);

    w.open("sheetViews", &[]);
    if is_active {
        w.empty(
            "sheetView",
            &[("tabSelected", "1"), ("workbookViewId", "0")],
        );
    } else {
        w.empty("sheetView", &[("workbookViewId", "0")]);
    }
    w.close("sheetViews");

    w.open("sheetData", &[]);

    // BTreeMap<(row, col), Cell> iterates naturally in ascending row, then ascending col order!
    let mut current_row: Option<usize> = None;
    for (&(row, col), cell) in &sheet.cells {
        if cell.is_trivially_empty() {
            continue;
        }
        if current_row != Some(row) {
            if current_row.is_some() {
                w.close("row");
            }
            let r_str = (row + 1).to_string();
            w.open("row", &[("r", &r_str)]);
            current_row = Some(row);
        }

        let cell_ref = CellAddr { col, row }.format_a1();
        let style_str = cell_style_index(cell).to_string();

        if cell.is_formula() {
            let f_body = cell.raw.trim_start().strip_prefix('=').unwrap_or(&cell.raw);
            match &cell.value {
                CellValue::Num(n) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str)]);
                    w.elem_text("f", &[], f_body);
                    w.elem_text("v", &[], &format_xml_num(*n));
                    w.close("c");
                }
                CellValue::Text(s) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "str")]);
                    w.elem_text("f", &[], f_body);
                    w.elem_text("v", &[], s);
                    w.close("c");
                }
                CellValue::Bool(b) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "b")]);
                    w.elem_text("f", &[], f_body);
                    w.elem_text("v", &[], if *b { "1" } else { "0" });
                    w.close("c");
                }
                CellValue::Err(e) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "e")]);
                    w.elem_text("f", &[], f_body);
                    w.elem_text("v", &[], e.as_str());
                    w.close("c");
                }
                CellValue::Empty => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str)]);
                    w.elem_text("f", &[], f_body);
                    w.close("c");
                }
            }
        } else {
            match &cell.value {
                CellValue::Num(n) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str)]);
                    w.elem_text("v", &[], &format_xml_num(*n));
                    w.close("c");
                }
                CellValue::Text(s) => {
                    let sst_idx = sst.intern(s).to_string();
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "s")]);
                    w.elem_text("v", &[], &sst_idx);
                    w.close("c");
                }
                CellValue::Bool(b) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "b")]);
                    w.elem_text("v", &[], if *b { "1" } else { "0" });
                    w.close("c");
                }
                CellValue::Err(e) => {
                    w.open("c", &[("r", &cell_ref), ("s", &style_str), ("t", "e")]);
                    w.elem_text("v", &[], e.as_str());
                    w.close("c");
                }
                CellValue::Empty => {
                    // Style-only cell
                    w.empty("c", &[("r", &cell_ref), ("s", &style_str)]);
                }
            }
        }
    }
    if current_row.is_some() {
        w.close("row");
    }

    w.close("sheetData");
    w.close("worksheet");
    w.finish_bytes()
}

/// Serialize a multi-sheet `Workbook` into a valid ECMA-376 `.xlsx` ZIP package.
pub fn write_xlsx(wb: &Workbook) -> Vec<u8> {
    let sheet_count = wb.sheets.len().max(1);
    let mut sst = SharedStrings::new();

    let mut sheet_xmls: Vec<(String, Vec<u8>)> = Vec::with_capacity(sheet_count);
    for (i, sheet) in wb.sheets.iter().enumerate() {
        let xml = build_worksheet_xml(sheet, i == wb.active_sheet, &mut sst);
        sheet_xmls.push((format!("xl/worksheets/sheet{}.xml", i + 1), xml));
    }

    let content_types = build_content_types_xml(sheet_count);
    let root_rels = build_root_rels_xml();
    let core_props = build_core_props_xml();
    let workbook_xml = build_workbook_xml(wb);
    let workbook_rels = build_workbook_rels_xml(sheet_count);
    let styles_xml = build_styles_xml();
    let sst_xml = sst.to_xml();

    let mut entries: Vec<(&str, &[u8], ZipMethod)> = Vec::with_capacity(7 + sheet_xmls.len());
    entries.push(("[Content_Types].xml", &content_types, ZipMethod::Auto));
    entries.push(("_rels/.rels", &root_rels, ZipMethod::Auto));
    entries.push(("docProps/core.xml", &core_props, ZipMethod::Auto));
    entries.push(("xl/workbook.xml", &workbook_xml, ZipMethod::Auto));
    entries.push(("xl/_rels/workbook.xml.rels", &workbook_rels, ZipMethod::Auto));
    entries.push(("xl/styles.xml", &styles_xml, ZipMethod::Auto));
    entries.push(("xl/sharedStrings.xml", &sst_xml, ZipMethod::Auto));
    for (path, data) in &sheet_xmls {
        entries.push((path.as_str(), data.as_slice(), ZipMethod::Auto));
    }

    write_zip(&entries)
}

// ============================================================================
// 2. ECMA-376 OOXML `.xlsx` READER
// ============================================================================

#[derive(Debug, Clone, Copy, Default)]
struct ParsedXf {
    fmt: NumberFormat,
    bold: bool,
    align: TextAlign,
    tint: CellTint,
}

fn collect_si_text(elem: &XmlElem) -> String {
    let mut out = String::new();
    for ch in &elem.children {
        if let XmlNode::Elem(e) = ch {
            match e.local() {
                "t" => out.push_str(&e.text_content()),
                "r" => {
                    if let Some(t) = e.child("t") {
                        out.push_str(&t.text_content());
                    }
                }
                _ => {}
            }
        }
    }
    if out.is_empty() {
        elem.text_content()
    } else {
        out
    }
}

fn parse_shared_strings(xml_bytes: &[u8]) -> Vec<String> {
    let Ok(s) = core::str::from_utf8(xml_bytes) else {
        return Vec::new();
    };
    let Ok(root) = parse_xml(s) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for si in root.children_named("si") {
        out.push(collect_si_text(si));
    }
    out
}

fn classify_num_fmt(id: u32, custom_code: Option<&str>) -> NumberFormat {
    if let Some(code) = custom_code {
        if code.contains('%') {
            return NumberFormat::Percent;
        }
        if code.contains('$') || code.contains('₩') || code.contains('€') || code.contains('£') {
            return NumberFormat::Currency;
        }
        if code.contains('.') {
            return NumberFormat::Fixed;
        }
        if code.contains("#,##0") || code.contains("#,##") {
            return NumberFormat::Integer;
        }
    }
    match id {
        0 => NumberFormat::Auto,
        1 | 3 | 37 | 38 => NumberFormat::Integer,
        2 | 4 => NumberFormat::Fixed,
        5..=8 | 42 | 44 => NumberFormat::Currency,
        9 | 10 => NumberFormat::Percent,
        _ => NumberFormat::Auto,
    }
}

fn parse_styles(xml_bytes: &[u8]) -> Vec<ParsedXf> {
    let Ok(s) = core::str::from_utf8(xml_bytes) else {
        return Vec::new();
    };
    let Ok(root) = parse_xml(s) else {
        return Vec::new();
    };

    let mut custom_fmts: BTreeMap<u32, String> = BTreeMap::new();
    if let Some(nfs) = root.child("numFmts") {
        for nf in nfs.children_named("numFmt") {
            if let (Some(id_s), Some(code)) = (nf.attr("numFmtId"), nf.attr("formatCode")) {
                if let Ok(id) = id_s.parse::<u32>() {
                    custom_fmts.insert(id, String::from(code));
                }
            }
        }
    }

    let mut font_bold: Vec<bool> = Vec::new();
    if let Some(fonts) = root.child("fonts") {
        for f in fonts.children_named("font") {
            let bold = f
                .child("b")
                .map(|b| b.attr("val") != Some("0") && b.attr("val") != Some("false"))
                .unwrap_or(false);
            font_bold.push(bold);
        }
    }

    let mut fill_tint: Vec<CellTint> = Vec::new();
    if let Some(fills) = root.child("fills") {
        for fill in fills.children_named("fill") {
            let tint = if let Some(pf) = fill.child("patternFill") {
                if pf.attr("patternType") == Some("solid") {
                    let rgb = pf
                        .child("fgColor")
                        .and_then(|c| c.attr("rgb"))
                        .unwrap_or("");
                    if rgb.eq_ignore_ascii_case("FFE6F4EA") {
                        CellTint::Header
                    } else if !rgb.is_empty() {
                        CellTint::Accent
                    } else {
                        CellTint::None
                    }
                } else {
                    CellTint::None
                }
            } else {
                CellTint::None
            };
            fill_tint.push(tint);
        }
    }

    let mut xfs = Vec::new();
    if let Some(cxfs) = root.child("cellXfs") {
        for xf in cxfs.children_named("xf") {
            let nf_id = xf
                .attr("numFmtId")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            let font_id = xf
                .attr("fontId")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let fill_id = xf
                .attr("fillId")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let align = xf
                .child("alignment")
                .and_then(|a| a.attr("horizontal"))
                .map(|h| match h {
                    "left" => TextAlign::Left,
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    _ => TextAlign::Auto,
                })
                .unwrap_or(TextAlign::Auto);
            let fmt = classify_num_fmt(nf_id, custom_fmts.get(&nf_id).map(|s| s.as_str()));
            let bold = font_bold.get(font_id).copied().unwrap_or(false);
            let tint = fill_tint.get(fill_id).copied().unwrap_or(CellTint::None);
            xfs.push(ParsedXf {
                fmt,
                bold,
                align,
                tint,
            });
        }
    }
    xfs
}

fn normalize_xl_target(target: &str) -> String {
    let clean = target.trim().replace('\\', "/");
    if let Some(stripped) = clean.strip_prefix('/') {
        String::from(stripped)
    } else if clean.starts_with("xl/") {
        clean
    } else {
        format!("xl/{clean}")
    }
}

fn clean_excel_formula(f: &str) -> String {
    let trimmed = f.trim().strip_prefix('=').unwrap_or(f.trim());
    let cleaned = trimmed.replace("_xlfn.", "");
    format!("={cleaned}")
}

/// Parse an ECMA-376 `.xlsx` ZIP package created by Excel, LibreOffice, `openpyxl`, or GridStudio.
pub fn parse_xlsx(bytes: &[u8]) -> Result<Workbook, String> {
    let entries = parse_zip(bytes)?;

    let sst = zip_find(&entries, "xl/sharedStrings.xml")
        .map(parse_shared_strings)
        .unwrap_or_default();
    let xfs = zip_find(&entries, "xl/styles.xml")
        .map(parse_styles)
        .unwrap_or_default();

    // Parse xl/_rels/workbook.xml.rels -> rId => target path
    let mut rel_map: BTreeMap<String, String> = BTreeMap::new();
    if let Some(rels_bytes) = zip_find(&entries, "xl/_rels/workbook.xml.rels") {
        if let Ok(rels_str) = core::str::from_utf8(rels_bytes) {
            if let Ok(rels_root) = parse_xml(rels_str) {
                for rel in rels_root.children_named("Relationship") {
                    if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                        rel_map.insert(String::from(id), normalize_xl_target(target));
                    }
                }
            }
        }
    }

    // Parse xl/workbook.xml
    let wb_bytes = zip_find(&entries, "xl/workbook.xml")
        .ok_or_else(|| String::from("XLSX missing xl/workbook.xml"))?;
    let wb_str = core::str::from_utf8(wb_bytes)
        .map_err(|_| String::from("XLSX workbook.xml invalid UTF-8"))?;
    let wb_root = parse_xml(wb_str)?;

    let mut active_tab = 0usize;
    if let Some(bv) = wb_root.child("bookViews").and_then(|v| v.child("workbookView")) {
        if let Some(at) = bv.attr("activeTab").and_then(|s| s.parse::<usize>().ok()) {
            active_tab = at;
        }
    }

    let mut sheet_defs: Vec<(String, String)> = Vec::new();
    if let Some(sheets_el) = wb_root.child("sheets") {
        for (idx, sh) in sheets_el.children_named("sheet").enumerate() {
            let name = sh
                .attr("name")
                .map(String::from)
                .unwrap_or_else(|| format!("Sheet{}", idx + 1));
            let rid = sh.attr("r:id").or_else(|| sh.attr("id")).unwrap_or("");
            let path = rel_map
                .get(rid)
                .cloned()
                .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", idx + 1));
            sheet_defs.push((name, path));
        }
    }
    if sheet_defs.is_empty() {
        return Err(String::from("XLSX contains no worksheets"));
    }

    let mut wb = Workbook::empty();
    wb.sheets.clear();

    for (name, path) in sheet_defs {
        let mut sheet = Sheet::new(name);
        if let Some(ws_bytes) = zip_find(&entries, &path) {
            let ws_str = core::str::from_utf8(ws_bytes)
                .map_err(|_| format!("Worksheet {path} invalid UTF-8"))?;
            let ws_root = parse_xml(ws_str)?;
            if let Some(sd) = ws_root.child("sheetData") {
                let mut seq_row = 0usize;
                for row_el in sd.children_named("row") {
                    let row_idx = row_el
                        .attr("r")
                        .and_then(|s| s.parse::<usize>().ok())
                        .map(|n| n.saturating_sub(1))
                        .unwrap_or(seq_row);
                    seq_row = row_idx + 1;
                    let mut seq_col = 0usize;

                    for c_el in row_el.children_named("c") {
                        let (col, row) = if let Some(r_attr) = c_el.attr("r") {
                            if let Some(addr) = CellAddr::parse_a1(r_attr) {
                                (addr.col, addr.row)
                            } else {
                                (seq_col, row_idx)
                            }
                        } else {
                            (seq_col, row_idx)
                        };
                        seq_col = col + 1;

                        let style_idx = c_el
                            .attr("s")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(0);
                        let xf = xfs.get(style_idx).copied().unwrap_or_default();

                        let ctype = c_el.attr("t").unwrap_or("");
                        let f_el = c_el.child("f");
                        let v_text = c_el.child("v").map(|v| v.text_content());

                        let raw = if let Some(fe) = f_el {
                            let ftxt = fe.text_content();
                            if !ftxt.trim().is_empty() {
                                clean_excel_formula(&ftxt)
                            } else {
                                v_text.unwrap_or_default()
                            }
                        } else {
                            match ctype {
                                "s" => v_text
                                    .and_then(|vs| vs.trim().parse::<usize>().ok())
                                    .and_then(|idx| sst.get(idx).cloned())
                                    .unwrap_or_default(),
                                "inlineStr" => c_el
                                    .child("is")
                                    .map(collect_si_text)
                                    .unwrap_or_default(),
                                "b" => match v_text.as_deref().map(str::trim) {
                                    Some("1") | Some("true") | Some("TRUE") => String::from("TRUE"),
                                    _ => String::from("FALSE"),
                                },
                                "str" | "e" => v_text.unwrap_or_default(),
                                _ => v_text.unwrap_or_default(),
                            }
                        };

                        if !raw.is_empty() || xf.bold || xf.fmt != NumberFormat::Auto {
                            sheet.set_raw(col, row, raw);
                            if let Some(cell) = sheet.cells.get_mut(&(row, col)) {
                                cell.fmt = xf.fmt;
                                cell.bold = xf.bold;
                                cell.align = xf.align;
                                cell.tint = xf.tint;
                            }
                        }
                    }
                }
            }
        }
        wb.sheets.push(sheet);
    }

    wb.active_sheet = active_tab.min(wb.sheets.len().saturating_sub(1));
    wb.recalc_all();
    wb.dirty = false;
    Ok(wb)
}

// ============================================================================
// 3. RFC 4180 CSV / TSV READER & WRITER
// ============================================================================

/// Export a sheet to RFC 4180 CSV (delimiter `,`) or TSV (delimiter `\t`).
pub fn export_delimited(sheet: &Sheet, delimiter: char) -> String {
    let (used_r, used_c) = sheet.used_bounds();
    if used_r == 0 || used_c == 0 {
        return String::new();
    }
    let mut out = String::new();
    for r in 0..used_r {
        for c in 0..used_c {
            if c > 0 {
                out.push(delimiter);
            }
            let val = match sheet.value_at(c, r) {
                CellValue::Num(n) => format_number_general(n),
                other => other.to_plain_string(),
            };
            if val.contains(delimiter)
                || val.contains('"')
                || val.contains('\n')
                || val.contains('\r')
            {
                out.push('"');
                for ch in val.chars() {
                    if ch == '"' {
                        out.push('"');
                    }
                    out.push(ch);
                }
                out.push('"');
            } else {
                out.push_str(&val);
            }
        }
        out.push_str("\r\n");
    }
    out
}

/// Parse an RFC 4180 CSV or TSV string into a `Sheet`.
pub fn parse_delimited(name: &str, input: &str, delimiter: char) -> Sheet {
    let text = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut sheet = Sheet::new(name);
    let mut row = 0usize;
    let mut col = 0usize;
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            if !field.is_empty() {
                sheet.set_raw(col, row, core::mem::take(&mut field));
            }
            col += 1;
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if !field.is_empty() {
                sheet.set_raw(col, row, core::mem::take(&mut field));
            }
            if col > 0 || !sheet.cells.range((row, 0)..=(row, usize::MAX)).next().is_none() {
                row += 1;
            }
            col = 0;
        } else {
            field.push(ch);
        }
    }
    if !field.is_empty() {
        sheet.set_raw(col, row, field);
    }
    sheet
}

// ============================================================================
// 4. A4 PDF 1.4 MULTI-SHEET TABLE + CHART REPORT EXPORT
// ============================================================================

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            if max_chars > 2 {
                out.pop();
                out.push_str("..");
            }
            break;
        }
        if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            out.push(ch);
        } else {
            out.push('?');
        }
    }
    out
}

/// Export all sheets of a `Workbook` into a clean A4 PDF 1.4 report using `studio_io::PdfDoc`.
pub fn export_pdf(wb: &Workbook) -> Vec<u8> {
    let mut doc = PdfDoc::new("GridStudio Pro Report");
    doc.author = String::from("GridStudio Pro (FreeModOS)");

    let emerald = PdfColor::rgb(21, 128, 61);
    let header_bg = PdfColor::rgb(230, 244, 234);
    let zebra_bg = PdfColor::rgb(248, 250, 252);
    let border_col = PdfColor::rgb(203, 213, 225);
    let ink = PdfColor::rgb(15, 23, 42);
    let muted = PdfColor::rgb(100, 116, 139);
    let white = PdfColor::rgb(255, 255, 255);
    let chart_palette = [
        PdfColor::rgb(21, 128, 61),
        PdfColor::rgb(2, 132, 199),
        PdfColor::rgb(217, 119, 6),
        PdfColor::rgb(124, 58, 237),
        PdfColor::rgb(225, 29, 72),
        PdfColor::rgb(13, 148, 136),
    ];

    for (si, sheet) in wb.sheets.iter().enumerate() {
        let mut page = PdfPage::a4();
        // Top header banner
        page.fill_rect(36, 32, 523, 46, emerald);
        page.draw_text(
            48,
            54,
            16,
            PdfFont::HelveticaBold,
            white,
            &format!("GridStudio Pro - {}", truncate_ascii(&sheet.name, 42)),
        );
        let (used_r, used_c) = sheet.used_bounds();
        page.draw_text(
            48,
            70,
            9,
            PdfFont::Helvetica,
            PdfColor::rgb(209, 250, 229),
            &format!(
                "Sheet {} of {} | {} rows x {} cols | ECMA-376 Excel Formula Engine",
                si + 1,
                wb.sheets.len(),
                used_r,
                used_c
            ),
        );

        let show_cols = used_c.clamp(1, 8);
        let show_rows = used_r.min(26);
        let table_x = 36;
        let table_y = 94;
        let table_w = 523;
        let col_w = table_w / (show_cols as i32);
        let row_h = 19;

        for r in 0..show_rows {
            let y = table_y + (r as i32) * row_h;
            if r == 0 {
                page.fill_rect(table_x, y, col_w * (show_cols as i32), row_h, header_bg);
            } else if r % 2 == 0 {
                page.fill_rect(table_x, y, col_w * (show_cols as i32), row_h, zebra_bg);
            }
            for c in 0..show_cols {
                let x = table_x + (c as i32) * col_w;
                page.stroke_rect(x, y, col_w, row_h, border_col, 4);
                let txt = sheet.display_at(c, r);
                let max_ch = ((col_w - 8) / 5).max(4) as usize;
                let clipped = truncate_ascii(&txt, max_ch);
                let bold = sheet.cell(c, r).map(|ce| ce.bold).unwrap_or(false) || r == 0;
                let font = if bold {
                    PdfFont::HelveticaBold
                } else {
                    PdfFont::Helvetica
                };
                page.draw_text(x + 4, y + 13, 8, font, ink, &clipped);
            }
        }

        // Vector summary bar chart if sheet has chartable numeric data
        let (chart_title, pts) = sheet.extract_chart_series();
        let chart_top = table_y + (show_rows as i32) * row_h + 24;
        if !pts.is_empty() && chart_top + 150 < 810 {
            page.draw_text(
                table_x,
                chart_top,
                11,
                PdfFont::HelveticaBold,
                ink,
                &format!("Chart: {}", truncate_ascii(&chart_title, 54)),
            );
            let box_y = chart_top + 10;
            let box_h = 128;
            page.fill_rect(table_x, box_y, table_w, box_h, PdfColor::rgb(250, 252, 251));
            page.stroke_rect(table_x, box_y, table_w, box_h, border_col, 6);

            let max_abs = pts
                .iter()
                .map(|(_, v)| fabs(*v))
                .fold(0.0_f64, |a, b| if b > a { b } else { a })
                .max(1.0);
            let n = pts.len().min(8);
            let slot_w = (table_w - 24) / (n as i32).max(1);
            let bar_w = (slot_w - 14).clamp(12, 48);
            let base_y = box_y + box_h - 24;
            let max_bar_h = box_h - 44;
            page.draw_line(table_x + 10, base_y, table_x + table_w - 10, base_y, border_col, 6);

            for (i, (lbl, val)) in pts.iter().take(n).enumerate() {
                let bh = ((fabs(*val) / max_abs) * (max_bar_h as f64)) as i32;
                let bh = bh.max(3);
                let bx = table_x + 12 + (i as i32) * slot_w + (slot_w - bar_w) / 2;
                let by = base_y - bh;
                let col = chart_palette[i % chart_palette.len()];
                page.fill_rect(bx, by, bar_w, bh, col);
                page.draw_text(
                    bx,
                    base_y + 12,
                    7,
                    PdfFont::Helvetica,
                    muted,
                    &truncate_ascii(lbl, 10),
                );
                page.draw_text(
                    bx,
                    by - 3,
                    7,
                    PdfFont::HelveticaBold,
                    ink,
                    &truncate_ascii(&format_number_general(*val), 9),
                );
            }
        }

        // Footer
        let stats = sheet.column_stats(sheet.cursor_col);
        page.draw_line(36, 814, 559, 814, border_col, 5);
        page.draw_text(
            36,
            828,
            8,
            PdfFont::Helvetica,
            muted,
            &format!(
                "GridStudio Pro (MIT) | Col Stats: SUM={}  AVG={}  MIN={}  MAX={}  COUNT={}",
                format_number_general(stats.sum),
                format_number_general(stats.avg),
                format_number_general(stats.min),
                format_number_general(stats.max),
                stats.count
            ),
        );

        doc.add_page(page);
    }

    doc.finish()
}
