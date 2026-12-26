//! CiteVault — Real Standards Exports & Imports via `studio_io::FsBackend`:
//! - BibTeX Database (`/home/references.bib`) + Import `.bib`
//! - RIS Database (`/home/references.ris`) + Import `.ris`
//! - Formatted Bibliography Markdown (`/home/bibliography.md`)
//! - Printable A4 Academic Bibliography PDF 1.4 (`/home/bibliography.pdf`) via `studio_io::PdfDoc`

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use studio_io::{FsBackend, PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::bib::{parse_bibtex, serialize_bibtex};
use crate::citation::{format_citation, format_latex_cite};
use crate::model::{doi_url, CitationStyle, Collection, PaperEntry};
use crate::ris::{parse_ris, serialize_ris};

pub const DEFAULT_BIB_PATH: &str = "/home/references.bib";
pub const DEFAULT_RIS_PATH: &str = "/home/references.ris";
pub const DEFAULT_MD_PATH: &str = "/home/bibliography.md";
pub const DEFAULT_PDF_PATH: &str = "/home/bibliography.pdf";

pub const MAX_IMPORT_BYTES: usize = 2 * 1024 * 1024;

/// Render formatted bibliography Markdown document for a list of entries in the active style.
pub fn render_bibliography_markdown(
    entries: &[&PaperEntry],
    style: CitationStyle,
    collection: Collection,
) -> String {
    let mut out = String::with_capacity(entries.len() * 320 + 256);
    out.push_str("# CiteVault Academic Bibliography\n\n");
    out.push_str(&format!(
        "- **Citation Style**: {}\n",
        style.full_label()
    ));
    out.push_str(&format!("- **Collection**: {}\n", collection.label()));
    out.push_str(&format!("- **References**: {}\n\n", entries.len()));
    out.push_str("## References\n\n");

    for (idx, entry) in entries.iter().enumerate() {
        let cite = format_citation(entry, style, idx + 1);
        if style == CitationStyle::Ieee {
            out.push_str(&format!("{cite}\n"));
        } else {
            out.push_str(&format!("{}. {cite}\n", idx + 1));
        }
        let mut meta = Vec::new();
        meta.push(format!("`{}`", format_latex_cite(entry)));
        meta.push(format!("Status: {}", entry.status.label()));
        if entry.starred {
            meta.push(String::from("Starred"));
        }
        if !entry.tags.is_empty() {
            meta.push(format!("Tags: {}", entry.tags.join(", ")));
        }
        if !entry.doi.trim().is_empty() {
            meta.push(format!("DOI: {}", doi_url(&entry.doi)));
        }
        out.push_str(&format!("   - {}\n", meta.join(" | ")));
        if !entry.notes.trim().is_empty() {
            out.push_str(&format!("   - *Note*: {}\n", entry.notes.trim()));
        }
        out.push('\n');
    }

    out
}

/// Pure-integer word wrapper for PDF Base-14 text layout (no floating-point arithmetic).
fn wrap_pdf_lines(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(16);
    let mut lines = Vec::new();
    let mut cur = String::new();

    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if cur.is_empty() {
            if word_len <= limit {
                cur.push_str(word);
            } else {
                // Hard break long DOI/URL tokens cleanly across lines
                let mut chunk = String::new();
                for ch in word.chars() {
                    if chunk.chars().count() >= limit {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                    chunk.push(ch);
                }
                cur = chunk;
            }
        } else if cur.chars().count() + 1 + word_len <= limit {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            if word_len <= limit {
                cur = word.to_string();
            } else {
                let mut chunk = String::new();
                for ch in word.chars() {
                    if chunk.chars().count() >= limit {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                    chunk.push(ch);
                }
                cur = chunk;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn draw_pdf_page_header(page: &mut PdfPage, style: CitationStyle, collection: Collection, count: usize, page_num: usize) {
    // Deep scholarly navy header banner on A4 (595 x 842 pt)
    let navy = PdfColor::rgb(22, 34, 58);
    let accent = PdfColor::rgb(56, 189, 248);
    let white = PdfColor::rgb(255, 255, 255);
    let light = PdfColor::rgb(203, 213, 225);

    if page_num == 1 {
        page.fill_rect(40, 36, 515, 62, navy);
        page.fill_rect(40, 96, 515, 3, accent);
        page.draw_text(
            56,
            62,
            17,
            PdfFont::HelveticaBold,
            white,
            "CiteVault Academic Bibliography",
        );
        let sub = format!(
            "Style: {}   |   Collection: {}   |   {} References",
            style.full_label(),
            collection.label(),
            count
        );
        page.draw_text(56, 83, 10, PdfFont::Helvetica, light, &sub);
    } else {
        page.draw_text(
            40,
            48,
            11,
            PdfFont::HelveticaBold,
            navy,
            &format!("CiteVault Academic Bibliography ({}) — Continued", style.full_label()),
        );
        page.draw_line(40, 56, 555, 56, PdfColor::rgb(148, 163, 184), 8);
    }
}

fn draw_pdf_page_footer(page: &mut PdfPage, page_num: usize, total_pages: usize) {
    let muted = PdfColor::rgb(100, 116, 139);
    page.draw_line(40, 800, 555, 800, PdfColor::rgb(203, 213, 225), 5);
    page.draw_text(
        40,
        816,
        9,
        PdfFont::Helvetica,
        muted,
        "Generated by CiteVault for FreeModOS (PDF 1.4)",
    );
    page.draw_text(
        486,
        816,
        9,
        PdfFont::Helvetica,
        muted,
        &format!("Page {page_num} / {total_pages}"),
    );
}

/// Render a printable multi-page A4 Academic Bibliography PDF 1.4 byte stream.
pub fn render_bibliography_pdf(
    entries: &[&PaperEntry],
    style: CitationStyle,
    collection: Collection,
) -> Vec<u8> {
    let mut pages: Vec<PdfPage> = Vec::new();
    let mut page = PdfPage::a4();
    let mut page_num = 1usize;
    draw_pdf_page_header(&mut page, style, collection, entries.len(), page_num);
    let mut y = 122i32;

    let ink = PdfColor::rgb(15, 23, 42);
    let slate = PdfColor::rgb(71, 85, 105);
    let badge_bg = PdfColor::rgb(241, 245, 249);
    let badge_border = PdfColor::rgb(203, 213, 225);
    let accent_dark = PdfColor::rgb(30, 64, 175);

    if entries.is_empty() {
        page.draw_text(
            44,
            y,
            11,
            PdfFont::HelveticaOblique,
            slate,
            "No references matched the active filter.",
        );
    } else {
        for (idx, entry) in entries.iter().enumerate() {
            let cite_text = format_citation(entry, style, idx + 1);
            let cite_lines = wrap_pdf_lines(&cite_text, 82);
            let meta_line = format!(
                "Key: {}   |   Type: {}   |   Status: {}{}",
                entry.citekey,
                entry.entry_type.short_label(),
                entry.status.label(),
                if entry.starred { "   |   Starred" } else { "" }
            );
            let note_lines = if !entry.notes.trim().is_empty() {
                wrap_pdf_lines(&format!("Note: {}", entry.notes.trim()), 84)
            } else {
                Vec::new()
            };

            let block_h = 18
                + (cite_lines.len() as i32) * 14
                + (note_lines.len() as i32) * 12
                + 16;

            if y + block_h > 786 {
                pages.push(page);
                page = PdfPage::a4();
                page_num += 1;
                draw_pdf_page_header(&mut page, style, collection, entries.len(), page_num);
                y = 78;
            }

            // Entry header bar with number & citekey metadata
            page.fill_rect(40, y - 11, 515, 16, badge_bg);
            page.stroke_rect(40, y - 11, 515, 16, badge_border, 4);
            page.draw_text(
                46,
                y + 1,
                9,
                PdfFont::HelveticaBold,
                accent_dark,
                &format!("[{}]", idx + 1),
            );
            page.draw_text(70, y + 1, 8, PdfFont::Courier, slate, &meta_line);
            y += 18;

            // Formatted citation lines with slight hanging indent on continuation lines
            for (li, line) in cite_lines.iter().enumerate() {
                let x = if li == 0 { 44 } else { 58 };
                page.draw_text(x, y, 10, PdfFont::Helvetica, ink, line);
                y += 14;
            }

            // Optional scholarly note
            for nline in &note_lines {
                page.draw_text(58, y, 9, PdfFont::HelveticaOblique, slate, nline);
                y += 12;
            }

            y += 10;
        }
    }

    pages.push(page);
    let total_pages = pages.len();
    let mut doc = PdfDoc::new("CiteVault Academic Bibliography");
    doc.author = String::from("CiteVault — FreeModOS Reference Workstation");
    for (i, mut p) in pages.into_iter().enumerate() {
        draw_pdf_page_footer(&mut p, i + 1, total_pages);
        doc.add_page(p);
    }
    doc.finish()
}

pub fn write_bibtex_file<F: FsBackend>(
    fs: &mut F,
    path: &str,
    entries: &[PaperEntry],
) -> Result<usize, String> {
    let text = serialize_bibtex(entries);
    fs.write_file(path, text.as_bytes())?;
    Ok(text.len())
}

pub fn write_ris_file<F: FsBackend>(
    fs: &mut F,
    path: &str,
    entries: &[PaperEntry],
) -> Result<usize, String> {
    let text = serialize_ris(entries);
    fs.write_file(path, text.as_bytes())?;
    Ok(text.len())
}

pub fn write_markdown_file<F: FsBackend>(
    fs: &mut F,
    path: &str,
    entries: &[&PaperEntry],
    style: CitationStyle,
    collection: Collection,
) -> Result<usize, String> {
    let text = render_bibliography_markdown(entries, style, collection);
    fs.write_file(path, text.as_bytes())?;
    Ok(text.len())
}

pub fn write_pdf_file<F: FsBackend>(
    fs: &mut F,
    path: &str,
    entries: &[&PaperEntry],
    style: CitationStyle,
    collection: Collection,
) -> Result<usize, String> {
    let bytes = render_bibliography_pdf(entries, style, collection);
    fs.write_file(path, &bytes)?;
    Ok(bytes.len())
}

/// Auto-detect `.bib` or `.ris` by path extension or content signature and import entries.
pub fn read_references_file<F: FsBackend>(
    fs: &F,
    path: &str,
    start_id: u32,
) -> Result<(Vec<PaperEntry>, &'static str), String> {
    let raw = fs.read_file(path, MAX_IMPORT_BYTES)?;
    let text = String::from_utf8_lossy(&raw);
    let low_path = path.trim().to_ascii_lowercase();
    let looks_ris = low_path.ends_with(".ris")
        || (!low_path.ends_with(".bib") && text.contains("TY  -"));

    if looks_ris {
        let parsed = parse_ris(&text, start_id);
        if parsed.is_empty() {
            return Err(String::from("No valid RIS records found"));
        }
        Ok((parsed, "RIS"))
    } else {
        let parsed = parse_bibtex(&text, start_id);
        if parsed.is_empty() {
            // Fallback try RIS if BibTeX yielded nothing
            let ris = parse_ris(&text, start_id);
            if !ris.is_empty() {
                return Ok((ris, "RIS"));
            }
            return Err(String::from("No valid BibTeX/RIS entries found"));
        }
        Ok((parsed, "BibTeX"))
    }
}
