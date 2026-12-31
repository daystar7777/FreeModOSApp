//! ECMA-376 OOXML (`.docx`) Reader & Writer, Markdown (`.md`) Import/Export,
//! Plain Text (`.txt`) Import/Export, and Multi-page A4 PDF 1.4 Exporter.
//!
//! 100% original MIT-licensed `no_std + alloc` implementation built atop `studio-io`
//! with strictly heap-allocated buffers safe for FreeModOS's 64 KiB bare-metal stack.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use studio_io::{
    parse_xml, parse_zip, write_zip, zip_find, PdfColor, PdfDoc, PdfFont, PdfPage, XmlElem,
    XmlNode, XmlWriter, ZipEntry, ZipMethod,
};

use crate::model::{Align, DocBlock, Document, ParaStyle, Paragraph, RunFormat, TableBlock, TextRun};

const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_CP: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";
const NS_DCTERMS: &str = "http://purl.org/dc/terms/";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

const REL_OFFICE_DOC: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_CORE_PROPS: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const REL_STYLES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const REL_NUMBERING: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
const REL_HEADER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
const REL_FOOTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";

// ===========================================================================
// OOXML .docx Writer
// ===========================================================================

fn build_content_types(has_header: bool, has_footer: bool) -> Vec<u8> {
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
            ("PartName", "/word/document.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/word/styles.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/word/numbering.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
            ),
        ],
    );
    if has_header {
        w.empty(
            "Override",
            &[
                ("PartName", "/word/header1.xml"),
                (
                    "ContentType",
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml",
                ),
            ],
        );
    }
    if has_footer {
        w.empty(
            "Override",
            &[
                ("PartName", "/word/footer1.xml"),
                (
                    "ContentType",
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
                ),
            ],
        );
    }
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

fn build_root_rels() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_OFFICE_DOC),
            ("Target", "word/document.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId2"),
            ("Type", REL_CORE_PROPS),
            ("Target", "docProps/core.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn build_doc_rels(has_header: bool, has_footer: bool) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_STYLES),
            ("Target", "styles.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId2"),
            ("Type", REL_NUMBERING),
            ("Target", "numbering.xml"),
        ],
    );
    if has_header {
        w.empty(
            "Relationship",
            &[
                ("Id", "rId3"),
                ("Type", REL_HEADER),
                ("Target", "header1.xml"),
            ],
        );
    }
    if has_footer {
        w.empty(
            "Relationship",
            &[
                ("Id", "rId4"),
                ("Type", REL_FOOTER),
                ("Target", "footer1.xml"),
            ],
        );
    }
    w.close("Relationships");
    w.finish_bytes()
}

fn build_styles_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("w:styles", &[("xmlns:w", NS_W)]);

    // Document defaults
    w.open("w:docDefaults", &[]);
    w.open("w:rPrDefault", &[]);
    w.open("w:rPr", &[]);
    w.empty(
        "w:rFonts",
        &[
            ("w:ascii", "Calibri"),
            ("w:hAnsi", "Calibri"),
            ("w:eastAsia", "Malgun Gothic"),
            ("w:cs", "Calibri"),
        ],
    );
    w.empty("w:sz", &[("w:val", "22")]);
    w.empty("w:szCs", &[("w:val", "22")]);
    w.close("w:rPr");
    w.close("w:rPrDefault");
    w.open("w:pPrDefault", &[]);
    w.open("w:pPr", &[]);
    w.empty("w:spacing", &[("w:after", "120"), ("w:line", "276"), ("w:lineRule", "auto")]);
    w.close("w:pPr");
    w.close("w:pPrDefault");
    w.close("w:docDefaults");

    // Normal
    w.open(
        "w:style",
        &[
            ("w:type", "paragraph"),
            ("w:default", "1"),
            ("w:styleId", "Normal"),
        ],
    );
    w.empty("w:name", &[("w:val", "Normal")]);
    w.empty("w:qFormat", &[]);
    w.close("w:style");

    // Heading 1..3
    let headings = [
        ("Heading1", "heading 1", "0", "240", "120", "1D4ED8", "40"),
        ("Heading2", "heading 2", "1", "200", "80", "1E40AF", "32"),
        ("Heading3", "heading 3", "2", "160", "60", "334155", "26"),
    ];
    for (sid, name, lvl, before, after, color, sz) in headings {
        w.open("w:style", &[("w:type", "paragraph"), ("w:styleId", sid)]);
        w.empty("w:name", &[("w:val", name)]);
        w.empty("w:basedOn", &[("w:val", "Normal")]);
        w.empty("w:next", &[("w:val", "Normal")]);
        w.empty("w:qFormat", &[]);
        w.open("w:pPr", &[]);
        w.empty("w:keepNext", &[]);
        w.empty("w:spacing", &[("w:before", before), ("w:after", after)]);
        w.empty("w:outlineLvl", &[("w:val", lvl)]);
        w.close("w:pPr");
        w.open("w:rPr", &[]);
        w.empty("w:b", &[]);
        w.empty("w:color", &[("w:val", color)]);
        w.empty("w:sz", &[("w:val", sz)]);
        w.empty("w:szCs", &[("w:val", sz)]);
        w.close("w:rPr");
        w.close("w:style");
    }

    // Quote
    w.open("w:style", &[("w:type", "paragraph"), ("w:styleId", "Quote")]);
    w.empty("w:name", &[("w:val", "Quote")]);
    w.empty("w:basedOn", &[("w:val", "Normal")]);
    w.empty("w:qFormat", &[]);
    w.open("w:pPr", &[]);
    w.empty("w:ind", &[("w:left", "480"), ("w:right", "240")]);
    w.open("w:pBdr", &[]);
    w.empty(
        "w:left",
        &[
            ("w:val", "single"),
            ("w:sz", "18"),
            ("w:space", "12"),
            ("w:color", "3B82F6"),
        ],
    );
    w.close("w:pBdr");
    w.close("w:pPr");
    w.open("w:rPr", &[]);
    w.empty("w:i", &[]);
    w.empty("w:color", &[("w:val", "475569")]);
    w.close("w:rPr");
    w.close("w:style");

    // ListBullet
    w.open("w:style", &[("w:type", "paragraph"), ("w:styleId", "ListBullet")]);
    w.empty("w:name", &[("w:val", "List Bullet")]);
    w.empty("w:basedOn", &[("w:val", "Normal")]);
    w.open("w:pPr", &[]);
    w.open("w:numPr", &[]);
    w.empty("w:ilvl", &[("w:val", "0")]);
    w.empty("w:numId", &[("w:val", "1")]);
    w.close("w:numPr");
    w.close("w:pPr");
    w.close("w:style");

    // ListNumber
    w.open("w:style", &[("w:type", "paragraph"), ("w:styleId", "ListNumber")]);
    w.empty("w:name", &[("w:val", "List Number")]);
    w.empty("w:basedOn", &[("w:val", "Normal")]);
    w.open("w:pPr", &[]);
    w.open("w:numPr", &[]);
    w.empty("w:ilvl", &[("w:val", "0")]);
    w.empty("w:numId", &[("w:val", "2")]);
    w.close("w:numPr");
    w.close("w:pPr");
    w.close("w:style");

    // CodeBlock
    w.open("w:style", &[("w:type", "paragraph"), ("w:styleId", "CodeBlock")]);
    w.empty("w:name", &[("w:val", "CodeBlock")]);
    w.empty("w:basedOn", &[("w:val", "Normal")]);
    w.open("w:pPr", &[]);
    w.empty(
        "w:shd",
        &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", "F1F5F9")],
    );
    w.empty("w:ind", &[("w:left", "240"), ("w:right", "240")]);
    w.close("w:pPr");
    w.open("w:rPr", &[]);
    w.empty(
        "w:rFonts",
        &[
            ("w:ascii", "Consolas"),
            ("w:hAnsi", "Consolas"),
            ("w:cs", "Consolas"),
        ],
    );
    w.empty("w:color", &[("w:val", "0F172A")]);
    w.empty("w:sz", &[("w:val", "20")]);
    w.empty("w:szCs", &[("w:val", "20")]);
    w.close("w:rPr");
    w.close("w:style");

    // Default TableGrid style
    w.open(
        "w:style",
        &[
            ("w:type", "table"),
            ("w:default", "1"),
            ("w:styleId", "TableGrid"),
        ],
    );
    w.empty("w:name", &[("w:val", "Table Grid")]);
    w.open("w:tblPr", &[]);
    w.open("w:tblBorders", &[]);
    for edge in ["w:top", "w:left", "w:bottom", "w:right", "w:insideH", "w:insideV"] {
        w.empty(
            edge,
            &[
                ("w:val", "single"),
                ("w:sz", "4"),
                ("w:space", "0"),
                ("w:color", "CBD5E1"),
            ],
        );
    }
    w.close("w:tblBorders");
    w.close("w:tblPr");
    w.close("w:style");

    w.close("w:styles");
    w.finish_bytes()
}

