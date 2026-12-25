//! Standards-compliant ECMA-376 OOXML `.pptx` reader/writer & 16:9 PDF 1.4 exporter.
//!
//! Strictly heap-allocated (`studio_io::{parse_zip, write_zip, zip_find, parse_xml, XmlWriter,
//! PdfDoc, PdfPage}`) with zero floating-point arithmetic so it executes safely on FreeModOS's
//! 64 KiB bare-metal user stack while interoperating cleanly with Microsoft PowerPoint,
//! Apple Keynote, LibreOffice Impress, `python-pptx`, and `pypdf`.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use studio_io::{
    parse_xml, parse_zip, write_zip, zip_find, PdfDoc, PdfFont, PdfPage, XmlElem, XmlWriter,
    ZipEntry, ZipMethod,
};

use crate::model::{
    luma, parse_hex6, to_hex6, to_pdf_color, xrgb, Deck, ElementKind, LayoutKind, ShapeKind, Slide,
    SlideElement, TextRole, ThemeKind, ThemePalette, EMU_PER_UNIT, EMU_SLIDE_H, EMU_SLIDE_W,
    SLIDE_H, SLIDE_W,
};

const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const NS_TBL_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

const REL_OFFICE_DOC: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_CORE_PROPS: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const REL_SLIDE_MASTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster";
const REL_SLIDE_LAYOUT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
const REL_NOTES_MASTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster";
const REL_NOTES_SLIDE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";
const REL_SLIDE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const REL_THEME: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";

// ============================================================================
// OOXML .pptx WRITER
// ============================================================================

fn build_content_types(slides: &[Slide]) -> Vec<u8> {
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
            ("PartName", "/ppt/presentation.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/ppt/slideMasters/slideMaster1.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/ppt/slideLayouts/slideLayout1.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/ppt/notesMasters/notesMaster1.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml",
            ),
        ],
    );
    w.empty(
        "Override",
        &[
            ("PartName", "/ppt/theme/theme1.xml"),
            (
                "ContentType",
                "application/vnd.openxmlformats-officedocument.theme+xml",
            ),
        ],
    );
    for (idx, slide) in slides.iter().enumerate() {
        let n = idx + 1;
        let part = format!("/ppt/slides/slide{n}.xml");
        w.empty(
            "Override",
            &[
                ("PartName", &part),
                (
                    "ContentType",
                    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
                ),
            ],
        );
        if !slide.notes.trim().is_empty() {
            let npart = format!("/ppt/notesSlides/notesSlide{n}.xml");
            w.empty(
                "Override",
                &[
                    ("PartName", &npart),
                    (
                        "ContentType",
                        "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml",
                    ),
                ],
            );
        }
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
            ("Target", "ppt/presentation.xml"),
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

fn build_core_props(deck: &Deck) -> Vec<u8> {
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
            (
                "xmlns:xsi",
                "http://www.w3.org/2001/XMLSchema-instance",
            ),
        ],
    );
    w.elem_text("dc:title", &[], &deck.title);
    w.elem_text("dc:creator", &[], &deck.author);
    w.elem_text("cp:lastModifiedBy", &[], &deck.author);
    w.close("cp:coreProperties");
    w.finish_bytes()
}

fn build_presentation_xml(slide_count: usize) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:presentation",
        &[("xmlns:a", NS_A), ("xmlns:r", NS_R), ("xmlns:p", NS_P)],
    );
    w.open("p:sldMasterIdLst", &[]);
    w.empty("p:sldMasterId", &[("id", "2147483648"), ("r:id", "rId1")]);
    w.close("p:sldMasterIdLst");

    w.open("p:notesMasterIdLst", &[]);
    w.empty("p:notesMasterId", &[("r:id", "rId2")]);
    w.close("p:notesMasterIdLst");

    w.open("p:sldIdLst", &[]);
    for i in 0..slide_count {
        let sid = format!("{}", 256 + i);
        let rid = format!("rId{}", 4 + i);
        w.empty("p:sldId", &[("id", &sid), ("r:id", &rid)]);
    }
    w.close("p:sldIdLst");

    let cx = format!("{EMU_SLIDE_W}");
    let cy = format!("{EMU_SLIDE_H}");
    w.empty("p:sldSz", &[("cx", &cx), ("cy", &cy)]);
    w.empty("p:notesSz", &[("cx", "6858000"), ("cy", "9144000")]);
    w.empty("p:defaultTextStyle", &[]);
    w.close("p:presentation");
    w.finish_bytes()
}

fn build_presentation_rels(slide_count: usize) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_SLIDE_MASTER),
            ("Target", "slideMasters/slideMaster1.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId2"),
            ("Type", REL_NOTES_MASTER),
            ("Target", "notesMasters/notesMaster1.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId3"),
            ("Type", REL_THEME),
            ("Target", "theme/theme1.xml"),
        ],
    );
    for i in 0..slide_count {
        let rid = format!("rId{}", 4 + i);
        let tgt = format!("slides/slide{}.xml", i + 1);
        w.empty(
            "Relationship",
            &[("Id", &rid), ("Type", REL_SLIDE), ("Target", &tgt)],
        );
    }
    w.close("Relationships");
    w.finish_bytes()
}

fn build_theme_xml(pal: ThemePalette) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("a:theme", &[("xmlns:a", NS_A), ("name", pal.name)]);
    w.open("a:themeElements", &[]);
    w.open("a:clrScheme", &[("name", pal.name)]);

    let is_dark = luma(pal.bg) < 128;
    let dk1 = to_hex6(if is_dark { pal.bg } else { pal.text });
    let lt1 = to_hex6(if is_dark { pal.text } else { pal.bg });
    let dk2 = to_hex6(pal.surface);
    let lt2 = to_hex6(pal.surface_alt);
    let acc1 = to_hex6(pal.accent);
    let acc2 = to_hex6(pal.accent2);
    let acc3 = to_hex6(pal.header_bg);
    let acc4 = to_hex6(pal.muted);
    let acc5 = to_hex6(pal.border);
    let acc6 = to_hex6(xrgb(16, 185, 129));

    let slots = [
        ("a:dk1", dk1.as_str()),
        ("a:lt1", lt1.as_str()),
        ("a:dk2", dk2.as_str()),
        ("a:lt2", lt2.as_str()),
        ("a:accent1", acc1.as_str()),
        ("a:accent2", acc2.as_str()),
        ("a:accent3", acc3.as_str()),
        ("a:accent4", acc4.as_str()),
        ("a:accent5", acc5.as_str()),
        ("a:accent6", acc6.as_str()),
        ("a:hlink", acc1.as_str()),
        ("a:folHlink", acc2.as_str()),
    ];
    for (tag, hex) in slots {
        w.open(tag, &[]);
        w.empty("a:srgbClr", &[("val", hex)]);
        w.close(tag);
    }
    w.close("a:clrScheme");

    w.open("a:fontScheme", &[("name", "DeckStudio Sans")]);
    w.open("a:majorFont", &[]);
    w.empty("a:latin", &[("typeface", "Calibri")]);
    w.empty("a:ea", &[("typeface", "Malgun Gothic")]);
    w.empty("a:cs", &[("typeface", "")]);
    w.close("a:majorFont");
    w.open("a:minorFont", &[]);
    w.empty("a:latin", &[("typeface", "Calibri")]);
    w.empty("a:ea", &[("typeface", "Malgun Gothic")]);
    w.empty("a:cs", &[("typeface", "")]);
    w.close("a:minorFont");
    w.close("a:fontScheme");

    // Minimal valid fmtScheme required by PowerPoint
    w.open("a:fmtScheme", &[("name", "DeckStudio")]);
    w.open("a:fillStyleLst", &[]);
    for _ in 0..3 {
        w.open("a:solidFill", &[]);
        w.empty("a:schemeClr", &[("val", "phClr")]);
        w.close("a:solidFill");
    }
    w.close("a:fillStyleLst");
    w.open("a:lnStyleLst", &[]);
    for width in ["9525", "25400", "38100"] {
        w.open("a:ln", &[("w", width)]);
        w.open("a:solidFill", &[]);
        w.empty("a:schemeClr", &[("val", "phClr")]);
        w.close("a:solidFill");
        w.close("a:ln");
    }
    w.close("a:lnStyleLst");
    w.open("a:effectStyleLst", &[]);
    for _ in 0..3 {
        w.open("a:effectStyle", &[]);
        w.empty("a:effectLst", &[]);
        w.close("a:effectStyle");
    }
    w.close("a:effectStyleLst");
    w.open("a:bgFillStyleLst", &[]);
    for _ in 0..3 {
        w.open("a:solidFill", &[]);
        w.empty("a:schemeClr", &[("val", "phClr")]);
        w.close("a:solidFill");
    }
    w.close("a:bgFillStyleLst");
    w.close("a:fmtScheme");

    w.close("a:themeElements");
    w.close("a:theme");
    w.finish_bytes()
}

