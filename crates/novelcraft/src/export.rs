//! NovelCraft — Real publishing interoperability & lossless project persistence:
//! - Standards-compliant EPUB 3 e-book (`/home/novel.epub`) via `studio_io::write_zip`
//!   (`mimetype` stored uncompressed FIRST, `META-INF/container.xml`, `OEBPS/content.opf`,
//!   `OEBPS/nav.xhtml`, `OEBPS/style.css`, and per-chapter `OEBPS/chN.xhtml` compatible with
//!   FreeModOS `BookRead`, Apple Books, and Calibre).
//! - Compiled Manuscript Markdown (`/home/manuscript.md`).
//! - Print-Ready A4 Manuscript PDF 1.4 (`/home/manuscript.pdf`) via `studio_io::PdfDoc`.
//! - Lossless `.novel.json` project round-trip serializer & parser (`no_std + alloc`).

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use studio_io::{escape_xml, write_zip, PdfColor, PdfDoc, PdfFont, PdfPage, XmlWriter, ZipMethod};

use crate::engine::NovelDocument;
use crate::model::{
    format_commas, BibleCard, BibleKind, ChapterMeta, EditorTheme, Scene, SceneSnapshot,
    SceneStatus, TextMetrics, MAX_DAILY_GOAL, MIN_DAILY_GOAL,
};

// ============================================================================
// Chapter Grouping Helper
// ============================================================================

struct CompiledChapter<'a> {
    title: String,
    scenes: Vec<&'a Scene>,
}

fn group_chapters(doc: &NovelDocument) -> Vec<CompiledChapter<'_>> {
    let mut map: BTreeMap<u32, Vec<&Scene>> = BTreeMap::new();
    for sc in &doc.scenes {
        map.entry(sc.chapter).or_default().push(sc);
    }
    let mut out = Vec::new();
    for (num, scenes) in map {
        let title = doc.chapter_title(num);
        out.push(CompiledChapter { title, scenes });
    }
    out
}

// ============================================================================
// 1. Standards-Compliant EPUB 3 E-Book Builder (via studio_io::write_zip)
// ============================================================================