fn build_numbering_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("w:numbering", &[("xmlns:w", NS_W)]);

    // Abstract 0: Bulleted list
    w.open("w:abstractNum", &[("w:abstractNumId", "0")]);
    w.open("w:lvl", &[("w:ilvl", "0")]);
    w.empty("w:start", &[("w:val", "1")]);
    w.empty("w:numFmt", &[("w:val", "bullet")]);
    w.empty("w:lvlText", &[("w:val", "\u{2022}")]);
    w.empty("w:lvlJc", &[("w:val", "left")]);
    w.open("w:pPr", &[]);
    w.empty("w:ind", &[("w:left", "720"), ("w:hanging", "360")]);
    w.close("w:pPr");
    w.close("w:lvl");
    w.close("w:abstractNum");

    // Abstract 1: Decimal numbered list
    w.open("w:abstractNum", &[("w:abstractNumId", "1")]);
    w.open("w:lvl", &[("w:ilvl", "0")]);
    w.empty("w:start", &[("w:val", "1")]);
    w.empty("w:numFmt", &[("w:val", "decimal")]);
    w.empty("w:lvlText", &[("w:val", "%1.")]);
    w.empty("w:lvlJc", &[("w:val", "left")]);
    w.open("w:pPr", &[]);
    w.empty("w:ind", &[("w:left", "720"), ("w:hanging", "360")]);
    w.close("w:pPr");
    w.close("w:lvl");
    w.close("w:abstractNum");

    // Concrete num 1 -> bullet, num 2 -> decimal
    w.open("w:num", &[("w:numId", "1")]);
    w.empty("w:abstractNumId", &[("w:val", "0")]);
    w.close("w:num");

    w.open("w:num", &[("w:numId", "2")]);
    w.empty("w:abstractNumId", &[("w:val", "1")]);
    w.close("w:num");

    w.close("w:numbering");
    w.finish_bytes()
}

fn build_core_xml(doc: &Document) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "cp:coreProperties",
        &[
            ("xmlns:cp", NS_CP),
            ("xmlns:dc", NS_DC),
            ("xmlns:dcterms", NS_DCTERMS),
            ("xmlns:xsi", NS_XSI),
        ],
    );
    w.elem_text("dc:title", &[], &doc.title);
    w.elem_text("dc:subject", &[], &doc.subject);
    w.elem_text("dc:creator", &[], &doc.author);
    w.close("cp:coreProperties");
    w.finish_bytes()
}

fn build_header_or_footer_xml(root_tag: &str, text: &str) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(root_tag, &[("xmlns:w", NS_W)]);
    w.open("w:p", &[]);
    w.open("w:pPr", &[]);
    w.empty("w:jc", &[("w:val", "right")]);
    w.close("w:pPr");
    w.open("w:r", &[]);
    w.open("w:rPr", &[]);
    w.empty("w:color", &[("w:val", "64748B")]);
    w.empty("w:sz", &[("w:val", "18")]);
    w.close("w:rPr");
    w.elem_text("w:t", &[("xml:space", "preserve")], text);
    w.close("w:r");
    w.close("w:p");
    w.close(root_tag);
    w.finish_bytes()
}

fn write_run_text_elements(w: &mut XmlWriter, text: &str) {
    let mut seg_start = 0usize;
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\t' || b == b'\n' {
            if i > seg_start {
                w.elem_text("w:t", &[("xml:space", "preserve")], &text[seg_start..i]);
            }
            if b == b'\t' {
                w.empty("w:tab", &[]);
            } else {
                w.empty("w:br", &[]);
            }
            i += 1;
            seg_start = i;
        } else {
            i += 1;
        }
    }
    if seg_start < bytes.len() {
        w.elem_text("w:t", &[("xml:space", "preserve")], &text[seg_start..]);
    }
}