fn write_empty_sp_tree(w: &mut XmlWriter) {
    w.open("p:spTree", &[]);
    w.open("p:nvGrpSpPr", &[]);
    w.empty("p:cNvPr", &[("id", "1"), ("name", "")]);
    w.empty("p:cNvGrpSpPr", &[]);
    w.empty("p:nvPr", &[]);
    w.close("p:nvGrpSpPr");
    w.open("p:grpSpPr", &[]);
    w.open("a:xfrm", &[]);
    w.empty("a:off", &[("x", "0"), ("y", "0")]);
    w.empty("a:ext", &[("cx", "0"), ("cy", "0")]);
    w.empty("a:chOff", &[("x", "0"), ("y", "0")]);
    w.empty("a:chExt", &[("cx", "0"), ("cy", "0")]);
    w.close("a:xfrm");
    w.close("p:grpSpPr");
    w.close("p:spTree");
}

fn build_slide_master_xml(pal: ThemePalette) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:sldMaster",
        &[("xmlns:a", NS_A), ("xmlns:r", NS_R), ("xmlns:p", NS_P)],
    );
    w.open("p:cSld", &[]);
    w.open("p:bg", &[]);
    w.open("p:bgPr", &[]);
    w.open("a:solidFill", &[]);
    let bg = to_hex6(pal.bg);
    w.empty("a:srgbClr", &[("val", &bg)]);
    w.close("a:solidFill");
    w.empty("a:effectLst", &[]);
    w.close("p:bgPr");
    w.close("p:bg");
    write_empty_sp_tree(&mut w);
    w.close("p:cSld");
    w.empty(
        "p:clrMap",
        &[
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
            ("accent1", "accent1"),
            ("accent2", "accent2"),
            ("accent3", "accent3"),
            ("accent4", "accent4"),
            ("accent5", "accent5"),
            ("accent6", "accent6"),
            ("hlink", "hlink"),
            ("folHlink", "folHlink"),
        ],
    );
    w.open("p:sldLayoutIdLst", &[]);
    w.empty("p:sldLayoutId", &[("id", "2147483649"), ("r:id", "rId1")]);
    w.close("p:sldLayoutIdLst");
    w.open("p:txStyles", &[]);
    w.empty("p:titleStyle", &[]);
    w.empty("p:bodyStyle", &[]);
    w.empty("p:otherStyle", &[]);
    w.close("p:txStyles");
    w.close("p:sldMaster");
    w.finish_bytes()
}

fn build_slide_master_rels() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_SLIDE_LAYOUT),
            ("Target", "../slideLayouts/slideLayout1.xml"),
        ],
    );
    w.empty(
        "Relationship",
        &[
            ("Id", "rId2"),
            ("Type", REL_THEME),
            ("Target", "../theme/theme1.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn build_slide_layout_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:sldLayout",
        &[
            ("xmlns:a", NS_A),
            ("xmlns:r", NS_R),
            ("xmlns:p", NS_P),
            ("type", "blank"),
            ("preserve", "1"),
        ],
    );
    w.open("p:cSld", &[("name", "Blank")]);
    write_empty_sp_tree(&mut w);
    w.close("p:cSld");
    w.open("p:clrMapOvr", &[]);
    w.empty("a:masterClrMapping", &[]);
    w.close("p:clrMapOvr");
    w.close("p:sldLayout");
    w.finish_bytes()
}

fn build_slide_layout_rels() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_SLIDE_MASTER),
            ("Target", "../slideMasters/slideMaster1.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn build_notes_master_xml() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:notesMaster",
        &[("xmlns:a", NS_A), ("xmlns:r", NS_R), ("xmlns:p", NS_P)],
    );
    w.open("p:cSld", &[]);
    write_empty_sp_tree(&mut w);
    w.close("p:cSld");
    w.empty(
        "p:clrMap",
        &[
            ("bg1", "lt1"),
            ("tx1", "dk1"),
            ("bg2", "lt2"),
            ("tx2", "dk2"),
            ("accent1", "accent1"),
            ("accent2", "accent2"),
            ("accent3", "accent3"),
            ("accent4", "accent4"),
            ("accent5", "accent5"),
            ("accent6", "accent6"),
            ("hlink", "hlink"),
            ("folHlink", "folHlink"),
        ],
    );
    w.close("p:notesMaster");
    w.finish_bytes()
}

fn build_notes_master_rels() -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_THEME),
            ("Target", "../theme/theme1.xml"),
        ],
    );
    w.close("Relationships");
    w.finish_bytes()
}

fn write_solid_fill(w: &mut XmlWriter, color: u32) {
    let hex = to_hex6(color);
    w.open("a:solidFill", &[]);
    w.empty("a:srgbClr", &[("val", &hex)]);
    w.close("a:solidFill");
}

fn write_text_paragraphs(
    w: &mut XmlWriter,
    text: &str,
    font_size: u16,
    bold: bool,
    color: u32,
    bullets: bool,
    centered: bool,
) {
    let sz_str = format!("{}", (font_size as u32) * 100);
    let b_str = if bold { "1" } else { "0" };
    let lines: Vec<&str> = if text.is_empty() {
        vec![""]
    } else {
        text.split('\n').collect()
    };

    for line in lines {
        w.open("a:p", &[]);
        if bullets && !line.trim().is_empty() {
            w.open("a:pPr", &[("marL", "228600"), ("indent", "-228600")]);
            w.empty("a:buChar", &[("char", "•")]);
            w.close("a:pPr");
        } else if centered {
            w.empty("a:pPr", &[("algn", "ctr")]);
        }
        if !line.is_empty() {
            w.open("a:r", &[]);
            w.open(
                "a:rPr",
                &[("lang", "en-US"), ("sz", &sz_str), ("b", b_str), ("dirty", "0")],
            );
            write_solid_fill(w, color);
            w.close("a:rPr");
            w.elem_text("a:t", &[], line);
            w.close("a:r");
        } else {
            w.empty("a:endParaRPr", &[("lang", "en-US"), ("sz", &sz_str)]);
        }
        w.close("a:p");
    }
}