pub fn build_epub_bytes(doc: &NovelDocument) -> Vec<u8> {
    let compiled = group_chapters(doc);

    // 1) META-INF/container.xml
    let mut container = XmlWriter::new();
    container.raw("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    container.open(
        "container",
        &[
            ("version", "1.0"),
            ("xmlns", "urn:oasis:names:tc:opendocument:xmlns:container"),
        ],
    );
    container.raw("\n  ");
    container.open("rootfiles", &[]);
    container.raw("\n    ");
    container.empty(
        "rootfile",
        &[
            ("full-path", "OEBPS/content.opf"),
            ("media-type", "application/oebps-package+xml"),
        ],
    );
    container.raw("\n  ");
    container.close("rootfiles");
    container.raw("\n");
    container.close("container");
    container.raw("\n");
    let container_bytes = container.finish_bytes();

    // 2) OEBPS/style.css
    let css_bytes = concat!(
        "body { font-family: serif; line-height: 1.75; margin: 1.4em; color: #1f2430; }\n",
        "h1 { font-size: 1.55em; border-bottom: 1px solid #cbd5e1; padding-bottom: 0.35em; margin-top: 0.6em; }\n",
        "h2 { font-size: 1.15em; color: #475569; margin-top: 1.4em; margin-bottom: 0.6em; }\n",
        "p { text-indent: 1em; margin: 0.65em 0; }\n",
        "hr { border: 0; border-top: 1px solid #cbd5e1; width: 35%; margin: 1.6em auto; }\n",
    )
    .as_bytes()
    .to_vec();

    // 3) Per-chapter valid EPUB 3 XHTML documents (`OEBPS/ch1.xhtml`, ...)
    let mut chapter_files: Vec<(String, String, String, Vec<u8>)> = Vec::new();
    if compiled.is_empty() {
        let html = build_chapter_xhtml(
            &doc.title,
            &[&Scene {
                id: 1,
                chapter: 1,
                title: String::from("Opening"),
                status: SceneStatus::Draft,
                synopsis: String::new(),
                notes: String::new(),
                body: String::from("(Empty manuscript)"),
                snapshots: Vec::new(),
            }],
        );
        chapter_files.push((
            String::from("ch1"),
            String::from("ch1.xhtml"),
            doc.title.clone(),
            html.into_bytes(),
        ));
    } else {
        for (idx, ch) in compiled.iter().enumerate() {
            let ordinal = idx + 1;
            let id = format!("ch{ordinal}");
            let href = format!("ch{ordinal}.xhtml");
            let xhtml = build_chapter_xhtml(&ch.title, &ch.scenes);
            chapter_files.push((id, href, ch.title.clone(), xhtml.into_bytes()));
        }
    }

    // 4) OEBPS/nav.xhtml (EPUB 3 Navigation Document)
    let mut nav = String::with_capacity(1024);
    nav.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    nav.push_str("<!DOCTYPE html>\n");
    nav.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"ko\" lang=\"ko\">\n");
    nav.push_str("<head>\n  <meta charset=\"utf-8\"/>\n  <title>");
    nav.push_str(&escape_xml(&doc.title));
    nav.push_str(" — Table of Contents</title>\n  <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n");
    nav.push_str("<body>\n  <nav epub:type=\"toc\" id=\"toc\">\n    <h1>");
    nav.push_str(&escape_xml(&doc.title));
    nav.push_str("</h1>\n    <ol>\n");
    for (_, href, ch_title, _) in &chapter_files {
        nav.push_str("      <li><a href=\"");
        nav.push_str(&escape_xml(href));
        nav.push_str("\">");
        nav.push_str(&escape_xml(ch_title));
        nav.push_str("</a></li>\n");
    }
    nav.push_str("    </ol>\n  </nav>\n</body>\n</html>\n");
    let nav_bytes = nav.into_bytes();

    // 5) OEBPS/content.opf (EPUB 3 Package Document)
    let mut opf = String::with_capacity(1536);
    opf.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    opf.push_str("<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\" xml:lang=\"ko\">\n");
    opf.push_str("  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    opf.push_str("    <dc:identifier id=\"bookid\">urn:uuid:novelcraft-freemodos-v01</dc:identifier>\n");
    opf.push_str("    <dc:title>");
    opf.push_str(&escape_xml(&doc.title));
    opf.push_str("</dc:title>\n");
    opf.push_str("    <dc:creator>");
    opf.push_str(&escape_xml(&doc.author));
    opf.push_str("</dc:creator>\n");
    opf.push_str("    <dc:language>ko</dc:language>\n");
    opf.push_str("    <dc:subject>");
    opf.push_str(&escape_xml(&doc.genre));
    opf.push_str("</dc:subject>\n");
    opf.push_str("    <meta property=\"dcterms:modified\">2026-12-26T00:00:00Z</meta>\n");
    opf.push_str("  </metadata>\n");
    opf.push_str("  <manifest>\n");
    opf.push_str("    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n");
    opf.push_str("    <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n");
    for (id, href, _, _) in &chapter_files {
        opf.push_str("    <item id=\"");
        opf.push_str(&escape_xml(id));
        opf.push_str("\" href=\"");
        opf.push_str(&escape_xml(href));
        opf.push_str("\" media-type=\"application/xhtml+xml\"/>\n");
    }
    opf.push_str("  </manifest>\n");
    opf.push_str("  <spine>\n");
    for (id, _, _, _) in &chapter_files {
        opf.push_str("    <itemref idref=\"");
        opf.push_str(&escape_xml(id));
        opf.push_str("\"/>\n");
    }
    opf.push_str("  </spine>\n");
    opf.push_str("</package>\n");
    let opf_bytes = opf.into_bytes();

    // Assemble ZIP entries: `mimetype` MUST be entry 0 and stored uncompressed!
    let mut owned_paths: Vec<String> = Vec::with_capacity(chapter_files.len());
    for (_, href, _, _) in &chapter_files {
        owned_paths.push(format!("OEBPS/{href}"));
    }

    let mut entries: Vec<(&str, &[u8], ZipMethod)> = Vec::with_capacity(5 + chapter_files.len());
    entries.push(("mimetype", b"application/epub+zip", ZipMethod::Store));
    entries.push(("META-INF/container.xml", &container_bytes, ZipMethod::Deflate));
    entries.push(("OEBPS/content.opf", &opf_bytes, ZipMethod::Deflate));
    entries.push(("OEBPS/nav.xhtml", &nav_bytes, ZipMethod::Deflate));
    entries.push(("OEBPS/style.css", &css_bytes, ZipMethod::Deflate));
    for (i, (_, _, _, bytes)) in chapter_files.iter().enumerate() {
        entries.push((owned_paths[i].as_str(), bytes.as_slice(), ZipMethod::Deflate));
    }

    write_zip(&entries)
}