fn build_document_xml(doc: &Document, has_header: bool, has_footer: bool) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("w:document", &[("xmlns:w", NS_W), ("xmlns:r", NS_R)]);
    w.open("w:body", &[]);

    for block in &doc.blocks {
        match block {
            DocBlock::Paragraph(p) => {
                w.open("w:p", &[]);
                w.open("w:pPr", &[]);
                w.empty("w:pStyle", &[("w:val", p.style.docx_style_id())]);
                match p.style {
                    ParaStyle::Bullet => {
                        w.open("w:numPr", &[]);
                        w.empty("w:ilvl", &[("w:val", "0")]);
                        w.empty("w:numId", &[("w:val", "1")]);
                        w.close("w:numPr");
                    }
                    ParaStyle::Numbered => {
                        w.open("w:numPr", &[]);
                        w.empty("w:ilvl", &[("w:val", "0")]);
                        w.empty("w:numId", &[("w:val", "2")]);
                        w.close("w:numPr");
                    }
                    _ => {}
                }
                w.empty("w:jc", &[("w:val", p.align.docx_val())]);
                w.close("w:pPr");

                let sz_str = format!("{}", p.style.docx_half_pt());
                for run in &p.runs {
                    if run.text.is_empty() && p.runs.len() > 1 {
                        continue;
                    }
                    w.open("w:r", &[]);
                    let has_rpr = run.bold
                        || run.italic
                        || run.underline
                        || run.color_xrgb.is_some()
                        || p.style != ParaStyle::Normal;
                    if has_rpr {
                        w.open("w:rPr", &[]);
                        if run.bold {
                            w.empty("w:b", &[]);
                        }
                        if run.italic {
                            w.empty("w:i", &[]);
                        }
                        if run.underline {
                            w.empty("w:u", &[("w:val", "single")]);
                        }
                        if let Some(c) = run.color_xrgb {
                            let hex = format!("{:06X}", c & 0x00FF_FFFF);
                            w.empty("w:color", &[("w:val", &hex)]);
                        }
                        w.empty("w:sz", &[("w:val", &sz_str)]);
                        w.empty("w:szCs", &[("w:val", &sz_str)]);
                        w.close("w:rPr");
                    }
                    if !run.text.is_empty() {
                        write_run_text_elements(&mut w, &run.text);
                    }
                    w.close("w:r");
                }
                w.close("w:p");
            }
            DocBlock::Table(tbl) => {
                let cols = tbl.col_count().max(1);
                let total_w: usize = 9360;
                let col_w = (total_w / cols).max(600);
                let col_w_str = format!("{col_w}");

                w.open("w:tbl", &[]);
                w.open("w:tblPr", &[]);
                w.empty("w:tblStyle", &[("w:val", "TableGrid")]);
                w.empty("w:tblW", &[("w:w", "9360"), ("w:type", "dxa")]);
                w.open("w:tblBorders", &[]);
                for edge in ["w:top", "w:left", "w:bottom", "w:right", "w:insideH", "w:insideV"] {
                    w.empty(
                        edge,
                        &[
                            ("w:val", "single"),
                            ("w:sz", "4"),
                            ("w:space", "0"),
                            ("w:color", "CBD5E1"),
                        ],
                    );
                }
                w.close("w:tblBorders");
                w.open("w:tblCellMar", &[]);
                w.empty("w:top", &[("w:w", "80"), ("w:type", "dxa")]);
                w.empty("w:left", &[("w:w", "120"), ("w:type", "dxa")]);
                w.empty("w:bottom", &[("w:w", "80"), ("w:type", "dxa")]);
                w.empty("w:right", &[("w:w", "120"), ("w:type", "dxa")]);
                w.close("w:tblCellMar");
                w.close("w:tblPr");

                w.open("w:tblGrid", &[]);
                for _ in 0..cols {
                    w.empty("w:gridCol", &[("w:w", &col_w_str)]);
                }
                w.close("w:tblGrid");

                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    let is_hdr = tbl.header_row && r_idx == 0;
                    w.open("w:tr", &[]);
                    if is_hdr {
                        w.open("w:trPr", &[]);
                        w.empty("w:tblHeader", &[]);
                        w.close("w:trPr");
                    }
                    for c_idx in 0..cols {
                        let cell_txt = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                        w.open("w:tc", &[]);
                        w.open("w:tcPr", &[]);
                        w.empty("w:tcW", &[("w:w", &col_w_str), ("w:type", "dxa")]);
                        if is_hdr {
                            w.empty(
                                "w:shd",
                                &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", "E2E8F0")],
                            );
                        }
                        w.close("w:tcPr");

                        for line in cell_txt.split('\n') {
                            w.open("w:p", &[]);
                            w.open("w:r", &[]);
                            if is_hdr {
                                w.open("w:rPr", &[]);
                                w.empty("w:b", &[]);
                                w.close("w:rPr");
                            }
                            if !line.is_empty() {
                                write_run_text_elements(&mut w, line);
                            }
                            w.close("w:r");
                            w.close("w:p");
                        }
                        w.close("w:tc");
                    }
                    w.close("w:tr");
                }
                w.close("w:tbl");
            }
            DocBlock::PageBreak => {
                w.open("w:p", &[]);
                w.open("w:r", &[]);
                w.empty("w:br", &[("w:type", "page")]);
                w.close("w:r");
                w.close("w:p");
            }
        }
    }

    // Section properties (A4: 11906 x 16838 dxa)
    w.open("w:sectPr", &[]);
    if has_header {
        w.empty(
            "w:headerReference",
            &[("w:type", "default"), ("r:id", "rId3")],
        );
    }
    if has_footer {
        w.empty(
            "w:footerReference",
            &[("w:type", "default"), ("r:id", "rId4")],
        );
    }
    w.empty("w:pgSz", &[("w:w", "11906"), ("w:h", "16838")]);
    w.empty(
        "w:pgMar",
        &[
            ("w:top", "1440"),
            ("w:right", "1440"),
            ("w:bottom", "1440"),
            ("w:left", "1440"),
            ("w:header", "720"),
            ("w:footer", "720"),
            ("w:gutter", "0"),
        ],
    );
    w.close("w:sectPr");

    w.close("w:body");
    w.close("w:document");
    w.finish_bytes()
}

/// Serialize a `Document` into a standards-compliant ECMA-376 `.docx` ZIP package.
pub fn write_docx(doc: &Document) -> Vec<u8> {
    let has_header = !doc.header_text.trim().is_empty();
    let has_footer = !doc.footer_text.trim().is_empty();

    let ct = build_content_types(has_header, has_footer);
    let root_rels = build_root_rels();
    let doc_rels = build_doc_rels(has_header, has_footer);
    let styles = build_styles_xml();
    let numbering = build_numbering_xml();
    let core = build_core_xml(doc);
    let document = build_document_xml(doc, has_header, has_footer);

    let header_xml = if has_header {
        Some(build_header_or_footer_xml("w:hdr", &doc.header_text))
    } else {
        None
    };
    let footer_xml = if has_footer {
        Some(build_header_or_footer_xml("w:ftr", &doc.footer_text))
    } else {
        None
    };

    let mut entries: Vec<(&str, &[u8], ZipMethod)> = Vec::with_capacity(9);
    entries.push(("[Content_Types].xml", &ct, ZipMethod::Auto));
    entries.push(("_rels/.rels", &root_rels, ZipMethod::Auto));
    entries.push(("word/_rels/document.xml.rels", &doc_rels, ZipMethod::Auto));
    entries.push(("word/styles.xml", &styles, ZipMethod::Auto));
    entries.push(("word/numbering.xml", &numbering, ZipMethod::Auto));
    if let Some(ref h) = header_xml {
        entries.push(("word/header1.xml", h, ZipMethod::Auto));
    }
    if let Some(ref f) = footer_xml {
        entries.push(("word/footer1.xml", f, ZipMethod::Auto));
    }
    entries.push(("word/document.xml", &document, ZipMethod::Auto));
    entries.push(("docProps/core.xml", &core, ZipMethod::Auto));

    write_zip(&entries)
}

// ===========================================================================
// OOXML .docx Reader
// ===========================================================================

struct StyleMeta {
    id: String,
    name: String,
    outline_lvl: Option<u8>,
    num_id: Option<String>,
}

struct NumberingMap {
    /// `(numId, is_bullet)`
    num_is_bullet: Vec<(String, bool)>,
}

impl NumberingMap {
    fn from_entries(entries: &[ZipEntry]) -> Self {
        let mut num_is_bullet = Vec::new();
        let Some(raw) = zip_find(entries, "word/numbering.xml") else {
            return Self { num_is_bullet };
        };
        let Ok(xml) = core::str::from_utf8(raw) else {
            return Self { num_is_bullet };
        };
        let Ok(root) = parse_xml(xml) else {
            return Self { num_is_bullet };
        };

        // abstractNumId -> is_bullet (from level 0 or first lvl)
        let mut abstract_bullet: Vec<(String, bool)> = Vec::new();
        for abs in root.children_named("abstractNum") {
            let Some(aid) = abs.attr("abstractNumId") else {
                continue;
            };
            let mut is_bul = false;
            if let Some(lvl) = abs
                .children_named("lvl")
                .find(|l| l.attr("ilvl") == Some("0"))
                .or_else(|| abs.child("lvl"))
            {
                if let Some(fmt) = lvl.child("numFmt").and_then(|e| e.attr("val")) {
                    is_bul = fmt.eq_ignore_ascii_case("bullet");
                }
            }
            abstract_bullet.push((String::from(aid), is_bul));
        }

        for num in root.children_named("num") {
            let Some(nid) = num.attr("numId") else {
                continue;
            };
            if let Some(aid) = num.child("abstractNumId").and_then(|e| e.attr("val")) {
                let is_bul = abstract_bullet
                    .iter()
                    .find(|(a, _)| a == aid)
                    .map(|(_, b)| *b)
                    .unwrap_or(false);
                num_is_bullet.push((String::from(nid), is_bul));
            }
        }

        Self { num_is_bullet }
    }