fn build_slide_xml(slide: &Slide) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:sld",
        &[("xmlns:a", NS_A), ("xmlns:r", NS_R), ("xmlns:p", NS_P)],
    );
    w.open("p:cSld", &[]);

    // Slide background fill
    w.open("p:bg", &[]);
    w.open("p:bgPr", &[]);
    write_solid_fill(&mut w, slide.bg_color);
    w.empty("a:effectLst", &[]);
    w.close("p:bgPr");
    w.close("p:bg");

    w.open("p:spTree", &[]);
    w.open("p:nvGrpSpPr", &[]);
    w.empty("p:cNvPr", &[("id", "1"), ("name", "")]);
    w.empty("p:cNvGrpSpPr", &[]);
    w.empty("p:nvPr", &[]);
    w.close("p:nvGrpSpPr");
    w.open("p:grpSpPr", &[]);
    w.open("a:xfrm", &[]);
    w.empty("a:off", &[("x", "0"), ("y", "0")]);
    w.empty("a:ext", &[("cx", "0"), ("cy", "0")]);
    w.empty("a:chOff", &[("x", "0"), ("y", "0")]);
    w.empty("a:chExt", &[("cx", "0"), ("cy", "0")]);
    w.close("a:xfrm");
    w.close("p:grpSpPr");

    for (idx, el) in slide.elements.iter().enumerate() {
        let sp_id = format!("{}", 2 + idx);
        let x_emu = format!("{}", (el.x as i64) * EMU_PER_UNIT);
        let y_emu = format!("{}", (el.y as i64) * EMU_PER_UNIT);
        let w_emu = format!("{}", (el.w.max(1) as i64) * EMU_PER_UNIT);
        let h_emu = format!("{}", (el.h.max(1) as i64) * EMU_PER_UNIT);

        match &el.kind {
            ElementKind::TextBox {
                text,
                role,
                font_size,
                bold,
                color,
                fill,
                border,
            } => {
                let name = format!("TextBox {sp_id}");
                w.open("p:sp", &[]);
                w.open("p:nvSpPr", &[]);
                w.empty("p:cNvPr", &[("id", &sp_id), ("name", &name)]);
                w.empty("p:cNvSpPr", &[("txBox", "1")]);
                w.empty("p:nvPr", &[]);
                w.close("p:nvSpPr");

                w.open("p:spPr", &[]);
                w.open("a:xfrm", &[]);
                w.empty("a:off", &[("x", &x_emu), ("y", &y_emu)]);
                w.empty("a:ext", &[("cx", &w_emu), ("cy", &h_emu)]);
                w.close("a:xfrm");
                w.open("a:prstGeom", &[("prst", "rect")]);
                w.empty("a:avLst", &[]);
                w.close("a:prstGeom");
                if let Some(f) = fill {
                    write_solid_fill(&mut w, *f);
                } else {
                    w.empty("a:noFill", &[]);
                }
                if let Some(b) = border {
                    w.open("a:ln", &[("w", "12700")]);
                    write_solid_fill(&mut w, *b);
                    w.close("a:ln");
                }
                w.close("p:spPr");

                w.open("p:txBody", &[]);
                w.empty(
                    "a:bodyPr",
                    &[
                        ("wrap", "square"),
                        ("lIns", "114300"),
                        ("tIns", "76200"),
                        ("rIns", "114300"),
                        ("bIns", "76200"),
                    ],
                );
                w.empty("a:lstStyle", &[]);
                write_text_paragraphs(
                    &mut w,
                    text,
                    *font_size,
                    *bold,
                    *color,
                    *role == TextRole::Bullets,
                    false,
                );
                w.close("p:txBody");
                w.close("p:sp");
            }
            ElementKind::Shape {
                shape,
                fill,
                stroke,
                label,
                label_color,
                font_size,
                bold,
            } => {
                let name = format!("Shape {sp_id}");
                w.open("p:sp", &[]);
                w.open("p:nvSpPr", &[]);
                w.empty("p:cNvPr", &[("id", &sp_id), ("name", &name)]);
                w.empty("p:cNvSpPr", &[]);
                w.empty("p:nvPr", &[]);
                w.close("p:nvSpPr");

                w.open("p:spPr", &[]);
                w.open("a:xfrm", &[]);
                w.empty("a:off", &[("x", &x_emu), ("y", &y_emu)]);
                w.empty("a:ext", &[("cx", &w_emu), ("cy", &h_emu)]);
                w.close("a:xfrm");
                w.open("a:prstGeom", &[("prst", shape.ooxml_prst())]);
                w.empty("a:avLst", &[]);
                w.close("a:prstGeom");
                write_solid_fill(&mut w, *fill);
                if let Some(st) = stroke {
                    w.open("a:ln", &[("w", "19050")]);
                    write_solid_fill(&mut w, *st);
                    w.close("a:ln");
                } else {
                    w.open("a:ln", &[]);
                    w.empty("a:noFill", &[]);
                    w.close("a:ln");
                }
                w.close("p:spPr");

                w.open("p:txBody", &[]);
                w.empty(
                    "a:bodyPr",
                    &[
                        ("anchor", "ctr"),
                        ("wrap", "square"),
                        ("lIns", "91440"),
                        ("tIns", "45720"),
                        ("rIns", "91440"),
                        ("bIns", "45720"),
                    ],
                );
                w.empty("a:lstStyle", &[]);
                write_text_paragraphs(&mut w, label, *font_size, *bold, *label_color, false, true);
                w.close("p:txBody");
                w.close("p:sp");
            }
            ElementKind::Table {
                rows,
                header_bg,
                header_fg,
                cell_bg,
                cell_alt_bg,
                cell_fg,
                border,
            } => {
                let num_rows = rows.len().max(1);
                let num_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
                let col_w_emu = ((el.w.max(1) as i64) * EMU_PER_UNIT) / (num_cols as i64);
                let row_h_emu = ((el.h.max(1) as i64) * EMU_PER_UNIT) / (num_rows as i64);
                let col_w_str = format!("{col_w_emu}");
                let row_h_str = format!("{row_h_emu}");
                let name = format!("Table {sp_id}");

                w.open("p:graphicFrame", &[]);
                w.open("p:nvGraphicFramePr", &[]);
                w.empty("p:cNvPr", &[("id", &sp_id), ("name", &name)]);
                w.open("p:cNvGraphicFramePr", &[]);
                w.empty("a:graphicFrameLocks", &[("noGrp", "1")]);
                w.close("p:cNvGraphicFramePr");
                w.empty("p:nvPr", &[]);
                w.close("p:nvGraphicFramePr");

                w.open("p:xfrm", &[]);
                w.empty("a:off", &[("x", &x_emu), ("y", &y_emu)]);
                w.empty("a:ext", &[("cx", &w_emu), ("cy", &h_emu)]);
                w.close("p:xfrm");

                w.open("a:graphic", &[]);
                w.open("a:graphicData", &[("uri", NS_TBL_URI)]);
                w.open("a:tbl", &[]);
                w.empty("a:tblPr", &[("firstRow", "1"), ("bandRow", "1")]);
                w.open("a:tblGrid", &[]);
                for _ in 0..num_cols {
                    w.empty("a:gridCol", &[("w", &col_w_str)]);
                }
                w.close("a:tblGrid");

                for (r_idx, row) in rows.iter().enumerate() {
                    let is_hdr = r_idx == 0;
                    let bg = if is_hdr {
                        *header_bg
                    } else if r_idx % 2 == 1 {
                        *cell_bg
                    } else {
                        *cell_alt_bg
                    };
                    let fg = if is_hdr { *header_fg } else { *cell_fg };
                    w.open("a:tr", &[("h", &row_h_str)]);
                    for c_idx in 0..num_cols {
                        let cell_txt = row.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                        w.open("a:tc", &[]);
                        w.open("a:txBody", &[]);
                        w.empty("a:bodyPr", &[("anchor", "ctr"), ("wrap", "square")]);
                        w.empty("a:lstStyle", &[]);
                        write_text_paragraphs(&mut w, cell_txt, 13, is_hdr, fg, false, false);
                        w.close("a:txBody");
                        w.open("a:tcPr", &[]);
                        for side in ["a:lnL", "a:lnR", "a:lnT", "a:lnB"] {
                            w.open(side, &[("w", "12700")]);
                            write_solid_fill(&mut w, *border);
                            w.close(side);
                        }
                        write_solid_fill(&mut w, bg);
                        w.close("a:tcPr");
                        w.close("a:tc");
                    }
                    w.close("a:tr");
                }

                w.close("a:tbl");
                w.close("a:graphicData");
                w.close("a:graphic");
                w.close("p:graphicFrame");
            }
        }
    }

    w.close("p:spTree");
    w.close("p:cSld");
    w.open("p:clrMapOvr", &[]);
    w.empty("a:masterClrMapping", &[]);
    w.close("p:clrMapOvr");
    w.close("p:sld");
    w.finish_bytes()
}