fn build_chapter_xhtml(chapter_title: &str, scenes: &[&Scene]) -> String {
    let mut x = String::with_capacity(1024);
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str("<!DOCTYPE html>\n");
    x.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"ko\" lang=\"ko\">\n");
    x.push_str("<head>\n  <meta charset=\"utf-8\"/>\n  <title>");
    x.push_str(&escape_xml(chapter_title));
    x.push_str("</title>\n  <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n");
    x.push_str("<body>\n  <h1>");
    x.push_str(&escape_xml(chapter_title));
    x.push_str("</h1>\n");

    for (si, sc) in scenes.iter().enumerate() {
        if si > 0 {
            x.push_str("  <hr/>\n");
        }
        x.push_str("  <h2>");
        x.push_str(&escape_xml(&sc.title));
        x.push_str("</h2>\n");
        let normalized = sc.body.replace("\r\n", "\n").replace('\r', "\n");
        for raw_line in normalized.split('\n') {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if line == "***" || line == "---" || line == "* * *" {
                x.push_str("  <hr/>\n");
            } else {
                x.push_str("  <p>");
                x.push_str(&escape_xml(line));
                x.push_str("</p>\n");
            }
        }
    }

    x.push_str("</body>\n</html>\n");
    x
}

// ============================================================================
// 2. Compiled Manuscript Markdown Builder (`/home/manuscript.md`)
// ============================================================================

pub fn build_markdown(doc: &NovelDocument) -> String {
    let m = doc.metrics();
    let compiled = group_chapters(doc);
    let mut out = String::with_capacity(4096);

    out.push_str(&format!("# {}\n\n", doc.title));
    out.push_str(&format!("- **Author**: {}\n", doc.author));
    out.push_str(&format!("- **Genre**: {}\n", doc.genre));
    out.push_str(&format!(
        "- **Metrics**: {} words | {} chars (incl. spaces) / {} chars (no spaces) | 200자 원고지 {} ({}장) | ~{} min read\n",
        format_commas(m.total.words),
        format_commas(m.total.chars_with_spaces),
        format_commas(m.total.chars_no_spaces),
        m.total.format_wongoji(),
        m.total.wongoji_sheets,
        m.total.reading_minutes
    ));
    out.push_str(&format!(
        "- **Daily Goal**: {} / {} chars ({}%)\n\n",
        format_commas(m.total.chars_with_spaces),
        format_commas(m.daily_goal),
        m.goal_pct
    ));
    out.push_str("---\n\n");

    for ch in &compiled {
        out.push_str(&format!("## {}\n\n", ch.title));
        for (si, sc) in ch.scenes.iter().enumerate() {
            if si > 0 {
                out.push_str("\n---\n\n");
            }
            let sm = TextMetrics::from_text(&sc.body);
            out.push_str(&format!(
                "### {} [{}]\n\n",
                sc.title,
                sc.status.label()
            ));
            if !sc.synopsis.trim().is_empty() {
                out.push_str(&format!("> *Synopsis*: {}\n\n", sc.synopsis.trim()));
            }
            let body = sc.body.replace("\r\n", "\n").replace('\r', "\n");
            out.push_str(body.trim());
            out.push_str(&format!(
                "\n\n<!-- {} chars / {} / {} words -->\n\n",
                sm.chars_with_spaces,
                sm.format_wongoji(),
                sm.words
            ));
        }
    }

    if !doc.cards.is_empty() {
        out.push_str("---\n\n## Story Bible\n\n");
        for card in &doc.cards {
            out.push_str(&format!(
                "### {} ({})\n- **Role**: {}\n- **Traits**: {}\n\n{}\n\n",
                card.name,
                card.kind.label(),
                card.role,
                card.traits,
                card.notes
            ));
        }
    }

    out
}

// ============================================================================
// 3. Print-Ready A4 Manuscript PDF 1.4 Builder (`/home/manuscript.pdf`)
// ============================================================================