    fn is_bullet(&self, num_id: &str) -> Option<bool> {
        self.num_is_bullet
            .iter()
            .find(|(n, _)| n == num_id)
            .map(|(_, b)| *b)
    }
}

fn parse_styles_meta(entries: &[ZipEntry]) -> Vec<StyleMeta> {
    let mut out = Vec::new();
    let Some(raw) = zip_find(entries, "word/styles.xml") else {
        return out;
    };
    let Ok(xml) = core::str::from_utf8(raw) else {
        return out;
    };
    let Ok(root) = parse_xml(xml) else {
        return out;
    };
    for st in root.children_named("style") {
        let Some(id) = st.attr("styleId") else {
            continue;
        };
        let name = st
            .child("name")
            .and_then(|e| e.attr("val"))
            .unwrap_or(id);
        let ppr = st.child("pPr");
        let outline_lvl = ppr
            .and_then(|p| p.child("outlineLvl"))
            .and_then(|e| e.attr("val"))
            .and_then(|v| v.parse::<u8>().ok());
        let num_id = ppr
            .and_then(|p| p.child("numPr"))
            .and_then(|np| np.child("numId"))
            .and_then(|e| e.attr("val"))
            .map(String::from);
        out.push(StyleMeta {
            id: String::from(id),
            name: String::from(name),
            outline_lvl,
            num_id,
        });
    }
    out
}

fn classify_style_name(s: &str) -> Option<ParaStyle> {
    let low = s.to_ascii_lowercase();
    let compact: String = low.chars().filter(|c| *c != ' ' && *c != '_' && *c != '-').collect();
    match compact.as_str() {
        "heading1" | "title" | "1" => Some(ParaStyle::Heading1),
        "heading2" | "subtitle" | "2" => Some(ParaStyle::Heading2),
        "heading3" | "heading4" | "3" => Some(ParaStyle::Heading3),
        "quote" | "intensequote" | "blocktext" | "blockquote" => Some(ParaStyle::Quote),
        "codeblock" | "code" | "htmlpreformatted" | "verbatimchar" | "preformatted" => {
            Some(ParaStyle::Code)
        }
        "listbullet" | "listbullet2" | "listbullet3" | "bulletedlist" => Some(ParaStyle::Bullet),
        "listnumber" | "listnumber2" | "listnumber3" | "numberedlist" => Some(ParaStyle::Numbered),
        _ => None,
    }
}

fn parse_toggle_flag(rpr: &XmlElem, tag: &str) -> bool {
    let Some(el) = rpr.child(tag) else {
        return false;
    };
    match el.attr("val") {
        Some(v) => {
            !(v.eq_ignore_ascii_case("0")
                || v.eq_ignore_ascii_case("false")
                || v.eq_ignore_ascii_case("none"))
        }
        None => true,
    }
}