fn build_slide_rels(slide_num: usize, has_notes: bool) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_SLIDE_LAYOUT),
            ("Target", "../slideLayouts/slideLayout1.xml"),
        ],
    );
    if has_notes {
        let tgt = format!("../notesSlides/notesSlide{slide_num}.xml");
        w.empty(
            "Relationship",
            &[("Id", "rId2"), ("Type", REL_NOTES_SLIDE), ("Target", &tgt)],
        );
    }
    w.close("Relationships");
    w.finish_bytes()
}

fn build_notes_slide_xml(notes: &str) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open(
        "p:notes",
        &[("xmlns:a", NS_A), ("xmlns:r", NS_R), ("xmlns:p", NS_P)],
    );
    w.open("p:cSld", &[]);
    w.open("p:spTree", &[]);
    w.open("p:nvGrpSpPr", &[]);
    w.empty("p:cNvPr", &[("id", "1"), ("name", "")]);
    w.empty("p:cNvGrpSpPr", &[]);
    w.empty("p:nvPr", &[]);
    w.close("p:nvGrpSpPr");
    w.open("p:grpSpPr", &[]);
    w.open("a:xfrm", &[]);
    w.empty("a:off", &[("x", "0"), ("y", "0")]);
    w.empty("a:ext", &[("cx", "0"), ("cy", "0")]);
    w.empty("a:chOff", &[("x", "0"), ("y", "0")]);
    w.empty("a:chExt", &[("cx", "0"), ("cy", "0")]);
    w.close("a:xfrm");
    w.close("p:grpSpPr");

    // Notes body placeholder (`type="body"` is required by PowerPoint & python-pptx)
    w.open("p:sp", &[]);
    w.open("p:nvSpPr", &[]);
    w.empty("p:cNvPr", &[("id", "2"), ("name", "Notes Placeholder 1")]);
    w.open("p:cNvSpPr", &[]);
    w.empty("a:spLocks", &[("noGrp", "1")]);
    w.close("p:cNvSpPr");
    w.open("p:nvPr", &[]);
    w.empty("p:ph", &[("type", "body"), ("idx", "1")]);
    w.close("p:nvPr");
    w.close("p:nvSpPr");
    w.empty("p:spPr", &[]);
    w.open("p:txBody", &[]);
    w.empty("a:bodyPr", &[]);
    w.empty("a:lstStyle", &[]);
    write_text_paragraphs(&mut w, notes, 12, false, xrgb(15, 23, 42), false, false);
    w.close("p:txBody");
    w.close("p:sp");

    w.close("p:spTree");
    w.close("p:cSld");
    w.open("p:clrMapOvr", &[]);
    w.empty("a:masterClrMapping", &[]);
    w.close("p:clrMapOvr");
    w.close("p:notes");
    w.finish_bytes()
}

fn build_notes_slide_rels(slide_num: usize) -> Vec<u8> {
    let mut w = XmlWriter::with_decl();
    w.open("Relationships", &[("xmlns", NS_RELS)]);
    w.empty(
        "Relationship",
        &[
            ("Id", "rId1"),
            ("Type", REL_NOTES_MASTER),
            ("Target", "../notesMasters/notesMaster1.xml"),
        ],
    );
    let tgt = format!("../slides/slide{slide_num}.xml");
    w.empty(
        "Relationship",
        &[("Id", "rId2"), ("Type", REL_SLIDE), ("Target", &tgt)],
    );
    w.close("Relationships");
    w.finish_bytes()
}

/// Serialize a `Deck` into a standards-compliant 16:9 OOXML `.pptx` ZIP archive.
pub fn write_pptx(deck: &Deck) -> Vec<u8> {
    let pal = deck.theme.palette();
    let slides: Vec<Slide> = if deck.slides.is_empty() {
        Deck::new_blank(deck.theme).slides
    } else {
        deck.slides.clone()
    };

    let mut owned: Vec<(String, Vec<u8>)> = Vec::with_capacity(14 + slides.len() * 4);
    owned.push((String::from("[Content_Types].xml"), build_content_types(&slides)));
    owned.push((String::from("_rels/.rels"), build_root_rels()));
    owned.push((String::from("docProps/core.xml"), build_core_props(deck)));
    owned.push((
        String::from("ppt/presentation.xml"),
        build_presentation_xml(slides.len()),
    ));
    owned.push((
        String::from("ppt/_rels/presentation.xml.rels"),
        build_presentation_rels(slides.len()),
    ));
    owned.push((String::from("ppt/theme/theme1.xml"), build_theme_xml(pal)));
    owned.push((
        String::from("ppt/slideMasters/slideMaster1.xml"),
        build_slide_master_xml(pal),
    ));
    owned.push((
        String::from("ppt/slideMasters/_rels/slideMaster1.xml.rels"),
        build_slide_master_rels(),
    ));
    owned.push((
        String::from("ppt/slideLayouts/slideLayout1.xml"),
        build_slide_layout_xml(),
    ));
    owned.push((
        String::from("ppt/slideLayouts/_rels/slideLayout1.xml.rels"),
        build_slide_layout_rels(),
    ));
    owned.push((
        String::from("ppt/notesMasters/notesMaster1.xml"),
        build_notes_master_xml(),
    ));
    owned.push((
        String::from("ppt/notesMasters/_rels/notesMaster1.xml.rels"),
        build_notes_master_rels(),
    ));

    for (idx, slide) in slides.iter().enumerate() {
        let n = idx + 1;
        let has_notes = !slide.notes.trim().is_empty();
        owned.push((format!("ppt/slides/slide{n}.xml"), build_slide_xml(slide)));
        owned.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            build_slide_rels(n, has_notes),
        ));
        if has_notes {
            owned.push((
                format!("ppt/notesSlides/notesSlide{n}.xml"),
                build_notes_slide_xml(&slide.notes),
            ));
            owned.push((
                format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
                build_notes_slide_rels(n),
            ));
        }
    }

    let refs: Vec<(&str, &[u8], ZipMethod)> = owned
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice(), ZipMethod::Deflate))
        .collect();
    write_zip(&refs)
}

// ============================================================================
// OOXML .pptx READER
// ============================================================================

fn resolve_rel_path(base_part: &str, target: &str) -> String {
    let t = target.replace('\\', "/");
    if let Some(stripped) = t.strip_prefix('/') {
        return String::from(stripped);
    }
    let mut parts: Vec<&str> = match base_part.rfind('/') {
        Some(idx) => base_part[..idx].split('/').filter(|s| !s.is_empty()).collect(),
        None => Vec::new(),
    };
    for seg in t.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            parts.pop();
        } else {
            parts.push(seg);
        }
    }
    parts.join("/")
}

fn rels_path_for(part: &str) -> String {
    match part.rfind('/') {
        Some(idx) => format!("{}/_rels/{}.rels", &part[..idx], &part[idx + 1..]),
        None => format!("_rels/{part}.rels"),
    }
}