/// Pure-integer Hangul syllable -> Revised Romanization transliterator so Base-14 PDF
/// Helvetica typography renders bilingual Korean/English prose legibly with ZERO `?` glyphs.
pub fn to_pdf_ascii(input: &str) -> String {
    const CHO: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
        "p", "h",
    ];
    const JUNG: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    const JONG: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "p", "l", "l", "p", "l", "m", "p",
        "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];

    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let s = (code - 0xAC00) as usize;
            let cho = s / 588;
            let jung = (s % 588) / 28;
            let jong = s % 28;
            out.push_str(CHO[cho]);
            out.push_str(JUNG[jung]);
            out.push_str(JONG[jong]);
        } else if (0x20..=0x7E).contains(&code) {
            out.push(ch);
        } else {
            match ch {
                '—' | '–' => out.push_str(" -- "),
                '·' | '•' => out.push_str(" * "),
                '“' | '”' => out.push('"'),
                '‘' | '’' => out.push('\''),
                '…' => out.push_str("..."),
                '\n' | '\r' | '\t' => out.push(' '),
                _ => {}
            }
        }
    }
    out
}

fn wrap_pdf_ascii(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(16);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if word.len() <= max_chars {
                cur.push_str(word);
            } else {
                let mut rem = word;
                while rem.len() > max_chars {
                    lines.push(String::from(&rem[..max_chars]));
                    rem = &rem[max_chars..];
                }
                cur.push_str(rem);
            }
        } else if cur.len() + 1 + word.len() <= max_chars {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            cur = String::from(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

pub fn build_pdf_bytes(doc: &NovelDocument) -> Vec<u8> {
    let m = doc.metrics();
    let compiled = group_chapters(doc);

    let title_ascii = to_pdf_ascii(&doc.title);
    let author_ascii = to_pdf_ascii(&doc.author);
    let genre_ascii = to_pdf_ascii(&doc.genre);

    let mut pdf = PdfDoc::new(&title_ascii);
    pdf.author = author_ascii.clone();

    let ink = PdfColor::rgb(26, 32, 44);
    let muted = PdfColor::rgb(100, 116, 139);
    let navy = PdfColor::rgb(24, 34, 54);
    let amber = PdfColor::rgb(217, 119, 6);
    let emerald = PdfColor::rgb(16, 185, 129);
    let paper_card = PdfColor::rgb(248, 245, 238);
    let border = PdfColor::rgb(203, 213, 225);

    // ---- Page 1: Cover, Telemetry & Table of Contents ----
    let mut cover = PdfPage::a4();
    cover.fill_rect(0, 0, 595, 134, navy);
    cover.fill_rect(0, 134, 595, 4, amber);
    cover.draw_text(52, 48, 10, PdfFont::HelveticaBold, PdfColor::rgb(251, 191, 36), "NOVELCRAFT MANUSCRIPT EDITION");
    cover.draw_text(52, 82, 20, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), &title_ascii);
    cover.draw_text(
        52,
        108,
        11,
        PdfFont::HelveticaOblique,
        PdfColor::rgb(203, 213, 225),
        &format!("By {}  |  {}", author_ascii, genre_ascii),
    );

    // Telemetry card
    cover.fill_rect(52, 162, 491, 124, paper_card);
    cover.stroke_rect(52, 162, 491, 124, border, 8);
    cover.draw_text(68, 184, 11, PdfFont::HelveticaBold, navy, "MANUSCRIPT METRICS & DAILY GOAL");
    cover.draw_text(
        68,
        206,
        10,
        PdfFont::Helvetica,
        ink,
        &format!(
            "Total Words: {}    |    Korean/UTF-8 Chars: {} (incl. spaces) / {} (no spaces)",
            format_commas(m.total.words),
            format_commas(m.total.chars_with_spaces),
            format_commas(m.total.chars_no_spaces)
        ),
    );
    cover.draw_text(
        68,
        224,
        10,
        PdfFont::Helvetica,
        ink,
        &format!(
            "200-Char Manuscript Paper (Wongoji): {}    |    Est. Reading Time: {} min",
            m.total.format_wongoji_ascii(),
            m.total.reading_minutes
        ),
    );
    cover.draw_text(
        68,
        244,
        10,
        PdfFont::HelveticaBold,
        muted,
        &format!(
            "Daily Goal Progress: {} / {} chars ({}%)",
            format_commas(m.total.chars_with_spaces),
            format_commas(m.daily_goal),
            m.goal_pct
        ),
    );
    cover.fill_rect(68, 256, 459, 12, PdfColor::rgb(226, 232, 240));
    let bar_w = ((459 * m.goal_bar_pct) / 100) as i32;
    if bar_w > 0 {
        let bar_col = if m.goal_pct >= 100 { emerald } else { amber };
        cover.fill_rect(68, 256, bar_w, 12, bar_col);
    }

    // Table of Contents
    cover.draw_text(52, 320, 13, PdfFont::HelveticaBold, navy, "TABLE OF CONTENTS");
    cover.draw_line(52, 326, 543, 326, border, 8);
    let mut ty = 348;
    for ch in &compiled {
        if ty > 760 {
            break;
        }
        cover.draw_text(56, ty, 11, PdfFont::HelveticaBold, ink, &to_pdf_ascii(&ch.title));
        ty += 18;
        for sc in &ch.scenes {
            if ty > 760 {
                break;
            }
            let sm = TextMetrics::from_text(&sc.body);
            let line = format!(
                "   {}  [{}]  --  {} chars / {}w",
                to_pdf_ascii(&sc.title),
                sc.status.label(),
                sm.chars_with_spaces,
                sm.words
            );
            cover.draw_text(64, ty, 9, PdfFont::Helvetica, muted, &line);
            ty += 15;
        }
        ty += 8;
    }
    cover.draw_text(52, 816, 9, PdfFont::Helvetica, muted, "Generated by NovelCraft for FreeModOS (PDF 1.4 A4)  |  Page 1");
    pdf.add_page(cover);

    // ---- Subsequent Pages: Manuscript Body ----
    let mut page_num: usize = 2;
    let mut page = new_body_page(&title_ascii, page_num, muted, border);
    let mut y: i32 = 76;

    let ensure_space = |need: i32,
                        y: &mut i32,
                        page: &mut PdfPage,
                        page_num: &mut usize,
                        pdf: &mut PdfDoc| {
        if *y + need > 786 {
            let finished = core::mem::replace(
                page,
                new_body_page(&title_ascii, *page_num + 1, muted, border),
            );
            pdf.add_page(finished);
            *page_num += 1;
            *y = 76;
        }
    };

    for ch in &compiled {
        ensure_space(44, &mut y, &mut page, &mut page_num, &mut pdf);
        page.fill_rect(52, y - 14, 491, 22, paper_card);
        page.draw_text(58, y + 2, 12, PdfFont::HelveticaBold, navy, &to_pdf_ascii(&ch.title));
        y += 26;

        for sc in &ch.scenes {
            ensure_space(34, &mut y, &mut page, &mut page_num, &mut pdf);
            let hdr = format!("{}  [{}]", to_pdf_ascii(&sc.title), sc.status.label());
            page.draw_text(52, y, 11, PdfFont::HelveticaBold, amber, &hdr);
            y += 18;

            let normalized = sc.body.replace("\r\n", "\n").replace('\r', "\n");
            for para in normalized.split('\n') {
                let trimmed = para.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let ascii = to_pdf_ascii(trimmed);
                for line in wrap_pdf_ascii(&ascii, 82) {
                    ensure_space(16, &mut y, &mut page, &mut page_num, &mut pdf);
                    page.draw_text(52, y, 10, PdfFont::Helvetica, ink, &line);
                    y += 15;
                }
                y += 6;
            }
            y += 10;
        }
    }

    // Story Bible appendix at end of PDF
    if !doc.cards.is_empty() {
        ensure_space(48, &mut y, &mut page, &mut page_num, &mut pdf);
        page.draw_line(52, y, 543, y, border, 8);
        y += 18;
        page.draw_text(52, y, 12, PdfFont::HelveticaBold, navy, "STORY BIBLE DOSSIERS");
        y += 20;
        for card in &doc.cards {
            ensure_space(44, &mut y, &mut page, &mut page_num, &mut pdf);
            let hdr = format!(
                "{} ({}) -- {}",
                to_pdf_ascii(&card.name),
                card.kind.label(),
                to_pdf_ascii(&card.role)
            );
            page.draw_text(52, y, 10, PdfFont::HelveticaBold, ink, &hdr);
            y += 14;
            let notes_ascii = to_pdf_ascii(&card.notes);
            for line in wrap_pdf_ascii(&notes_ascii, 84) {
                ensure_space(15, &mut y, &mut page, &mut page_num, &mut pdf);
                page.draw_text(60, y, 9, PdfFont::Helvetica, muted, &line);
                y += 13;
            }
            y += 8;
        }
    }

    pdf.add_page(page);
    pdf.finish()
}

fn new_body_page(title_ascii: &str, page_num: usize, muted: PdfColor, border: PdfColor) -> PdfPage {
    let mut p = PdfPage::a4();
    p.draw_text(52, 42, 9, PdfFont::HelveticaOblique, muted, title_ascii);
    p.draw_line(52, 50, 543, 50, border, 6);
    p.draw_line(52, 800, 543, 800, border, 6);
    p.draw_text(52, 816, 9, PdfFont::Helvetica, muted, &format!("NovelCraft Manuscript  |  Page {page_num}"));
    p
}

// ============================================================================
// 4. Lossless `.novel.json` Serializer & Parser (zero dependencies, UTF-8 safe)
// ============================================================================

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn serialize_project_json(doc: &NovelDocument) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n  \"format\": \"novelcraft-v1\",\n  \"title\": ");
    push_json_str(&mut out, &doc.title);
    out.push_str(",\n  \"author\": ");
    push_json_str(&mut out, &doc.author);
    out.push_str(",\n  \"genre\": ");
    push_json_str(&mut out, &doc.genre);
    out.push_str(&format!(",\n  \"daily_goal\": {}", doc.daily_goal));
    out.push_str(",\n  \"editor_theme\": ");
    push_json_str(&mut out, doc.editor_theme.key());
    out.push_str(&format!(",\n  \"active_scene_id\": {}", doc.active_scene_id));
    out.push_str(&format!(",\n  \"active_card_id\": {}", doc.active_card_id));

    out.push_str(",\n  \"chapters\": [");
    for (i, ch) in doc.chapters.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("\n    {{\"number\": {}, \"title\": ", ch.number));
        push_json_str(&mut out, &ch.title);
        out.push('}');
    }
    out.push_str("\n  ],\n  \"scenes\": [");
    for (i, sc) in doc.scenes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "\n    {{\"id\": {}, \"chapter\": {}, \"title\": ",
            sc.id, sc.chapter
        ));
        push_json_str(&mut out, &sc.title);
        out.push_str(", \"status\": ");
        push_json_str(&mut out, sc.status.key());
        out.push_str(", \"synopsis\": ");
        push_json_str(&mut out, &sc.synopsis);
        out.push_str(", \"notes\": ");
        push_json_str(&mut out, &sc.notes);
        out.push_str(", \"body\": ");
        push_json_str(&mut out, &sc.body);
        out.push_str(", \"snapshots\": [");
        for (si, sn) in sc.snapshots.iter().enumerate() {
            if si > 0 {
                out.push(',');
            }
            out.push_str("{\"tag\": ");
            push_json_str(&mut out, &sn.tag);
            out.push_str(", \"body\": ");
            push_json_str(&mut out, &sn.body);
            out.push_str(&format!(", \"chars\": {}}}", sn.chars_with_spaces));
        }
        out.push_str("]}");
    }
    out.push_str("\n  ],\n  \"cards\": [");
    for (i, card) in doc.cards.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("\n    {{\"id\": {}, \"kind\": ", card.id));
        push_json_str(&mut out, card.kind.key());
        out.push_str(", \"name\": ");
        push_json_str(&mut out, &card.name);
        out.push_str(", \"role\": ");
        push_json_str(&mut out, &card.role);
        out.push_str(", \"traits\": ");
        push_json_str(&mut out, &card.traits);
        out.push_str(", \"notes\": ");
        push_json_str(&mut out, &card.notes);
        out.push('}');
    }
    out.push_str("\n  ]\n}\n");
    out
}