fn parse_hex_color(val: &str) -> Option<u32> {
    let hex = val.trim().trim_start_matches('#');
    if hex.len() != 6 || hex.eq_ignore_ascii_case("auto") {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn collect_runs_from_container(
    container: &XmlElem,
    runs: &mut Vec<TextRun>,
    saw_page_break: &mut bool,
    blocks_out: &mut Vec<DocBlock>,
    cur_style: ParaStyle,
    cur_align: Align,
) {
    // Iterative stack traversal so nested hyperlinks/ins/sdt cannot blow the 64 KiB stack.
    let mut stack: Vec<&XmlElem> = Vec::new();
    for ch in container.children.iter().rev() {
        if let XmlNode::Elem(e) = ch {
            stack.push(e);
        }
    }

    while let Some(el) = stack.pop() {
        match el.local() {
            "pPr" => {}
            "r" => {
                let mut fmt = RunFormat::default();
                if let Some(rpr) = el.child("rPr") {
                    fmt.bold = parse_toggle_flag(rpr, "b");
                    fmt.italic = parse_toggle_flag(rpr, "i");
                    fmt.underline = parse_toggle_flag(rpr, "u");
                    if let Some(col) = rpr.child("color").and_then(|c| c.attr("val")) {
                        fmt.color_xrgb = parse_hex_color(col);
                    }
                }
                let mut run_text = String::new();
                for rc in el.child_elems() {
                    match rc.local() {
                        "t" => run_text.push_str(&rc.text_content()),
                        "tab" => run_text.push('\t'),
                        "cr" => run_text.push('\n'),
                        "br" => {
                            if rc.attr("type") == Some("page") {
                                // Flush text before page break if any
                                if !run_text.is_empty() {
                                    runs.push(TextRun::styled(core::mem::take(&mut run_text), fmt));
                                }
                                if !runs.is_empty() {
                                    blocks_out.push(DocBlock::Paragraph(Paragraph::with_runs(
                                        cur_style,
                                        cur_align,
                                        core::mem::take(runs),
                                    )));
                                }
                                blocks_out.push(DocBlock::PageBreak);
                                *saw_page_break = true;
                            } else {
                                run_text.push('\n');
                            }
                        }
                        _ => {}
                    }
                }
                if !run_text.is_empty() {
                    runs.push(TextRun::styled(run_text, fmt));
                }
            }
            "hyperlink" | "ins" | "smartTag" | "sdt" | "sdtContent" => {
                for ch in el.children.iter().rev() {
                    if let XmlNode::Elem(sub) = ch {
                        stack.push(sub);
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_paragraph_elem(
    p_el: &XmlElem,
    styles: &[StyleMeta],
    numbering: &NumberingMap,
    blocks_out: &mut Vec<DocBlock>,
) {
    let mut style = ParaStyle::Normal;
    let mut align = Align::Left;
    let mut style_num_id: Option<&str> = None;

    if let Some(ppr) = p_el.child("pPr") {
        if let Some(pb) = ppr.child("pageBreakBefore") {
            let active = pb
                .attr("val")
                .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
                .unwrap_or(true);
            if active {
                blocks_out.push(DocBlock::PageBreak);
            }
        }
        if let Some(jc) = ppr.child("jc").and_then(|e| e.attr("val")) {
            align = Align::from_docx_val(jc);
        }
        if let Some(sid) = ppr.child("pStyle").and_then(|e| e.attr("val")) {
            if let Some(s) = classify_style_name(sid) {
                style = s;
            } else if let Some(meta) = styles.iter().find(|m| m.id == sid) {
                if let Some(s) = classify_style_name(&meta.name) {
                    style = s;
                } else if let Some(lvl) = meta.outline_lvl {
                    style = match lvl {
                        0 => ParaStyle::Heading1,
                        1 => ParaStyle::Heading2,
                        _ => ParaStyle::Heading3,
                    };
                }
                style_num_id = meta.num_id.as_deref();
            }
        }
        if style == ParaStyle::Normal {
            let direct_num = ppr
                .child("numPr")
                .and_then(|np| np.child("numId"))
                .and_then(|e| e.attr("val"));
            if let Some(nid) = direct_num.or(style_num_id) {
                if nid != "0" {
                    style = match numbering.is_bullet(nid) {
                        Some(true) => ParaStyle::Bullet,
                        Some(false) => ParaStyle::Numbered,
                        None => ParaStyle::Bullet,
                    };
                }
            }
        }
    }

    let mut runs: Vec<TextRun> = Vec::new();
    let mut saw_page_break = false;
    collect_runs_from_container(p_el, &mut runs, &mut saw_page_break, blocks_out, style, align);

    // If paragraph was purely a page break, do not append a redundant blank paragraph.
    if saw_page_break && runs.is_empty() {
        return;
    }
    blocks_out.push(DocBlock::Paragraph(Paragraph::with_runs(style, align, runs)));
}

fn parse_table_elem(tbl_el: &XmlElem) -> TableBlock {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut header_row = false;

    for (r_idx, tr) in tbl_el.children_named("tr").enumerate() {
        if r_idx == 0 {
            if tr
                .child("trPr")
                .and_then(|p| p.child("tblHeader"))
                .is_some()
            {
                header_row = true;
            }
        }
        let mut cells: Vec<String> = Vec::new();
        let mut all_bold_first_row = r_idx == 0;
        let mut any_text_first_row = false;

        for tc in tr.children_named("tc") {
            if r_idx == 0 && tc.child("tcPr").and_then(|p| p.child("shd")).is_some() {
                header_row = true;
            }
            let mut cell_lines: Vec<String> = Vec::new();
            for p in tc.children_named("p") {
                let mut line = String::new();
                for r in p.find_all("r") {
                    let is_b = r
                        .child("rPr")
                        .map(|rp| parse_toggle_flag(rp, "b"))
                        .unwrap_or(false);
                    let mut rt = String::new();
                    for ch in r.child_elems() {
                        match ch.local() {
                            "t" => rt.push_str(&ch.text_content()),
                            "tab" => rt.push('\t'),
                            "br" | "cr" => rt.push('\n'),
                            _ => {}
                        }
                    }
                    if r_idx == 0 && !rt.trim().is_empty() {
                        any_text_first_row = true;
                        if !is_b {
                            all_bold_first_row = false;
                        }
                    }
                    line.push_str(&rt);
                }
                cell_lines.push(line);
            }
            cells.push(cell_lines.join("\n"));
        }
        if r_idx == 0 && any_text_first_row && all_bold_first_row {
            header_row = true;
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    TableBlock::from_rows(rows, header_row)
}

fn read_header_footer_text(entries: &[ZipEntry], path: &str) -> Option<String> {
    let raw = zip_find(entries, path)?;
    let xml = core::str::from_utf8(raw).ok()?;
    let root = parse_xml(xml).ok()?;
    let mut parts = Vec::new();
    for t in root.find_all("t") {
        let s = t.text_content();
        if !s.is_empty() {
            parts.push(s);
        }
    }
    let joined = parts.join("");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(String::from(trimmed))
    }
}

/// Parse an ECMA-376 `.docx` archive (from Word, LibreOffice, python-docx, or WordStudio).
pub fn parse_docx(bytes: &[u8]) -> Result<Document, String> {
    let entries = parse_zip(bytes)?;
    let doc_raw = zip_find(&entries, "word/document.xml")
        .ok_or_else(|| String::from("DOCX missing word/document.xml"))?;
    let doc_xml = core::str::from_utf8(doc_raw)
        .map_err(|_| String::from("DOCX word/document.xml is not valid UTF-8"))?;
    let root = parse_xml(doc_xml)?;
    let body = root
        .child("body")
        .ok_or_else(|| String::from("DOCX missing <w:body>"))?;

    let styles = parse_styles_meta(&entries);
    let numbering = NumberingMap::from_entries(&entries);

    let mut doc = Document {
        title: String::from("Imported Document"),
        author: String::from("WordStudio Pro"),
        subject: String::new(),
        header_text: String::new(),
        footer_text: String::new(),
        blocks: Vec::new(),
    };

    // Optional core properties
    if let Some(core_raw) = zip_find(&entries, "docProps/core.xml") {
        if let Ok(core_xml) = core::str::from_utf8(core_raw) {
            if let Ok(core_root) = parse_xml(core_xml) {
                if let Some(t) = core_root.child("title") {
                    let v = t.text_content();
                    if !v.trim().is_empty() {
                        doc.title = String::from(v.trim());
                    }
                }
                if let Some(c) = core_root.child("creator") {
                    let v = c.text_content();
                    if !v.trim().is_empty() {
                        doc.author = String::from(v.trim());
                    }
                }
                if let Some(s) = core_root.child("subject") {
                    doc.subject = String::from(s.text_content().trim());
                }
            }
        }
    }

    // Optional header/footer text
    if let Some(h) = read_header_footer_text(&entries, "word/header1.xml") {
        doc.header_text = h;
    }
    if let Some(f) = read_header_footer_text(&entries, "word/footer1.xml") {
        doc.footer_text = f;
    }

    // Parse body children (paragraphs, tables, and sdt-wrapped blocks)
    for child in body.child_elems() {
        match child.local() {
            "p" => parse_paragraph_elem(child, &styles, &numbering, &mut doc.blocks),
            "tbl" => doc.blocks.push(DocBlock::Table(parse_table_elem(child))),
            "sdt" => {
                if let Some(content) = child.child("sdtContent") {
                    for sub in content.child_elems() {
                        match sub.local() {
                            "p" => parse_paragraph_elem(sub, &styles, &numbering, &mut doc.blocks),
                            "tbl" => doc.blocks.push(DocBlock::Table(parse_table_elem(sub))),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    doc.ensure_non_empty();
    Ok(doc)
}

// ===========================================================================
// Markdown (.md) Import & Export
// ===========================================================================

fn format_runs_markdown(runs: &[TextRun]) -> String {
    let mut out = String::new();
    for r in runs {
        if r.text.is_empty() {
            continue;
        }
        if r.underline {
            out.push_str("<u>");
        }
        if r.bold && r.italic {
            out.push_str("***");
            out.push_str(&r.text);
            out.push_str("***");
        } else if r.bold {
            out.push_str("**");
            out.push_str(&r.text);
            out.push_str("**");
        } else if r.italic {
            out.push('*');
            out.push_str(&r.text);
            out.push('*');
        } else {
            out.push_str(&r.text);
        }
        if r.underline {
            out.push_str("</u>");
        }
    }
    out
}

/// Export a `Document` to clean GitHub-Flavored Markdown (`.md`).
pub fn export_markdown(doc: &Document) -> String {
    let mut out = String::with_capacity(1024);
    let mut num_counter = 0usize;
    let mut in_code = false;

    for block in &doc.blocks {
        let is_code = matches!(
            block,
            DocBlock::Paragraph(p) if p.style == ParaStyle::Code
        );
        if in_code && !is_code {
            out.push_str("```\n\n");
            in_code = false;
        }
        match block {
            DocBlock::Paragraph(p) => {
                if p.style != ParaStyle::Numbered {
                    num_counter = 0;
                }
                match p.style {
                    ParaStyle::Heading1 => {
                        out.push_str("# ");
                        out.push_str(&p.plain_text());
                        out.push_str("\n\n");
                    }
                    ParaStyle::Heading2 => {
                        out.push_str("## ");
                        out.push_str(&p.plain_text());
                        out.push_str("\n\n");
                    }
                    ParaStyle::Heading3 => {
                        out.push_str("### ");
                        out.push_str(&p.plain_text());
                        out.push_str("\n\n");
                    }
                    ParaStyle::Bullet => {
                        out.push_str("- ");
                        out.push_str(&format_runs_markdown(&p.runs));
                        out.push('\n');
                    }
                    ParaStyle::Numbered => {
                        num_counter += 1;
                        out.push_str(&format!("{num_counter}. {}\n", format_runs_markdown(&p.runs)));
                    }
                    ParaStyle::Quote => {
                        out.push_str("> ");
                        out.push_str(&format_runs_markdown(&p.runs));
                        out.push_str("\n\n");
                    }
                    ParaStyle::Code => {
                        if !in_code {
                            out.push_str("```\n");
                            in_code = true;
                        }
                        out.push_str(&p.plain_text());
                        out.push('\n');
                    }
                    ParaStyle::Normal => {
                        out.push_str(&format_runs_markdown(&p.runs));
                        out.push_str("\n\n");
                    }
                }
            }
            DocBlock::Table(tbl) => {
                num_counter = 0;
                let cols = tbl.col_count().max(1);
                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    out.push('|');
                    for c_idx in 0..cols {
                        let cell = row
                            .get(c_idx)
                            .map(|s| s.as_str())
                            .unwrap_or("")
                            .replace('\n', " ")
                            .replace('|', "\\|");
                        out.push(' ');
                        out.push_str(&cell);
                        out.push_str(" |");
                    }
                    out.push('\n');
                    if r_idx == 0 {
                        out.push('|');
                        for _ in 0..cols {
                            out.push_str(" --- |");
                        }
                        out.push('\n');
                    }
                }
                out.push('\n');
            }
            DocBlock::PageBreak => {
                num_counter = 0;
                out.push_str("---\n\n");
            }
        }
    }
    if in_code {
        out.push_str("```\n");
    }
    out
}

fn escape_html(s: &str) -> String {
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

fn format_runs_html(runs: &[TextRun]) -> String {
    let mut out = String::new();
    for r in runs {
        let mut chunk = escape_html(&r.text);
        if chunk.is_empty() {
            continue;
        }
        if r.underline {
            chunk = format!("<u>{chunk}</u>");
        }
        if r.italic {
            chunk = format!("<em>{chunk}</em>");
        }
        if r.bold {
            chunk = format!("<strong>{chunk}</strong>");
        }
        if let Some(c) = r.color_xrgb {
            chunk = format!("<span style=\"color:#{:06X}\">{chunk}</span>", c & 0x00FF_FFFF);
        }
        out.push_str(&chunk);
    }
    out
}

/// Export a `Document` to standalone UTF-8 HTML5 (`.html`).
pub fn export_html(doc: &Document) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>");
    out.push_str(&escape_html(&doc.title));
    out.push_str(
        "</title>\n<style>body{font-family:system-ui,sans-serif;max-width:760px;margin:2rem auto;padding:0 1.5rem;color:#171f2e;line-height:1.6}header,footer{font-size:12px;color:#64748b;border-bottom:1px solid #cbd5e1;padding-bottom:6px;margin-bottom:18px}footer{border-bottom:none;border-top:1px solid #cbd5e1;padding-top:8px;margin-top:24px}h1{color:#1d4ed8}h2{color:#1e40af}blockquote{border-left:4px solid #3b82f6;background:#f1f5f9;margin:12px 0;padding:8px 14px}pre{background:#f1f5f9;border:1px solid #cbd5e1;padding:10px 14px;overflow-x:auto}table{border-collapse:collapse;width:100%;margin:14px 0}th,td{border:1px solid #94a3b8;padding:6px 10px;text-align:left}th{background:#e2e8f0}hr.page-break{border:none;border-top:2px dashed #94a3b8;margin:24px 0}</style>\n</head>\n<body>\n",
    );
    if !doc.header_text.trim().is_empty() {
        out.push_str("<header>");
        out.push_str(&escape_html(&doc.header_text));
        out.push_str("</header>\n");
    }

    let mut list_tag: Option<&'static str> = None;
    let mut in_code = false;

    for block in &doc.blocks {
        let is_code = matches!(block, DocBlock::Paragraph(p) if p.style == ParaStyle::Code);
        if in_code && !is_code {
            out.push_str("</code></pre>\n");
            in_code = false;
        }
        let next_list = match block {
            DocBlock::Paragraph(p) if p.style == ParaStyle::Bullet => Some("ul"),
            DocBlock::Paragraph(p) if p.style == ParaStyle::Numbered => Some("ol"),
            _ => None,
        };
        if list_tag != next_list {
            if let Some(tag) = list_tag {
                out.push_str(&format!("</{tag}>\n"));
            }
            if let Some(tag) = next_list {
                out.push_str(&format!("<{tag}>\n"));
            }
            list_tag = next_list;
        }

        match block {
            DocBlock::Paragraph(p) => {
                let align_attr = match p.align {
                    Align::Left => "",
                    Align::Center => " style=\"text-align:center\"",
                    Align::Right => " style=\"text-align:right\"",
                };
                match p.style {
                    ParaStyle::Heading1 => {
                        out.push_str(&format!("<h1{align_attr}>{}</h1>\n", format_runs_html(&p.runs)));
                    }
                    ParaStyle::Heading2 => {
                        out.push_str(&format!("<h2{align_attr}>{}</h2>\n", format_runs_html(&p.runs)));
                    }
                    ParaStyle::Heading3 => {
                        out.push_str(&format!("<h3{align_attr}>{}</h3>\n", format_runs_html(&p.runs)));
                    }
                    ParaStyle::Bullet | ParaStyle::Numbered => {
                        out.push_str(&format!("<li{align_attr}>{}</li>\n", format_runs_html(&p.runs)));
                    }
                    ParaStyle::Quote => {
                        out.push_str(&format!(
                            "<blockquote{align_attr}>{}</blockquote>\n",
                            format_runs_html(&p.runs)
                        ));
                    }
                    ParaStyle::Code => {
                        if !in_code {
                            out.push_str("<pre><code>");
                            in_code = true;
                        }
                        out.push_str(&escape_html(&p.plain_text()));
                        out.push('\n');
                    }
                    ParaStyle::Normal => {
                        out.push_str(&format!("<p{align_attr}>{}</p>\n", format_runs_html(&p.runs)));
                    }
                }
            }
            DocBlock::Table(tbl) => {
                out.push_str("<table>\n");
                let cols = tbl.col_count().max(1);
                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    let cell_tag = if tbl.header_row && r_idx == 0 { "th" } else { "td" };
                    out.push_str("<tr>");
                    for c_idx in 0..cols {
                        let cell = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                        out.push_str(&format!("<{cell_tag}>{}</{cell_tag}>", escape_html(cell)));
                    }
                    out.push_str("</tr>\n");
                }
                out.push_str("</table>\n");
            }
            DocBlock::PageBreak => {
                out.push_str("<hr class=\"page-break\">\n");
            }
        }
    }

    if in_code {
        out.push_str("</code></pre>\n");
    }
    if let Some(tag) = list_tag {
        out.push_str(&format!("</{tag}>\n"));
    }
    if !doc.footer_text.trim().is_empty() {
        out.push_str("<footer>");
        out.push_str(&escape_html(&doc.footer_text));
        out.push_str("</footer>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn parse_inline_markdown(s: &str) -> Vec<TextRun> {
    let mut runs: Vec<TextRun> = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut buf = String::new();
    let mut fmt = RunFormat::default();

    let flush = |buf: &mut String, fmt: RunFormat, runs: &mut Vec<TextRun>| {
        if !buf.is_empty() {
            runs.push(TextRun::styled(core::mem::take(buf), fmt));
        }
    };

    while i < bytes.len() {
        if s[i..].starts_with("***") {
            flush(&mut buf, fmt, &mut runs);
            let next = !(fmt.bold && fmt.italic);
            fmt.bold = next;
            fmt.italic = next;
            i += 3;
            continue;
        }
        if s[i..].starts_with("**") {
            flush(&mut buf, fmt, &mut runs);
            fmt.bold = !fmt.bold;
            i += 2;
            continue;
        }
        if s[i..].starts_with("<u>") {
            flush(&mut buf, fmt, &mut runs);
            fmt.underline = true;
            i += 3;
            continue;
        }
        if s[i..].starts_with("</u>") {
            flush(&mut buf, fmt, &mut runs);
            fmt.underline = false;
            i += 4;
            continue;
        }
        if bytes[i] == b'*' {
            flush(&mut buf, fmt, &mut runs);
            fmt.italic = !fmt.italic;
            i += 1;
            continue;
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        buf.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut buf, fmt, &mut runs);
    if runs.is_empty() {
        runs.push(TextRun::plain(""));
    }
    runs
}

fn parse_md_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed
        .split('|')
        .map(|cell| String::from(cell.trim()))
        .collect()
}

fn is_md_table_sep(line: &str) -> bool {
    let t = line.trim();
    t.contains('|')
        && t.chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        && t.contains('-')
}

fn strip_numbered_prefix(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1] == b' ' {
        Some(&line[i + 2..])
    } else {
        None
    }
}

/// Import a GitHub-Flavored Markdown (`.md`) file into a rich `Document`.
pub fn parse_markdown(md: &str, title: &str) -> Document {
    let lines: Vec<&str> = md.lines().collect();
    let mut blocks: Vec<DocBlock> = Vec::new();
    let mut i = 0usize;
    let mut in_code = false;
    let mut doc_title = String::from(title);

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.starts_with("```") {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if in_code {
            blocks.push(DocBlock::Paragraph(Paragraph::plain(ParaStyle::Code, raw)));
            i += 1;
            continue;
        }
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed == "---" || trimmed == "***" {
            blocks.push(DocBlock::PageBreak);
            i += 1;
            continue;
        }
        // GFM table detection
        if trimmed.contains('|') && i + 1 < lines.len() && is_md_table_sep(lines[i + 1]) {
            let mut rows = Vec::new();
            rows.push(parse_md_table_row(raw));
            i += 2; // skip header + separator
            while i < lines.len() && lines[i].trim().contains('|') && !lines[i].trim().is_empty() {
                rows.push(parse_md_table_row(lines[i]));
                i += 1;
            }
            blocks.push(DocBlock::Table(TableBlock::from_rows(rows, true)));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Heading3,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Heading2,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            if doc_title == title && !rest.trim().is_empty() {
                doc_title = String::from(rest.trim());
            }
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Heading1,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Quote,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Bullet,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else if let Some(rest) = strip_numbered_prefix(trimmed) {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Numbered,
                Align::Left,
                parse_inline_markdown(rest),
            )));
        } else {
            blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
                ParaStyle::Normal,
                Align::Left,
                parse_inline_markdown(raw),
            )));
        }
        i += 1;
    }

    let mut doc = Document {
        title: doc_title,
        author: String::from("WordStudio Pro"),
        subject: String::new(),
        header_text: String::from(title),
        footer_text: String::from("WordStudio Pro"),
        blocks,
    };
    doc.ensure_non_empty();
    doc
}

// ===========================================================================
// Plain Text (.txt) Import & Export
// ===========================================================================

pub fn parse_plain_text(txt: &str, title: &str) -> Document {
    let mut blocks = Vec::new();
    for line in txt.lines() {
        blocks.push(DocBlock::Paragraph(Paragraph::plain(ParaStyle::Normal, line)));
    }
    let mut doc = Document {
        title: String::from(title),
        author: String::from("WordStudio Pro"),
        subject: String::new(),
        header_text: String::from(title),
        footer_text: String::from("WordStudio Pro"),
        blocks,
    };
    doc.ensure_non_empty();
    doc
}

#[cfg(not(target_os = "none"))]
pub fn export_plain_text(doc: &Document) -> String {
    let mut out = String::new();
    for block in &doc.blocks {
        match block {
            DocBlock::Paragraph(p) => {
                out.push_str(&p.plain_text());
                out.push('\n');
            }
            DocBlock::Table(t) => {
                for row in &t.rows {
                    out.push_str(&row.join("\t"));
                    out.push('\n');
                }
            }
            DocBlock::PageBreak => {
                out.push_str("\n---\n\n");
            }
        }
    }
    out
}

// ===========================================================================
// Multi-page A4 PDF 1.4 Export (via studio_io::PdfDoc)
// ===========================================================================

/// Wrap a text string into lines fitting within `max_chars` characters per line.
fn wrap_text_chars(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(8);
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split(' ') {
            if cur.is_empty() {
                if word.chars().count() <= limit {
                    cur.push_str(word);
                } else {
                    // Break overly long word
                    for ch in word.chars() {
                        if cur.chars().count() >= limit {
                            lines.push(core::mem::take(&mut cur));
                        }
                        cur.push(ch);
                    }
                }
            } else if cur.chars().count() + 1 + word.chars().count() <= limit {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(core::mem::take(&mut cur));
                if word.chars().count() <= limit {
                    cur.push_str(word);
                } else {
                    for ch in word.chars() {
                        if cur.chars().count() >= limit {
                            lines.push(core::mem::take(&mut cur));
                        }
                        cur.push(ch);
                    }
                }
            }
        }
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Export a `Document` into a multi-page A4 PDF 1.4 file with styled headings,
/// wrapped paragraphs, bullet/numbered lists, bordered tables, headers, footers, and page numbers.
pub fn export_pdf(doc: &Document) -> Vec<u8> {
    const PAGE_W: i32 = 595;
    const MARGIN_X: i32 = 54;
    const CONTENT_W: i32 = PAGE_W - MARGIN_X * 2; // 487 pt
    const BODY_TOP: i32 = 66;
    const BODY_BOTTOM: i32 = 782;

    let mut pages: Vec<PdfPage> = vec![PdfPage::a4()];
    let mut y = BODY_TOP;
    let mut num_counter = 0usize;

    let ensure_space = |pages: &mut Vec<PdfPage>, y: &mut i32, needed: i32| {
        if *y + needed > BODY_BOTTOM && *y > BODY_TOP {
            pages.push(PdfPage::a4());
            *y = BODY_TOP;
        }
    };

    for block in &doc.blocks {
        match block {
            DocBlock::PageBreak => {
                num_counter = 0;
                pages.push(PdfPage::a4());
                y = BODY_TOP;
            }
            DocBlock::Paragraph(p) => {
                if p.style != ParaStyle::Numbered {
                    num_counter = 0;
                }
                let (size_pt, line_h, font, color, indent, space_before, space_after) = match p.style
                {
                    ParaStyle::Heading1 => (
                        20,
                        26,
                        PdfFont::HelveticaBold,
                        PdfColor::rgb(29, 78, 216),
                        0,
                        10,
                        8,
                    ),
                    ParaStyle::Heading2 => (
                        15,
                        20,
                        PdfFont::HelveticaBold,
                        PdfColor::rgb(30, 64, 175),
                        0,
                        8,
                        6,
                    ),
                    ParaStyle::Heading3 => (
                        13,
                        18,
                        PdfFont::HelveticaBold,
                        PdfColor::rgb(51, 65, 85),
                        0,
                        6,
                        4,
                    ),
                    ParaStyle::Quote => (
                        11,
                        16,
                        PdfFont::HelveticaOblique,
                        PdfColor::rgb(71, 85, 105),
                        16,
                        6,
                        8,
                    ),
                    ParaStyle::Code => (
                        9,
                        14,
                        PdfFont::Courier,
                        PdfColor::rgb(15, 23, 42),
                        10,
                        4,
                        6,
                    ),
                    ParaStyle::Bullet | ParaStyle::Numbered => (
                        11,
                        16,
                        PdfFont::Helvetica,
                        PdfColor::rgb(30, 41, 59),
                        18,
                        2,
                        4,
                    ),
                    ParaStyle::Normal => {
                        let first_bold = p.runs.iter().all(|r| r.bold) && !p.runs.is_empty();
                        let first_italic = p.runs.iter().all(|r| r.italic) && !p.runs.is_empty();
                        let f = if first_bold {
                            PdfFont::HelveticaBold
                        } else if first_italic {
                            PdfFont::HelveticaOblique
                        } else {
                            PdfFont::Helvetica
                        };
                        let c = p
                            .runs
                            .first()
                            .and_then(|r| r.color_xrgb)
                            .map(PdfColor::from_xrgb)
                            .unwrap_or(PdfColor::rgb(30, 41, 59));
                        (11, 16, f, c, 0, 2, 6)
                    }
                };

                let prefix = match p.style {
                    ParaStyle::Bullet => String::from("* "),
                    ParaStyle::Numbered => {
                        num_counter += 1;
                        format!("{num_counter}. ")
                    }
                    _ => String::new(),
                };
                let full_text = if prefix.is_empty() {
                    p.plain_text()
                } else {
                    format!("{prefix}{}", p.plain_text())
                };

                let avail_w = CONTENT_W - indent - if p.style == ParaStyle::Code { 16 } else { 0 };
                let avg_char_pt = ((size_pt * 56) / 100).max(5);
                let max_chars = (avail_w / avg_char_pt).max(16) as usize;
                let wrapped = wrap_text_chars(&full_text, max_chars);

                let block_h = space_before + (wrapped.len() as i32) * line_h + space_after;
                ensure_space(&mut pages, &mut y, block_h.min(BODY_BOTTOM - BODY_TOP));
                y += space_before;

                let block_top = y;
                if p.style == ParaStyle::Quote {
                    let h = (wrapped.len() as i32) * line_h + 6;
                    let page = pages.last_mut().unwrap();
                    page.fill_rect(MARGIN_X, block_top - 4, CONTENT_W, h, PdfColor::rgb(241, 245, 249));
                    page.fill_rect(MARGIN_X, block_top - 4, 4, h, PdfColor::rgb(59, 130, 246));
                } else if p.style == ParaStyle::Code {
                    let h = (wrapped.len() as i32) * line_h + 8;
                    let page = pages.last_mut().unwrap();
                    page.fill_rect(MARGIN_X, block_top - 4, CONTENT_W, h, PdfColor::rgb(241, 245, 249));
                    page.stroke_rect(MARGIN_X, block_top - 4, CONTENT_W, h, PdfColor::rgb(203, 213, 225), 5);
                }

                for line in &wrapped {
                    ensure_space(&mut pages, &mut y, line_h);
                    let est_w = (line.chars().count() as i32) * avg_char_pt;
                    let x = match p.align {
                        Align::Left => MARGIN_X + indent,
                        Align::Center => MARGIN_X + ((CONTENT_W - est_w).max(0) / 2),
                        Align::Right => (MARGIN_X + CONTENT_W - est_w).max(MARGIN_X),
                    };
                    let page = pages.last_mut().unwrap();
                    page.draw_text(x, y + size_pt, size_pt, font, color, line);
                    y += line_h;
                }

                if p.style == ParaStyle::Heading1 {
                    let page = pages.last_mut().unwrap();
                    page.draw_line(
                        MARGIN_X,
                        y + 2,
                        MARGIN_X + CONTENT_W,
                        y + 2,
                        PdfColor::rgb(191, 219, 254),
                        10,
                    );
                }
                y += space_after;
            }
            DocBlock::Table(tbl) => {
                num_counter = 0;
                let cols = tbl.col_count().max(1);
                let col_w = CONTENT_W / (cols as i32);
                let row_h = 22;
                let max_cell_chars = ((col_w - 10) / 6).max(6) as usize;

                ensure_space(&mut pages, &mut y, row_h * 2);
                y += 4;

                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    ensure_space(&mut pages, &mut y, row_h);
                    let is_hdr = tbl.header_row && r_idx == 0;
                    let page = pages.last_mut().unwrap();
                    for c_idx in 0..cols {
                        let cx = MARGIN_X + (c_idx as i32) * col_w;
                        let cw = if c_idx + 1 == cols {
                            CONTENT_W - (c_idx as i32) * col_w
                        } else {
                            col_w
                        };
                        if is_hdr {
                            page.fill_rect(cx, y, cw, row_h, PdfColor::rgb(226, 232, 240));
                        } else if r_idx % 2 == 0 {
                            page.fill_rect(cx, y, cw, row_h, PdfColor::rgb(248, 250, 252));
                        }
                        page.stroke_rect(cx, y, cw, row_h, PdfColor::rgb(148, 163, 184), 5);
                        let raw_cell = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                        let cell_disp: String = raw_cell
                            .replace('\n', " ")
                            .chars()
                            .take(max_cell_chars)
                            .collect();
                        page.draw_text(
                            cx + 5,
                            y + 15,
                            10,
                            if is_hdr {
                                PdfFont::HelveticaBold
                            } else {
                                PdfFont::Helvetica
                            },
                            PdfColor::rgb(15, 23, 42),
                            &cell_disp,
                        );
                    }
                    y += row_h;
                }
                y += 10;
            }
        }
    }

    // Stamp crisp headers & footers with exact "Page X / Y" onto every page
    let total_pages = pages.len();
    let mut pdf = PdfDoc::new(&doc.title);
    pdf.author = doc.author.clone();
    for (idx, mut page) in pages.into_iter().enumerate() {
        if !doc.header_text.trim().is_empty() {
            page.draw_text(
                MARGIN_X,
                34,
                9,
                PdfFont::Helvetica,
                PdfColor::rgb(100, 116, 139),
                &doc.header_text,
            );
            page.draw_line(
                MARGIN_X,
                42,
                MARGIN_X + CONTENT_W,
                42,
                PdfColor::rgb(226, 232, 240),
                5,
            );
        }
        page.draw_line(
            MARGIN_X,
            802,
            MARGIN_X + CONTENT_W,
            802,
            PdfColor::rgb(226, 232, 240),
            5,
        );
        if !doc.footer_text.trim().is_empty() {
            page.draw_text(
                MARGIN_X,
                818,
                9,
                PdfFont::Helvetica,
                PdfColor::rgb(100, 116, 139),
                &doc.footer_text,
            );
        }
        let pnum = format!("Page {} / {}", idx + 1, total_pages);
        page.draw_text(
            MARGIN_X + CONTENT_W - 62,
            818,
            9,
            PdfFont::Helvetica,
            PdfColor::rgb(100, 116, 139),
            &pnum,
        );
        pdf.add_page(page);
    }

    pdf.finish()
}