struct RelEntry {
    id: String,
    rel_type: String,
    target: String,
}

fn parse_rels(entries: &[ZipEntry], part: &str) -> Vec<RelEntry> {
    let rp = rels_path_for(part);
    let Some(bytes) = zip_find(entries, &rp) else {
        return Vec::new();
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let Ok(root) = parse_xml(s) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for rel in root.children_named("Relationship") {
        let id = rel.attr("Id").unwrap_or("").to_string();
        let rel_type = rel.attr("Type").unwrap_or("").to_string();
        let target = rel.attr("Target").unwrap_or("").to_string();
        if !target.is_empty() {
            out.push(RelEntry {
                id,
                rel_type,
                target,
            });
        }
    }
    out
}

#[derive(Clone, Copy)]
struct ThemeColors {
    dk1: u32,
    lt1: u32,
    dk2: u32,
    lt2: u32,
    accent1: u32,
    accent2: u32,
    accent3: u32,
    accent4: u32,
    accent5: u32,
    accent6: u32,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            dk1: xrgb(15, 23, 42),
            lt1: xrgb(255, 255, 255),
            dk2: xrgb(30, 41, 59),
            lt2: xrgb(241, 245, 249),
            accent1: xrgb(37, 99, 235),
            accent2: xrgb(234, 88, 12),
            accent3: xrgb(16, 185, 129),
            accent4: xrgb(245, 158, 11),
            accent5: xrgb(99, 102, 241),
            accent6: xrgb(14, 165, 233),
        }
    }
}

impl ThemeColors {
    fn resolve(&self, name: &str) -> Option<u32> {
        match name {
            "dk1" | "tx1" => Some(self.dk1),
            "lt1" | "bg1" => Some(self.lt1),
            "dk2" | "tx2" => Some(self.dk2),
            "lt2" | "bg2" => Some(self.lt2),
            "accent1" => Some(self.accent1),
            "accent2" => Some(self.accent2),
            "accent3" => Some(self.accent3),
            "accent4" => Some(self.accent4),
            "accent5" => Some(self.accent5),
            "accent6" => Some(self.accent6),
            _ => None,
        }
    }
}

fn parse_theme_colors(entries: &[ZipEntry]) -> ThemeColors {
    let mut tc = ThemeColors::default();
    let Some(bytes) = zip_find(entries, "ppt/theme/theme1.xml") else {
        return tc;
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return tc;
    };
    let Ok(root) = parse_xml(s) else {
        return tc;
    };
    let Some(scheme) = root.find_all("clrScheme").into_iter().next() else {
        return tc;
    };
    let extract_slot = |tag: &str| -> Option<u32> {
        let slot = scheme.child(tag)?;
        if let Some(srgb) = slot.child("srgbClr") {
            return srgb.attr("val").and_then(parse_hex6);
        }
        if let Some(sys) = slot.child("sysClr") {
            return sys.attr("lastClr").and_then(parse_hex6);
        }
        None
    };
    if let Some(c) = extract_slot("dk1") { tc.dk1 = c; }
    if let Some(c) = extract_slot("lt1") { tc.lt1 = c; }
    if let Some(c) = extract_slot("dk2") { tc.dk2 = c; }
    if let Some(c) = extract_slot("lt2") { tc.lt2 = c; }
    if let Some(c) = extract_slot("accent1") { tc.accent1 = c; }
    if let Some(c) = extract_slot("accent2") { tc.accent2 = c; }
    if let Some(c) = extract_slot("accent3") { tc.accent3 = c; }
    if let Some(c) = extract_slot("accent4") { tc.accent4 = c; }
    if let Some(c) = extract_slot("accent5") { tc.accent5 = c; }
    if let Some(c) = extract_slot("accent6") { tc.accent6 = c; }
    tc
}

fn extract_solid_fill(parent: &XmlElem, tc: &ThemeColors) -> Option<u32> {
    let sf = parent.child("solidFill")?;
    if let Some(srgb) = sf.child("srgbClr") {
        if let Some(c) = srgb.attr("val").and_then(parse_hex6) {
            return Some(c);
        }
    }
    if let Some(sch) = sf.child("schemeClr") {
        if let Some(c) = sch.attr("val").and_then(|v| tc.resolve(v)) {
            return Some(c);
        }
    }
    None
}

fn parse_xfrm_rect(xfrm: &XmlElem, sld_cx: i64, sld_cy: i64) -> Option<(i32, i32, i32, i32)> {
    let off = xfrm.child("off")?;
    let ext = xfrm.child("ext")?;
    let x_emu: i64 = off.attr("x")?.parse().ok()?;
    let y_emu: i64 = off.attr("y")?.parse().ok()?;
    let w_emu: i64 = ext.attr("cx")?.parse().ok()?;
    let h_emu: i64 = ext.attr("cy")?.parse().ok()?;
    let cx = sld_cx.max(1);
    let cy = sld_cy.max(1);
    let x = ((x_emu * (SLIDE_W as i64) + cx / 2) / cx) as i32;
    let y = ((y_emu * (SLIDE_H as i64) + cy / 2) / cy) as i32;
    let w = ((w_emu * (SLIDE_W as i64) + cx / 2) / cx).max(20) as i32;
    let h = ((h_emu * (SLIDE_H as i64) + cy / 2) / cy).max(16) as i32;
    Some((x, y, w, h))
}

fn extract_txbody(
    tx_body: &XmlElem,
    tc: &ThemeColors,
    default_fg: u32,
    default_size: u16,
    default_bold: bool,
) -> (String, u16, bool, u32, bool) {
    let mut lines: Vec<String> = Vec::new();
    let mut font_size = default_size;
    let mut bold = default_bold;
    let mut color = default_fg;
    let mut seen_style = false;
    let mut has_bullets = false;

    for p in tx_body.children_named("p") {
        if let Some(ppr) = p.child("pPr") {
            if ppr.child("buChar").is_some() || ppr.child("buAutoNum").is_some() {
                if ppr.child("buNone").is_none() {
                    has_bullets = true;
                }
            }
            if !seen_style {
                if let Some(def) = ppr.child("defRPr") {
                    if let Some(sz) = def.attr("sz").and_then(|v| v.parse::<u32>().ok()) {
                        font_size = (sz / 100).clamp(10, 48) as u16;
                    }
                    if let Some(b) = def.attr("b") {
                        bold = b == "1" || b.eq_ignore_ascii_case("true");
                    }
                    if let Some(c) = extract_solid_fill(def, tc) {
                        color = c;
                    }
                }
            }
        }
        let mut line = String::new();
        for ch in p.child_elems() {
            match ch.local() {
                "r" => {
                    if !seen_style {
                        if let Some(rpr) = ch.child("rPr") {
                            if let Some(sz) = rpr.attr("sz").and_then(|v| v.parse::<u32>().ok()) {
                                font_size = (sz / 100).clamp(10, 48) as u16;
                            }
                            if let Some(b) = rpr.attr("b") {
                                bold = b == "1" || b.eq_ignore_ascii_case("true");
                            }
                            if let Some(c) = extract_solid_fill(rpr, tc) {
                                color = c;
                            }
                            seen_style = true;
                        }
                    }
                    if let Some(t) = ch.child("t") {
                        line.push_str(&t.text_content());
                    }
                }
                "fld" => {
                    if let Some(t) = ch.child("t") {
                        line.push_str(&t.text_content());
                    }
                }
                "br" => {
                    lines.push(core::mem::take(&mut line));
                }
                _ => {}
            }
        }
        lines.push(line);
    }

    // Trim trailing empty lines introduced only by empty endPara placeholders
    while lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let text = lines.join("\n");
    (text, font_size, bold, color, has_bullets)
}