pub struct ParsedProject {
    pub title: String,
    pub author: String,
    pub genre: String,
    pub daily_goal: usize,
    pub editor_theme: EditorTheme,
    pub active_scene_id: u32,
    pub active_card_id: u32,
    pub chapters: Vec<ChapterMeta>,
    pub scenes: Vec<Scene>,
    pub cards: Vec<BibleCard>,
}

struct JsonCursor<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        let s = s.strip_prefix('\u{FEFF}').unwrap_or(s);
        Self {
            s,
            b: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.b.get(self.pos).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.b.get(self.pos) == Some(&ch) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", ch as char, self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.b.len() {
            let byte = self.b[self.pos];
            if byte == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if byte == b'\\' {
                self.pos += 1;
                if self.pos >= self.b.len() {
                    return Err(String::from("JSON unterminated escape"));
                }
                let esc = self.b[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'u' => {
                        if self.pos + 4 > self.b.len() {
                            return Err(String::from("JSON short \\u escape"));
                        }
                        let hex = &self.s[self.pos..self.pos + 4];
                        self.pos += 4;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| String::from("JSON invalid \\u hex"))?;
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                    }
                    other => out.push(other as char),
                }
                continue;
            }
            let ch = self.s[self.pos..]
                .chars()
                .next()
                .ok_or_else(|| String::from("JSON invalid UTF-8"))?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(String::from("JSON unterminated string"))
    }

    fn parse_u64(&mut self) -> Result<u64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.b.len() && self.b[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(format!("JSON expected number at byte {}", self.pos));
        }
        self.s[start..self.pos]
            .parse::<i64>()
            .map(|v| v.max(0) as u64)
            .map_err(|_| String::from("JSON invalid number"))
    }

    /// Skip an unknown JSON value iteratively (bounded depth, zero stack recursion!).
    fn skip_value(&mut self) -> Result<(), String> {
        let mut depth: usize = 0;
        loop {
            match self.peek() {
                Some(b'"') => {
                    let _ = self.parse_string()?;
                }
                Some(b'{') | Some(b'[') => {
                    self.pos += 1;
                    depth += 1;
                    if depth > 32 {
                        return Err(String::from("JSON too deeply nested"));
                    }
                    if matches!(self.peek(), Some(b'}') | Some(b']')) {
                        self.pos += 1;
                        depth -= 1;
                    } else {
                        continue;
                    }
                }
                Some(b't') => {
                    if self.s[self.pos..].starts_with("true") {
                        self.pos += 4;
                    } else {
                        return Err(String::from("JSON bad token"));
                    }
                }
                Some(b'f') => {
                    if self.s[self.pos..].starts_with("false") {
                        self.pos += 5;
                    } else {
                        return Err(String::from("JSON bad token"));
                    }
                }
                Some(b'n') => {
                    if self.s[self.pos..].starts_with("null") {
                        self.pos += 4;
                    } else {
                        return Err(String::from("JSON bad token"));
                    }
                }
                Some(c) if c == b'-' || c.is_ascii_digit() => {
                    while self.pos < self.b.len()
                        && matches!(self.b[self.pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                    {
                        self.pos += 1;
                    }
                }
                _ => return Err(format!("JSON unexpected token at byte {}", self.pos)),
            }

            while depth > 0 {
                match self.peek() {
                    Some(b',') | Some(b':') => {
                        self.pos += 1;
                        break;
                    }
                    Some(b'}') | Some(b']') => {
                        self.pos += 1;
                        depth -= 1;
                    }
                    _ => return Err(String::from("JSON malformed container")),
                }
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn parse_chapters(&mut self) -> Result<Vec<ChapterMeta>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect(b'{')?;
            let mut number = (out.len() as u32) + 1;
            let mut title = String::new();
            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "number" => number = (self.parse_u64()? as u32).max(1),
                        "title" => title = self.parse_string()?,
                        _ => self.skip_value()?,
                    }
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            self.expect(b'}')?;
            if title.is_empty() {
                title = format!("Chapter {number}");
            }
            out.push(ChapterMeta { number, title });
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(b']')?;
        Ok(out)
    }

    fn parse_snapshots(&mut self) -> Result<Vec<SceneSnapshot>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect(b'{')?;
            let mut tag = String::from("Snapshot");
            let mut body = String::new();
            let mut chars: Option<usize> = None;
            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "tag" => tag = self.parse_string()?,
                        "body" => body = self.parse_string()?,
                        "chars" => chars = Some(self.parse_u64()? as usize),
                        _ => self.skip_value()?,
                    }
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            self.expect(b'}')?;
            let chars_with_spaces =
                chars.unwrap_or_else(|| TextMetrics::from_text(&body).chars_with_spaces);
            out.push(SceneSnapshot {
                tag,
                body,
                chars_with_spaces,
            });
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(b']')?;
        Ok(out)
    }

    fn parse_scenes(&mut self) -> Result<Vec<Scene>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect(b'{')?;
            let mut id = (out.len() as u32) + 1;
            let mut chapter = 1u32;
            let mut title = String::from("Untitled Scene");
            let mut status = SceneStatus::Draft;
            let mut synopsis = String::new();
            let mut notes = String::new();
            let mut body = String::new();
            let mut snapshots = Vec::new();
            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "id" => id = (self.parse_u64()? as u32).max(1),
                        "chapter" => chapter = (self.parse_u64()? as u32).max(1),
                        "title" => title = self.parse_string()?,
                        "status" => status = SceneStatus::from_key(&self.parse_string()?),
                        "synopsis" => synopsis = self.parse_string()?,
                        "notes" => notes = self.parse_string()?,
                        "body" => body = self.parse_string()?,
                        "snapshots" => snapshots = self.parse_snapshots()?,
                        _ => self.skip_value()?,
                    }
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            self.expect(b'}')?;
            out.push(Scene {
                id,
                chapter,
                title,
                status,
                synopsis,
                notes,
                body,
                snapshots,
            });
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(b']')?;
        Ok(out)
    }

    fn parse_cards(&mut self) -> Result<Vec<BibleCard>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect(b'{')?;
            let mut id = (out.len() as u32) + 1;
            let mut kind = BibleKind::Character;
            let mut name = String::from("Unnamed");
            let mut role = String::new();
            let mut traits = String::new();
            let mut notes = String::new();
            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "id" => id = (self.parse_u64()? as u32).max(1),
                        "kind" => kind = BibleKind::from_key(&self.parse_string()?),
                        "name" => name = self.parse_string()?,
                        "role" => role = self.parse_string()?,
                        "traits" => traits = self.parse_string()?,
                        "notes" => notes = self.parse_string()?,
                        _ => self.skip_value()?,
                    }
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            self.expect(b'}')?;
            out.push(BibleCard {
                id,
                kind,
                name,
                role,
                traits,
                notes,
            });
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.expect(b']')?;
        Ok(out)
    }
}

pub fn parse_project_json(raw: &str) -> Result<ParsedProject, String> {
    let mut cur = JsonCursor::new(raw);
    cur.expect(b'{')?;

    let mut title = String::from("Untitled Novel");
    let mut author = String::from("Author");
    let mut genre = String::from("Fiction");
    let mut daily_goal = 2500usize;
    let mut editor_theme = EditorTheme::DarkGlass;
    let mut active_scene_id = 1u32;
    let mut active_card_id = 1u32;
    let mut chapters = Vec::new();
    let mut scenes = Vec::new();
    let mut cards = Vec::new();

    if cur.peek() != Some(b'}') {
        loop {
            let key = cur.parse_string()?;
            cur.expect(b':')?;
            match key.as_str() {
                "title" => title = cur.parse_string()?,
                "author" => author = cur.parse_string()?,
                "genre" => genre = cur.parse_string()?,
                "daily_goal" => {
                    daily_goal = (cur.parse_u64()? as usize).clamp(MIN_DAILY_GOAL, MAX_DAILY_GOAL);
                }
                "editor_theme" => editor_theme = EditorTheme::from_key(&cur.parse_string()?),
                "active_scene_id" => active_scene_id = (cur.parse_u64()? as u32).max(1),
                "active_card_id" => active_card_id = (cur.parse_u64()? as u32).max(1),
                "chapters" => chapters = cur.parse_chapters()?,
                "scenes" => scenes = cur.parse_scenes()?,
                "cards" => cards = cur.parse_cards()?,
                _ => cur.skip_value()?,
            }
            if cur.peek() == Some(b',') {
                cur.pos += 1;
            } else {
                break;
            }
        }
    }
    cur.expect(b'}')?;

    if scenes.is_empty() {
        return Err(String::from("Project JSON contains no scenes"));
    }

    Ok(ParsedProject {
        title,
        author,
        genre,
        daily_goal,
        editor_theme,
        active_scene_id,
        active_card_id,
        chapters,
        scenes,
        cards,
    })
}