fn parse_notes_text(entries: &[ZipEntry], notes_part: &str) -> String {
    let Some(bytes) = zip_find(entries, notes_part) else {
        return String::new();
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return String::new();
    };
    let Ok(root) = parse_xml(s) else {
        return String::new();
    };
    let tc = ThemeColors::default();
    let sps = root.find_all("sp");
    // Prefer the official notes body placeholder `<p:ph type="body"/>`
    for sp in &sps {
        let is_body = sp
            .child("nvSpPr")
            .and_then(|n| n.child("nvPr"))
            .and_then(|n| n.child("ph"))
            .and_then(|ph| ph.attr("type"))
            == Some("body");
        if is_body {
            if let Some(tx) = sp.child("txBody") {
                let (txt, _, _, _, _) = extract_txbody(tx, &tc, 0, 12, false);
                return txt;
            }
        }
    }
    // Fallback: first non-sldNum text body
    for sp in &sps {
        let ph_type = sp
            .child("nvSpPr")
            .and_then(|n| n.child("nvPr"))
            .and_then(|n| n.child("ph"))
            .and_then(|ph| ph.attr("type"));
        if ph_type == Some("sldNum") {
            continue;
        }
        if let Some(tx) = sp.child("txBody") {
            let (txt, _, _, _, _) = extract_txbody(tx, &tc, 0, 12, false);
            if !txt.trim().is_empty() {
                return txt;
            }
        }
    }
    String::new()
}

fn slide_number_from_path(path: &str) -> u32 {
    let base = path.rsplit('/').next().unwrap_or(path);
    let stem = base.strip_suffix(".xml").unwrap_or(base);
    let digits: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().unwrap_or(u32::MAX)
}

fn default_placeholder_rect(ph_type: Option<&str>) -> (i32, i32, i32, i32, TextRole, u16, bool) {
    match ph_type {
        Some("ctrTitle") => (80, 140, 800, 110, TextRole::Title, 38, true),
        Some("title") => (56, 36, 848, 72, TextRole::Title, 30, true),
        Some("subTitle") => (80, 266, 800, 84, TextRole::Subtitle, 20, false),
        Some("body") | Some("obj") => (56, 126, 848, 360, TextRole::Bullets, 18, false),
        _ => (56, 120, 848, 120, TextRole::Body, 16, false),
    }
}

/// Parse a real `.pptx` archive created by DeckStudio Pro, PowerPoint, LibreOffice, or `python-pptx`.
pub fn parse_pptx(bytes: &[u8]) -> Result<Deck, String> {
    let entries = parse_zip(bytes)?;
    let tc = parse_theme_colors(&entries);

    // 1. Metadata from docProps/core.xml
    let mut deck_title = String::from("Imported Presentation");
    let mut deck_author = String::from("Unknown");
    if let Some(core_bytes) = zip_find(&entries, "docProps/core.xml") {
        if let Ok(s) = core::str::from_utf8(core_bytes) {
            if let Ok(root) = parse_xml(s) {
                if let Some(t) = root.child("title") {
                    let v = t.text_content();
                    if !v.trim().is_empty() {
                        deck_title = v.trim().to_string();
                    }
                }
                if let Some(c) = root.child("creator") {
                    let v = c.text_content();
                    if !v.trim().is_empty() {
                        deck_author = v.trim().to_string();
                    }
                }
            }
        }
    }

    // 2. Slide size & ordered slide part paths from ppt/presentation.xml + rels
    let mut sld_cx: i64 = EMU_SLIDE_W;
    let mut sld_cy: i64 = EMU_SLIDE_H;
    let mut slide_paths: Vec<String> = Vec::new();

    if let Some(pres_bytes) = zip_find(&entries, "ppt/presentation.xml") {
        let pres_str = core::str::from_utf8(pres_bytes)
            .map_err(|_| String::from("ppt/presentation.xml is not valid UTF-8"))?;
        let pres_root = parse_xml(pres_str)?;
        if let Some(sz) = pres_root.child("sldSz") {
            if let Some(cx) = sz.attr("cx").and_then(|v| v.parse::<i64>().ok()) {
                if cx > 0 {
                    sld_cx = cx;
                }
            }
            if let Some(cy) = sz.attr("cy").and_then(|v| v.parse::<i64>().ok()) {
                if cy > 0 {
                    sld_cy = cy;
                }
            }
        }
        let rels = parse_rels(&entries, "ppt/presentation.xml");
        if let Some(lst) = pres_root.child("sldIdLst") {
            for sld_id in lst.children_named("sldId") {
                if let Some(rid) = sld_id.attr("id") {
                    // Notice XmlElem::attr checks exact key first; `sldId` has both `id` and `r:id`!
                    // Explicitly look up `"r:id"` first so we never confuse numeric `id="256"` with `r:id="rId4"`.
                    let _ = rid;
                }
                let rel_id = sld_id
                    .attrs
                    .iter()
                    .find(|(k, _)| k == "r:id" || k.ends_with(":id"))
                    .map(|(_, v)| v.as_str());
                if let Some(rid) = rel_id {
                    if let Some(rel) = rels.iter().find(|r| r.id == rid) {
                        slide_paths.push(resolve_rel_path("ppt/presentation.xml", &rel.target));
                    }
                }
            }
        }
    }

    // Numeric fallback if presentation.xml / rels omitted slide links
    if slide_paths.is_empty() {
        let mut found: Vec<String> = entries
            .iter()
            .filter(|e| {
                let low = e.name.to_ascii_lowercase();
                low.starts_with("ppt/slides/slide") && low.ends_with(".xml")
            })
            .map(|e| e.name.clone())
            .collect();
        found.sort_by_key(|p| slide_number_from_path(p));
        slide_paths = found;
    }

    if slide_paths.is_empty() {
        return Err(String::from("No slides found in .pptx archive"));
    }

    let mut next_id: u32 = 1;
    let mut alloc_id = || -> u32 {
        let v = next_id;
        next_id += 1;
        v
    };

    let mut slides: Vec<Slide> = Vec::with_capacity(slide_paths.len());
    for spath in &slide_paths {
        let Some(sbytes) = zip_find(&entries, spath) else {
            continue;
        };
        let Ok(sstr) = core::str::from_utf8(sbytes) else {
            continue;
        };
        let Ok(sroot) = parse_xml(sstr) else {
            continue;
        };

        let c_sld = match sroot.child("cSld") {
            Some(c) => c,
            None => continue,
        };

        // Background color (default clean white if slide inherits light master)
        let mut bg_color = tc.lt1;
        if let Some(bg) = c_sld.child("bg") {
            if let Some(bg_pr) = bg.child("bgPr") {
                if let Some(c) = extract_solid_fill(bg_pr, &tc) {
                    bg_color = c;
                }
            } else if let Some(bg_ref) = bg.child("bgRef") {
                if let Some(c) = bg_ref
                    .child("srgbClr")
                    .and_then(|e| e.attr("val"))
                    .and_then(parse_hex6)
                    .or_else(|| {
                        bg_ref
                            .child("schemeClr")
                            .and_then(|e| e.attr("val"))
                            .and_then(|v| tc.resolve(v))
                    })
                {
                    bg_color = c;
                }
            }
        }
        let default_fg = if luma(bg_color) < 128 {
            xrgb(248, 250, 252)
        } else {
            xrgb(15, 23, 42)
        };

        let mut elements: Vec<SlideElement> = Vec::new();
        let mut has_table = false;

        if let Some(sp_tree) = c_sld.child("spTree") {
            // Iterative traversal of spTree + nested grpSp (zero recursion!)
            let mut stack: Vec<&XmlElem> = sp_tree.child_elems().collect();
            stack.reverse();
            while let Some(node) = stack.pop() {
                match node.local() {
                    "grpSp" => {
                        let mut subs: Vec<&XmlElem> = node.child_elems().collect();
                        subs.reverse();
                        stack.extend(subs);
                    }
                    "sp" => {
                        let nv_sp = node.child("nvSpPr");
                        let tx_box_attr = nv_sp
                            .and_then(|n| n.child("cNvSpPr"))
                            .and_then(|c| c.attr("txBox"))
                            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                            .unwrap_or(false);
                        let ph_type = nv_sp
                            .and_then(|n| n.child("nvPr"))
                            .and_then(|n| n.child("ph"))
                            .and_then(|ph| ph.attr("type"));
                        let has_ph = nv_sp
                            .and_then(|n| n.child("nvPr"))
                            .and_then(|n| n.child("ph"))
                            .is_some();

                        let (def_x, def_y, def_w, def_h, def_role, def_sz, def_bold) =
                            default_placeholder_rect(ph_type);

                        let sp_pr = node.child("spPr");
                        let (x, y, w, h) = sp_pr
                            .and_then(|sp| sp.child("xfrm"))
                            .and_then(|xf| parse_xfrm_rect(xf, sld_cx, sld_cy))
                            .unwrap_or((def_x, def_y, def_w, def_h));

                        let prst = sp_pr
                            .and_then(|sp| sp.child("prstGeom"))
                            .and_then(|g| g.attr("prst"))
                            .unwrap_or("rect");
                        let fill = sp_pr.and_then(|sp| extract_solid_fill(sp, &tc));
                        let stroke = sp_pr
                            .and_then(|sp| sp.child("ln"))
                            .and_then(|ln| extract_solid_fill(ln, &tc));

                        let (text, font_size, bold, color, has_bullets) =
                            if let Some(tx) = node.child("txBody") {
                                extract_txbody(tx, &tc, default_fg, def_sz, def_bold)
                            } else {
                                (String::new(), def_sz, def_bold, default_fg, false)
                            };

                        // Skip completely empty invisible placeholders
                        if text.trim().is_empty() && fill.is_none() && stroke.is_none() {
                            continue;
                        }

                        let is_textbox = tx_box_attr
                            || has_ph
                            || (prst == "rect" && fill.is_none() && !text.trim().is_empty());

                        let kind = if is_textbox {
                            let role = if has_bullets {
                                TextRole::Bullets
                            } else if has_ph {
                                def_role
                            } else if font_size >= 26 {
                                TextRole::Title
                            } else if font_size >= 19 && !bold {
                                TextRole::Subtitle
                            } else {
                                TextRole::Body
                            };
                            ElementKind::TextBox {
                                text,
                                role,
                                font_size,
                                bold,
                                color,
                                fill,
                                border: stroke,
                            }
                        } else {
                            let shape_fill = fill.unwrap_or(tc.accent1);
                            let lbl_col = if node.child("txBody").is_some() {
                                color
                            } else if luma(shape_fill) > 155 {
                                xrgb(15, 23, 42)
                            } else {
                                xrgb(248, 250, 252)
                            };
                            ElementKind::Shape {
                                shape: ShapeKind::from_ooxml_prst(prst),
                                fill: shape_fill,
                                stroke,
                                label: text,
                                label_color: lbl_col,
                                font_size,
                                bold,
                            }
                        };

                        let mut el = SlideElement {
                            id: alloc_id(),
                            x,
                            y,
                            w,
                            h,
                            kind,
                        };
                        el.clamp_to_slide();
                        elements.push(el);
                    }
                    "graphicFrame" => {
                        let tbl_opt = node.find_all("tbl").into_iter().next();
                        if let Some(tbl) = tbl_opt {
                            let (x, y, w, h) = node
                                .child("xfrm")
                                .and_then(|xf| parse_xfrm_rect(xf, sld_cx, sld_cy))
                                .unwrap_or((56, 120, 848, 280));
                            let mut rows: Vec<Vec<String>> = Vec::new();
                            let mut header_bg = tc.accent1;
                            let mut cell_bg = if luma(bg_color) < 128 {
                                xrgb(30, 41, 59)
                            } else {
                                xrgb(255, 255, 255)
                            };
                            let cell_alt_bg = if luma(bg_color) < 128 {
                                xrgb(22, 33, 52)
                            } else {
                                xrgb(241, 245, 249)
                            };
                            for (r_idx, tr) in tbl.children_named("tr").enumerate() {
                                let mut row_cells = Vec::new();
                                for tc_el in tr.children_named("tc") {
                                    if let Some(tc_pr) = tc_el.child("tcPr") {
                                        if let Some(c) = extract_solid_fill(tc_pr, &tc) {
                                            if r_idx == 0 {
                                                header_bg = c;
                                            } else if r_idx == 1 {
                                                cell_bg = c;
                                            }
                                        }
                                    }
                                    let cell_text = if let Some(tx) = tc_el.child("txBody") {
                                        let (t, _, _, _, _) =
                                            extract_txbody(tx, &tc, default_fg, 13, false);
                                        t
                                    } else {
                                        String::new()
                                    };
                                    row_cells.push(cell_text);
                                }
                                if !row_cells.is_empty() {
                                    rows.push(row_cells);
                                }
                            }
                            if !rows.is_empty() {
                                has_table = true;
                                let header_fg = if luma(header_bg) > 155 {
                                    xrgb(15, 23, 42)
                                } else {
                                    xrgb(255, 255, 255)
                                };
                                let mut el = SlideElement {
                                    id: alloc_id(),
                                    x,
                                    y,
                                    w,
                                    h,
                                    kind: ElementKind::Table {
                                        rows,
                                        header_bg,
                                        header_fg,
                                        cell_bg,
                                        cell_alt_bg,
                                        cell_fg: default_fg,
                                        border: xrgb(148, 163, 184),
                                    },
                                };
                                el.clamp_to_slide();
                                elements.push(el);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Speaker notes via slide's .rels
        let slide_rels = parse_rels(&entries, spath);
        let mut notes = String::new();
        for rel in &slide_rels {
            if rel.rel_type.ends_with("/notesSlide")
                || rel.target.to_ascii_lowercase().contains("notesslide")
            {
                let notes_path = resolve_rel_path(spath, &rel.target);
                notes = parse_notes_text(&entries, &notes_path);
                if !notes.is_empty() {
                    break;
                }
            }
        }

        let layout = if has_table {
            LayoutKind::DataTable
        } else if slides.is_empty() {
            LayoutKind::TitleCover
        } else {
            LayoutKind::TitleBullets
        };

        slides.push(Slide {
            id: alloc_id(),
            layout,
            bg_color,
            elements,
            notes,
        });
    }

    if slides.is_empty() {
        return Err(String::from("Failed to parse any slides from .pptx"));
    }

    let theme = ThemeKind::from_bg_color(slides[0].bg_color);
    Ok(Deck {
        title: deck_title,
        author: deck_author,
        theme,
        slides,
        next_id,
    })
}

// ============================================================================
// MULTI-PAGE 16:9 PDF 1.4 EXPORTER
// ============================================================================

fn wrap_pdf_lines(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(8);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in raw.split_whitespace() {
            let need = if cur.is_empty() {
                word.chars().count()
            } else {
                cur.chars().count() + 1 + word.chars().count()
            };
            if !cur.is_empty() && need > limit {
                out.push(cur);
                cur = String::from(word);
            } else {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

/// Export every slide in `deck` as a 16:9 widescreen PDF 1.4 page (`960 x 540 pt`).
pub fn export_pdf(deck: &Deck) -> Vec<u8> {
    let mut doc = PdfDoc::new(&deck.title);
    doc.author = deck.author.clone();
    let total = deck.slides.len().max(1);

    for (idx, slide) in deck.slides.iter().enumerate() {
        let mut page = PdfPage::slide_16x9();
        page.fill_rect(0, 0, SLIDE_W, SLIDE_H, to_pdf_color(slide.bg_color));

        for el in &slide.elements {
            match &el.kind {
                ElementKind::Shape {
                    shape,
                    fill,
                    stroke,
                    label,
                    label_color,
                    font_size,
                    bold,
                } => {
                    let fill_c = to_pdf_color(*fill);
                    match shape {
                        ShapeKind::Rect | ShapeKind::RoundRect => {
                            page.fill_rect(el.x, el.y, el.w, el.h, fill_c);
                            if let Some(st) = stroke {
                                page.stroke_rect(el.x, el.y, el.w, el.h, to_pdf_color(*st), 15);
                            }
                        }
                        ShapeKind::Ellipse => {
                            // Draw inscribed fill + 4 cubic Bezier quadrants approximating ellipse
                            let rx = el.w / 2;
                            let ry = el.h / 2;
                            let cx = el.x + rx;
                            let cy = el.y + ry;
                            // Soft inner box fill + Bezier contour
                            page.fill_rect(
                                el.x + rx / 5,
                                el.y + ry / 5,
                                (el.w * 3) / 5,
                                (el.h * 3) / 5,
                                fill_c,
                            );
                            let kx = (rx * 55) / 100;
                            let ky = (ry * 55) / 100;
                            let outline_c = to_pdf_color(stroke.unwrap_or(*fill));
                            page.draw_bezier(cx, el.y, cx + kx, el.y, el.x + el.w, cy - ky, el.x + el.w, cy, outline_c, 22);
                            page.draw_bezier(el.x + el.w, cy, el.x + el.w, cy + ky, cx + kx, el.y + el.h, cx, el.y + el.h, outline_c, 22);
                            page.draw_bezier(cx, el.y + el.h, cx - kx, el.y + el.h, el.x, cy + ky, el.x, cy, outline_c, 22);
                            page.draw_bezier(el.x, cy, el.x, cy - ky, cx - kx, el.y, cx, el.y, outline_c, 22);
                        }
                        ShapeKind::Arrow => {
                            let shaft_w = (el.w * 65) / 100;
                            let shaft_h = (el.h * 56) / 100;
                            let shaft_y = el.y + (el.h - shaft_h) / 2;
                            page.fill_rect(el.x, shaft_y, shaft_w, shaft_h, fill_c);
                            page.fill_rect(
                                el.x + shaft_w,
                                el.y + el.h / 5,
                                el.w - shaft_w,
                                (el.h * 3) / 5,
                                fill_c,
                            );
                            let tip_x = el.x + el.w;
                            let mid_y = el.y + el.h / 2;
                            page.draw_line(el.x + shaft_w, el.y, tip_x, mid_y, fill_c, 20);
                            page.draw_line(el.x + shaft_w, el.y + el.h, tip_x, mid_y, fill_c, 20);
                        }
                    }

                    if !label.trim().is_empty() {
                        let f = if *bold {
                            PdfFont::HelveticaBold
                        } else {
                            PdfFont::Helvetica
                        };
                        let sz = (*font_size as i32).clamp(10, 36);
                        let max_ch = ((el.w - 16) * 10 / (sz * 6).max(1)).max(8) as usize;
                        let lines = wrap_pdf_lines(label, max_ch);
                        let lh = sz + 5;
                        let block_h = (lines.len() as i32) * lh;
                        let start_y = el.y + (el.h - block_h) / 2 + sz;
                        for (li, line) in lines.iter().enumerate() {
                            let ly = start_y + (li as i32) * lh;
                            if ly > el.y + el.h - 4 {
                                break;
                            }
                            if !line.is_empty() {
                                page.draw_text(
                                    el.x + 14,
                                    ly,
                                    sz,
                                    f,
                                    to_pdf_color(*label_color),
                                    line,
                                );
                            }
                        }
                    }
                }
                ElementKind::TextBox {
                    text,
                    role,
                    font_size,
                    bold,
                    color,
                    fill,
                    border,
                } => {
                    if let Some(f) = fill {
                        page.fill_rect(el.x, el.y, el.w, el.h, to_pdf_color(*f));
                    }
                    if let Some(b) = border {
                        page.stroke_rect(el.x, el.y, el.w, el.h, to_pdf_color(*b), 12);
                    }
                    let f = if *bold {
                        PdfFont::HelveticaBold
                    } else {
                        PdfFont::Helvetica
                    };
                    let sz = (*font_size as i32).clamp(10, 42);
                    let max_ch = ((el.w - 24) * 10 / (sz * 6).max(1)).max(12) as usize;
                    let lh = sz + 7;
                    let mut y_cur = el.y + sz + 10;
                    for raw_para in text.split('\n') {
                        let prefixed = if *role == TextRole::Bullets && !raw_para.trim().is_empty()
                        {
                            format!("- {raw_para}")
                        } else {
                            String::from(raw_para)
                        };
                        for wrapped in wrap_pdf_lines(&prefixed, max_ch) {
                            if y_cur > el.y + el.h - 4 {
                                break;
                            }
                            if !wrapped.is_empty() {
                                page.draw_text(
                                    el.x + 12,
                                    y_cur,
                                    sz,
                                    f,
                                    to_pdf_color(*color),
                                    &wrapped,
                                );
                            }
                            y_cur += lh;
                        }
                    }
                }
                ElementKind::Table {
                    rows,
                    header_bg,
                    header_fg,
                    cell_bg,
                    cell_alt_bg,
                    cell_fg,
                    border,
                } => {
                    let nr = rows.len().max(1) as i32;
                    let nc = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1) as i32;
                    let cw = el.w / nc;
                    let rh = el.h / nr;
                    for (ri, row) in rows.iter().enumerate() {
                        let is_hdr = ri == 0;
                        let bg = if is_hdr {
                            *header_bg
                        } else if ri % 2 == 1 {
                            *cell_bg
                        } else {
                            *cell_alt_bg
                        };
                        let fg = if is_hdr { *header_fg } else { *cell_fg };
                        let ry = el.y + (ri as i32) * rh;
                        for ci in 0..(nc as usize) {
                            let cx = el.x + (ci as i32) * cw;
                            page.fill_rect(cx, ry, cw, rh, to_pdf_color(bg));
                            page.stroke_rect(cx, ry, cw, rh, to_pdf_color(*border), 10);
                            if let Some(cell) = row.get(ci) {
                                if !cell.is_empty() {
                                    let f = if is_hdr {
                                        PdfFont::HelveticaBold
                                    } else {
                                        PdfFont::Helvetica
                                    };
                                    let max_c = ((cw - 16) / 7).max(4) as usize;
                                    let shown: String = cell.chars().take(max_c).collect();
                                    page.draw_text(
                                        cx + 8,
                                        ry + rh / 2 + 5,
                                        12,
                                        f,
                                        to_pdf_color(fg),
                                        &shown,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // Subtle footer with slide counter
        let footer_fg = if luma(slide.bg_color) < 128 {
            xrgb(148, 163, 184)
        } else {
            xrgb(100, 116, 139)
        };
        let footer = format!("DeckStudio Pro  |  Slide {} / {}", idx + 1, total);
        page.draw_text(
            SLIDE_W - 220,
            SLIDE_H - 14,
            10,
            PdfFont::Helvetica,
            to_pdf_color(footer_fg),
            &footer,
        );

        doc.add_page(page);
    }

    doc.finish()
}
