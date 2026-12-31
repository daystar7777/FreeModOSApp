//! CiteVault — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, scholarly dark-glass library aesthetic, live 5-style
//! citation preview, syntax-highlighted BibTeX/RIS source inspector, and strict
//! `uitk::fonts::text_width` zero-overflow measurement.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT,
    VK_PRIOR, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::engine::CiteDocument;
use crate::layout::{
    self, UiTarget, INSPECTOR_RECT, LIST_PANE_RECT, POPULAR_TAG_SLOTS, SIDEBAR_RECT, STATUS_RECT,
    TOOLBAR_RECT, VISIBLE_PAPER_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    CitationStyle, Collection, FocusField, InspectorTab, ReadStatus, SortOrder, SourceFormat,
};
use crate::semantic;

// Scholarly dark-glass accents
const COL_GOLD: Color = Color::rgb(250, 204, 21);
const COL_GOLD_BG: Color = Color::rgb(66, 52, 16);
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_EMERALD_BG: Color = Color::rgb(16, 56, 44);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_AMBER_BG: Color = Color::rgb(64, 46, 16);
const COL_SKY: Color = Color::rgb(56, 189, 248);
const COL_SKY_BG: Color = Color::rgb(18, 46, 70);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_VIOLET_BG: Color = Color::rgb(46, 30, 74);
const COL_TEAL: Color = Color::rgb(45, 212, 191);
const COL_ROSE: Color = Color::rgb(251, 113, 133);
const COL_SLATE_BADGE: Color = Color::rgb(148, 163, 184);
const COL_SLATE_BG: Color = Color::rgb(34, 42, 58);
const COL_INK_DARK: Color = Color::rgb(12, 17, 28);

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend(a: Color, b: Color, num: i32, den: i32) -> Color {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as i32) + (((y as i32) - (x as i32)) * t) / den).clamp(0, 255) as u8
    };
    Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

#[inline]
fn status_fg(st: ReadStatus) -> Color {
    match st {
        ReadStatus::Done => COL_EMERALD,
        ReadStatus::Reading => COL_AMBER,
        ReadStatus::Unread => COL_SLATE_BADGE,
    }
}

#[inline]
fn status_bg(st: ReadStatus) -> Color {
    match st {
        ReadStatus::Done => COL_EMERALD_BG,
        ReadStatus::Reading => COL_AMBER_BG,
        ReadStatus::Unread => COL_SLATE_BG,
    }
}

#[inline]
fn collection_accent(col: Collection) -> Color {
    match col {
        Collection::AiLlms => COL_VIOLET,
        Collection::OsSystems => COL_SKY,
        Collection::Security => COL_EMERALD,
        Collection::Starred => COL_GOLD,
        Collection::All => COL_TEAL,
    }
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly with `...`
/// on character boundaries so text NEVER overflows or clips its container.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Keep the trailing portion of a text input so newly typed characters stay visible.
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let prefix = "..";
    let pref_w = fonts::text_width(weight, px, prefix);
    let budget = (max_w - pref_w).max(0);
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut buf = String::new();
    while start > 0 {
        let mut cand = String::new();
        for &ch in &chars[start - 1..] {
            cand.push(ch);
        }
        if fonts::text_width(weight, px, &cand) > budget {
            break;
        }
        buf = cand;
        start -= 1;
    }
    let mut out = String::from(prefix);
    out.push_str(&buf);
    out
}

/// Wrap text into at most `max_lines` visual lines, each strictly <= `max_w` px.
fn wrap_text_lines(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    if max_w <= 8 || max_lines == 0 || text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();

    for ch in text.chars() {
        if ch == '\n' || ch == '\r' {
            lines.push(cur);
            cur = String::new();
            if lines.len() >= max_lines {
                return lines;
            }
            continue;
        }
        cur.push(ch);
        if fonts::text_width(weight, px, &cur) > max_w {
            cur.pop();
            if let Some(sp) = cur.rfind(' ') {
                if sp >= cur.len() / 2 {
                    let rem = String::from(&cur[sp + 1..]);
                    cur.truncate(sp);
                    lines.push(cur);
                    if lines.len() >= max_lines {
                        if let Some(last) = lines.last_mut() {
                            *last = fit_text_ellipsis(weight, px, last, max_w);
                        }
                        return lines;
                    }
                    cur = rem;
                    cur.push(ch);
                    continue;
                }
            }
            if lines.len() + 1 >= max_lines {
                let fitted = fit_text_ellipsis(weight, px, &cur, max_w);
                lines.push(fitted);
                return lines;
            }
            lines.push(cur);
            cur = String::new();
            cur.push(ch);
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(fit_text_ellipsis(weight, px, &cur, max_w));
    }
    lines
}

pub struct App {
    doc: CiteDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
    year_buf: String,
    tags_buf: String,
    buf_sync_id: Option<u32>,
}

impl App {
    #[inline]
    fn now_ms() -> u64 {
        userlib::syscall::clock_ns() / 1_000_000
    }

    pub fn new() -> Self {
        let mut doc = CiteDocument::new();
        doc.sem_log.record(
            Self::now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "citevault",
            &format!(
                "entries={} style={}",
                doc.entries.len(),
                doc.citation_style.short_label()
            ),
        );
        let mut app = Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
            year_buf: String::new(),
            tags_buf: String::new(),
            buf_sync_id: None,
        };
        app.sync_edit_buffers(true);
        app
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            Self::now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "citevault",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn target_log_info(target: UiTarget) -> (u32, &'static str, &'static str) {
        match target {
            UiTarget::PathInput => (semantic::NID_PATH_INPUT, "focus", "path"),
            UiTarget::ImportFile => (semantic::NID_IMPORT_FILE, "import", "file"),
            UiTarget::ExportBib => (semantic::NID_EXPORT_BIB, "export", "bib"),
            UiTarget::ExportRis => (semantic::NID_EXPORT_RIS, "export", "ris"),
            UiTarget::ExportMd => (semantic::NID_EXPORT_MD, "export", "md"),
            UiTarget::ExportPdf => (semantic::NID_EXPORT_PDF, "export", "pdf"),
            UiTarget::AddEntry => (semantic::NID_ADD_ENTRY, "add", "entry"),
            UiTarget::DupEntry => (semantic::NID_DUP_ENTRY, "duplicate", "entry"),
            UiTarget::DelEntry => (semantic::NID_DEL_ENTRY, "delete", "entry"),
            UiTarget::Undo => (semantic::NID_UNDO, "undo", "library"),
            UiTarget::Redo => (semantic::NID_REDO, "redo", "library"),
            UiTarget::CopyCite => (semantic::NID_COPY_CITE, "copy", "citation"),
            UiTarget::CopyLatex => (semantic::NID_COPY_LATEX, "copy", "latex"),
            UiTarget::ReloadDemo => (semantic::NID_RELOAD_DEMO, "reload", "showcase"),
            UiTarget::Collection(i) => (semantic::NID_COL_BASE + i as u32, "collection", "filter"),
            UiTarget::StatusFilter(i) => (
                semantic::NID_STATUS_FILTER_BASE + i as u32,
                "status_filter",
                "filter",
            ),
            UiTarget::TagSlot(i) => (
                semantic::NID_TAG_SLOT_BASE + i as u32,
                "tag_filter",
                "filter",
            ),
            UiTarget::ClearFilters => (semantic::NID_CLEAR_FILTERS, "clear_filters", "filter"),
            UiTarget::SearchInput => (semantic::NID_SEARCH_INPUT, "focus", "search"),
            UiTarget::ClearSearch => (semantic::NID_CLEAR_SEARCH, "clear", "search"),
            UiTarget::SortOrder(i) => (semantic::NID_SORT_BASE + i as u32, "sort", "list"),
            UiTarget::ScrollUp => (semantic::NID_SCROLL_UP, "scroll", "up"),
            UiTarget::ScrollDown => (semantic::NID_SCROLL_DOWN, "scroll", "down"),
            UiTarget::PaperRow(r) => (semantic::NID_PAPER_ROW_BASE + r as u32, "select", "paper"),
            UiTarget::TabCite => (semantic::NID_TAB_CITE, "tab", "cite"),
            UiTarget::TabEdit => (semantic::NID_TAB_EDIT, "tab", "edit"),
            UiTarget::TabNotes => (semantic::NID_TAB_NOTES, "tab", "notes"),
            UiTarget::ToggleStar => (semantic::NID_TOGGLE_STAR, "toggle", "star"),
            UiTarget::CycleStatus => (semantic::NID_CYCLE_STATUS, "cycle", "status"),
            UiTarget::CycleType => (semantic::NID_CYCLE_TYPE, "cycle", "type"),
            UiTarget::CycleCollection => (semantic::NID_CYCLE_COL, "cycle", "collection"),
            UiTarget::CitationStyle(i) => (semantic::NID_STYLE_BASE + i as u32, "style", "citation"),
            UiTarget::SourceBib => (semantic::NID_SOURCE_BIB, "source", "bib"),
            UiTarget::SourceRis => (semantic::NID_SOURCE_RIS, "source", "ris"),
            UiTarget::EditCitekey => (semantic::NID_EDIT_CITEKEY, "focus", "citekey"),
            UiTarget::EditTitle => (semantic::NID_EDIT_TITLE, "focus", "title"),
            UiTarget::EditAuthors => (semantic::NID_EDIT_AUTHORS, "focus", "authors"),
            UiTarget::EditVenue => (semantic::NID_EDIT_VENUE, "focus", "venue"),
            UiTarget::EditYear => (semantic::NID_EDIT_YEAR, "focus", "year"),
            UiTarget::EditVolume => (semantic::NID_EDIT_VOLUME, "focus", "volume"),
            UiTarget::EditPages => (semantic::NID_EDIT_PAGES, "focus", "pages"),
            UiTarget::EditDoi => (semantic::NID_EDIT_DOI, "focus", "doi"),
            UiTarget::EditUrl => (semantic::NID_EDIT_URL, "focus", "url"),
            UiTarget::EditTags => (semantic::NID_EDIT_TAGS, "focus", "tags"),
            UiTarget::EditAbstract => (semantic::NID_EDIT_ABSTRACT, "focus", "abstract"),
            UiTarget::AutoCitekey => (semantic::NID_AUTO_CITEKEY, "auto_citekey", "entry"),
            UiTarget::CopyBib => (semantic::NID_COPY_BIB, "copy", "bibtex"),
            UiTarget::EditNotes => (semantic::NID_EDIT_NOTES, "focus", "notes"),
            UiTarget::ClearNotes => (semantic::NID_CLEAR_NOTES, "clear", "notes"),
            UiTarget::CopyRis => (semantic::NID_COPY_RIS, "copy", "ris"),
            UiTarget::CopyBibNotes => (semantic::NID_COPY_BIB_NOTES, "copy", "bibtex"),
        }
    }

    fn sync_edit_buffers(&mut self, force: bool) {
        if !force && self.buf_sync_id == self.doc.selected_id {
            return;
        }
        self.buf_sync_id = self.doc.selected_id;
        if let Some(e) = self.doc.selected_entry() {
            self.year_buf = if e.year > 0 {
                format!("{}", e.year)
            } else {
                String::new()
            };
            self.tags_buf = e.tags_csv();
        } else {
            self.year_buf.clear();
            self.tags_buf.clear();
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::Search => {
                let before = self.doc.search_query.len();
                self.ime.flush(&mut self.doc.search_query);
                if self.doc.search_query.len() != before {
                    self.doc.list_scroll = 0;
                    self.doc.recompute();
                    self.doc.ensure_selected_visible();
                }
            }
            FocusField::FilePath => {
                self.ime.flush(&mut self.doc.file_path);
            }
            FocusField::EditYear => {
                self.ime.flush(&mut self.year_buf);
                self.apply_year_buf();
            }
            FocusField::EditTags => {
                self.ime.flush(&mut self.tags_buf);
                self.apply_tags_buf();
            }
            FocusField::EditCitekey
            | FocusField::EditTitle
            | FocusField::EditAuthors
            | FocusField::EditVenue
            | FocusField::EditVolume
            | FocusField::EditPages
            | FocusField::EditDoi
            | FocusField::EditUrl
            | FocusField::EditAbstract
            | FocusField::EditNotes => {
                let focus = self.doc.focus;
                let mut changed = false;
                if let Some(e) = self.doc.selected_entry_mut() {
                    let target = match focus {
                        FocusField::EditCitekey => &mut e.citekey,
                        FocusField::EditTitle => &mut e.title,
                        FocusField::EditAuthors => &mut e.authors,
                        FocusField::EditVenue => &mut e.venue,
                        FocusField::EditVolume => &mut e.volume,
                        FocusField::EditPages => &mut e.pages,
                        FocusField::EditDoi => &mut e.doi,
                        FocusField::EditUrl => &mut e.url,
                        FocusField::EditAbstract => &mut e.abstract_text,
                        FocusField::EditNotes => &mut e.notes,
                        _ => unreachable!(),
                    };
                    let before = target.len();
                    self.ime.flush(target);
                    changed = target.len() != before;
                }
                if changed {
                    self.doc.recompute();
                }
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
    }

    fn apply_year_buf(&mut self) {
        let digits: String = self
            .year_buf
            .chars()
            .filter(|c| c.is_ascii_digit())
            .take(4)
            .collect();
        self.year_buf = digits;
        let yr = self.year_buf.parse::<u16>().unwrap_or(0);
        if let Some(e) = self.doc.selected_entry_mut() {
            if e.year != yr {
                e.year = yr;
                self.doc.recompute();
                self.doc.ensure_selected_visible();
            }
        }
    }

    fn apply_tags_buf(&mut self) {
        let buf = self.tags_buf.clone();
        if let Some(e) = self.doc.selected_entry_mut() {
            e.set_tags_from_csv(&buf);
            self.doc.recompute();
            self.doc.ensure_selected_visible();
        }
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.reset_edit_batch();
            self.doc.focus = next;
            self.sync_edit_buffers(false);
        }
    }

    fn flush_clipboard(&mut self, client: &mut GuiClient) {
        if let Some(text) = self.doc.pending_clipboard.take() {
            if client.clipboard_set_text(&text).is_err() {
                let _ = uitk::clipboard::fs_set_text(&text);
            }
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        match target {
            UiTarget::SearchInput => {
                self.set_focus(FocusField::Search);
                self.doc.status = String::from("Search by author, title, year, DOI, or tag");
                return;
            }
            UiTarget::PathInput => {
                self.set_focus(FocusField::FilePath);
                self.doc.status = String::from("Edit .bib/.ris file path — Enter to import");
                return;
            }
            UiTarget::EditCitekey => {
                self.set_focus(FocusField::EditCitekey);
                return;
            }
            UiTarget::EditTitle => {
                self.set_focus(FocusField::EditTitle);
                return;
            }
            UiTarget::EditAuthors => {
                self.set_focus(FocusField::EditAuthors);
                return;
            }
            UiTarget::EditVenue => {
                self.set_focus(FocusField::EditVenue);
                return;
            }
            UiTarget::EditYear => {
                self.sync_edit_buffers(true);
                self.set_focus(FocusField::EditYear);
                return;
            }
            UiTarget::EditVolume => {
                self.set_focus(FocusField::EditVolume);
                return;
            }
            UiTarget::EditPages => {
                self.set_focus(FocusField::EditPages);
                return;
            }
            UiTarget::EditDoi => {
                self.set_focus(FocusField::EditDoi);
                return;
            }
            UiTarget::EditUrl => {
                self.set_focus(FocusField::EditUrl);
                return;
            }
            UiTarget::EditTags => {
                self.sync_edit_buffers(true);
                self.set_focus(FocusField::EditTags);
                return;
            }
            UiTarget::EditAbstract => {
                self.set_focus(FocusField::EditAbstract);
                return;
            }
            UiTarget::EditNotes => {
                self.set_focus(FocusField::EditNotes);
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::ImportFile => {
                if let Err(e) = self.doc.import_from_fs(&self.fs) {
                    self.doc.status = format!("Import failed: {e}");
                }
                self.sync_edit_buffers(true);
            }
            UiTarget::ExportBib => {
                if let Err(e) = self.doc.export_bibtex_to_fs(&mut self.fs) {
                    self.doc.status = format!("BibTeX export failed: {e}");
                }
            }
            UiTarget::ExportRis => {
                if let Err(e) = self.doc.export_ris_to_fs(&mut self.fs) {
                    self.doc.status = format!("RIS export failed: {e}");
                }
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("Markdown export failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::AddEntry => {
                self.doc.add_new_entry();
                self.sync_edit_buffers(true);
                self.set_focus(FocusField::EditTitle);
            }
            UiTarget::DupEntry => {
                self.doc.duplicate_selected();
                self.sync_edit_buffers(true);
            }
            UiTarget::DelEntry => {
                self.doc.delete_selected();
                self.sync_edit_buffers(true);
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.sync_edit_buffers(true);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.sync_edit_buffers(true);
            }
            UiTarget::CopyCite => {
                self.doc.copy_formatted_citation();
            }
            UiTarget::CopyLatex => {
                self.doc.copy_latex_cite();
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.sync_edit_buffers(true);
            }
            UiTarget::Collection(i) => {
                if let Some(&col) = Collection::SIDEBAR.get(i) {
                    self.doc.set_collection(col);
                    self.sync_edit_buffers(true);
                }
            }
            UiTarget::StatusFilter(i) => {
                let st = match i {
                    1 => Some(ReadStatus::Unread),
                    2 => Some(ReadStatus::Reading),
                    3 => Some(ReadStatus::Done),
                    _ => None,
                };
                self.doc.set_status_filter(st);
                self.sync_edit_buffers(true);
            }
            UiTarget::TagSlot(i) => {
                self.doc.toggle_tag_slot(i);
                self.sync_edit_buffers(true);
            }
            UiTarget::ClearFilters => {
                self.doc.clear_all_filters();
                self.sync_edit_buffers(true);
            }
            UiTarget::ClearSearch => {
                self.doc.set_search_query("");
                self.sync_edit_buffers(true);
            }
            UiTarget::SortOrder(i) => {
                if let Some(&ord) = SortOrder::ALL.get(i) {
                    self.doc.set_sort_order(ord);
                }
            }
            UiTarget::ScrollUp => {
                self.doc.scroll_list(-2);
            }
            UiTarget::ScrollDown => {
                self.doc.scroll_list(2);
            }
            UiTarget::PaperRow(r) => {
                self.doc.select_visible_row(r);
                self.sync_edit_buffers(true);
            }
            UiTarget::TabCite => {
                self.doc.inspector_tab = InspectorTab::Citation;
                self.doc.status = String::from("Inspector: Citation Preview & BibTeX Source");
            }
            UiTarget::TabEdit => {
                self.doc.inspector_tab = InspectorTab::Edit;
                self.sync_edit_buffers(true);
                self.doc.status = String::from("Inspector: Edit Entry Fields");
            }
            UiTarget::TabNotes => {
                self.doc.inspector_tab = InspectorTab::Notes;
                self.doc.status = String::from("Inspector: Reading Notes & RIS");
            }
            UiTarget::ToggleStar => {
                self.doc.toggle_star_selected();
            }
            UiTarget::CycleStatus => {
                self.doc.cycle_status_selected();
            }
            UiTarget::CycleType => {
                self.doc.cycle_type_selected();
            }
            UiTarget::CycleCollection => {
                self.doc.cycle_collection_selected();
            }
            UiTarget::CitationStyle(i) => {
                self.doc.set_citation_style(CitationStyle::from_index(i));
            }
            UiTarget::SourceBib => {
                self.doc.source_format = SourceFormat::BibTex;
                self.doc.status = String::from("Source inspector: BibTeX (.bib)");
            }
            UiTarget::SourceRis => {
                self.doc.source_format = SourceFormat::Ris;
                self.doc.status = String::from("Source inspector: RIS (.ris)");
            }
            UiTarget::AutoCitekey => {
                self.doc.auto_citekey_selected();
            }
            UiTarget::CopyBib | UiTarget::CopyBibNotes => {
                self.doc.copy_bibtex_entry();
            }
            UiTarget::ClearNotes => {
                self.doc.clear_notes_selected();
            }
            UiTarget::CopyRis => {
                self.doc.copy_ris_entry();
            }
            _ => {}
        }
        let (nid, verb, tgt) = Self::target_log_info(target);
        self.doc
            .sem_log
            .log_human(Self::now_ms(), nid, verb, tgt, &self.doc.status);
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'f' => {
                        self.set_focus(FocusField::Search);
                        self.doc.status = String::from("Search author, title, year, DOI, or tag");
                        return true;
                    }
                    b'z' => {
                        self.flush_ime();
                        let ok = if shift {
                            self.doc.redo()
                        } else {
                            self.doc.undo()
                        };
                        self.sync_edit_buffers(true);
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        self.sync_edit_buffers(true);
                        return ok;
                    }
                    b'n' => {
                        self.flush_ime();
                        self.doc.add_new_entry();
                        self.sync_edit_buffers(true);
                        self.set_focus(FocusField::EditTitle);
                        return true;
                    }
                    b'd' => {
                        self.flush_ime();
                        let ok = self.doc.duplicate_selected();
                        self.sync_edit_buffers(true);
                        return ok;
                    }
                    b'c' => {
                        self.flush_ime();
                        if shift {
                            self.doc.copy_latex_cite();
                        } else {
                            self.doc.copy_formatted_citation();
                        }
                        return true;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_bibtex_to_fs(&mut self.fs) {
                            self.doc.status = format!("BibTeX export failed: {e}");
                        }
                        return true;
                    }
                    b'o' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.import_from_fs(&self.fs) {
                            self.doc.status = format!("Import failed: {e}");
                        }
                        self.sync_edit_buffers(true);
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Handle focused textboxes
        if self.doc.focus == FocusField::Search {
            self.ime.sync(&mut self.doc.search_query, input);
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_BACK => {
                    self.ime.backspace(&mut self.doc.search_query);
                    self.doc.list_scroll = 0;
                    self.doc.recompute();
                    self.doc.ensure_selected_visible();
                    return true;
                }
                _ => {
                    if let Some(true) = self.ime.key(&mut self.doc.search_query, vk, mods, 96) {
                        self.doc.list_scroll = 0;
                        self.doc.recompute();
                        self.doc.ensure_selected_visible();
                        return true;
                    }
                    return false;
                }
            }
        }

        if self.doc.focus == FocusField::FilePath {
            self.ime.sync(&mut self.doc.file_path, input);
            match vk {
                VK_ESCAPE => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_RETURN => {
                    self.flush_ime();
                    if let Err(e) = self.doc.import_from_fs(&self.fs) {
                        self.doc.status = format!("Import failed: {e}");
                    }
                    self.sync_edit_buffers(true);
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.ime.backspace(&mut self.doc.file_path);
                    return true;
                }
                _ => {
                    return matches!(self.ime.key(&mut self.doc.file_path, vk, mods, 128), Some(true));
                }
            }
        }

        if self.doc.focus == FocusField::EditYear {
            self.ime.sync(&mut self.year_buf, input);
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_BACK => {
                    self.doc.ensure_edit_undo();
                    self.ime.backspace(&mut self.year_buf);
                    self.apply_year_buf();
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        if b.is_ascii_digit() && self.year_buf.len() < 4 {
                            self.doc.ensure_edit_undo();
                            self.year_buf.push(b as char);
                            self.apply_year_buf();
                            return true;
                        }
                    }
                    return false;
                }
            }
        }

        if self.doc.focus == FocusField::EditTags {
            self.ime.sync(&mut self.tags_buf, input);
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_BACK => {
                    self.doc.ensure_edit_undo();
                    self.ime.backspace(&mut self.tags_buf);
                    self.apply_tags_buf();
                    return true;
                }
                _ => {
                    self.doc.ensure_edit_undo();
                    if let Some(true) = self.ime.key(&mut self.tags_buf, vk, mods, 128) {
                        self.apply_tags_buf();
                        return true;
                    }
                    return false;
                }
            }
        }

        if matches!(
            self.doc.focus,
            FocusField::EditCitekey
                | FocusField::EditTitle
                | FocusField::EditAuthors
                | FocusField::EditVenue
                | FocusField::EditVolume
                | FocusField::EditPages
                | FocusField::EditDoi
                | FocusField::EditUrl
                | FocusField::EditAbstract
                | FocusField::EditNotes
        ) {
            let focus = self.doc.focus;
            if vk == VK_ESCAPE || (vk == VK_RETURN && focus != FocusField::EditNotes) {
                self.set_focus(FocusField::None);
                return true;
            }
            if self.doc.selected_entry().is_none() {
                return false;
            }
            self.doc.ensure_edit_undo();
            let max_len = match focus {
                FocusField::EditAbstract | FocusField::EditNotes => 512,
                FocusField::EditAuthors | FocusField::EditTitle => 256,
                _ => 128,
            };
            let mut mutated = false;
            if let Some(e) = self.doc.selected_entry_mut() {
                let target = match focus {
                    FocusField::EditCitekey => &mut e.citekey,
                    FocusField::EditTitle => &mut e.title,
                    FocusField::EditAuthors => &mut e.authors,
                    FocusField::EditVenue => &mut e.venue,
                    FocusField::EditVolume => &mut e.volume,
                    FocusField::EditPages => &mut e.pages,
                    FocusField::EditDoi => &mut e.doi,
                    FocusField::EditUrl => &mut e.url,
                    FocusField::EditAbstract => &mut e.abstract_text,
                    FocusField::EditNotes => &mut e.notes,
                    _ => unreachable!(),
                };
                self.ime.sync(target, input);
                if vk == VK_BACK {
                    self.ime.backspace(target);
                    mutated = true;
                } else if vk == VK_RETURN && focus == FocusField::EditNotes {
                    if target.len() < max_len {
                        target.push(' ');
                        mutated = true;
                    }
                } else if let Some(true) = self.ime.key(target, vk, mods, max_len) {
                    mutated = true;
                }
            }
            if mutated {
                self.doc.recompute();
                return true;
            }
            return false;
        }

        // Unfocused navigation & scholarly shortcuts
        match vk {
            VK_UP => {
                let ok = self.doc.move_selection(-1);
                if ok {
                    self.sync_edit_buffers(true);
                }
                return ok;
            }
            VK_DOWN => {
                let ok = self.doc.move_selection(1);
                if ok {
                    self.sync_edit_buffers(true);
                }
                return ok;
            }
            VK_PRIOR => {
                let ok = self.doc.move_selection(-4);
                if ok {
                    self.sync_edit_buffers(true);
                }
                return ok;
            }
            VK_NEXT => {
                let ok = self.doc.move_selection(4);
                if ok {
                    self.sync_edit_buffers(true);
                }
                return ok;
            }
            VK_HOME => {
                if let Some(&first) = self.doc.filtered_indices.first() {
                    self.doc.selected_id = Some(self.doc.entries[first].id);
                    self.doc.ensure_selected_visible();
                    self.sync_edit_buffers(true);
                    return true;
                }
                return false;
            }
            VK_END => {
                if let Some(&last) = self.doc.filtered_indices.last() {
                    self.doc.selected_id = Some(self.doc.entries[last].id);
                    self.doc.ensure_selected_visible();
                    self.sync_edit_buffers(true);
                    return true;
                }
                return false;
            }
            VK_DELETE => {
                let ok = self.doc.delete_selected();
                if ok {
                    self.sync_edit_buffers(true);
                }
                return ok;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1' => {
                    self.doc.set_citation_style(CitationStyle::Apa7);
                    return true;
                }
                b'2' => {
                    self.doc.set_citation_style(CitationStyle::Ieee);
                    return true;
                }
                b'3' => {
                    self.doc.set_citation_style(CitationStyle::Mla9);
                    return true;
                }
                b'4' => {
                    self.doc.set_citation_style(CitationStyle::Chicago);
                    return true;
                }
                b'5' => {
                    self.doc.set_citation_style(CitationStyle::Nature);
                    return true;
                }
                b's' => {
                    return self.doc.toggle_star_selected();
                }
                b'r' => {
                    return self.doc.cycle_status_selected();
                }
                b'/' => {
                    self.set_focus(FocusField::Search);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(
            x,
            y,
            self.doc.visible_rows_count(),
            self.doc.popular_tags.len(),
            self.doc.inspector_tab,
        ) {
            Some(
                UiTarget::PathInput
                | UiTarget::SearchInput
                | UiTarget::EditCitekey
                | UiTarget::EditTitle
                | UiTarget::EditAuthors
                | UiTarget::EditVenue
                | UiTarget::EditYear
                | UiTarget::EditVolume
                | UiTarget::EditPages
                | UiTarget::EditDoi
                | UiTarget::EditUrl
                | UiTarget::EditTags
                | UiTarget::EditAbstract
                | UiTarget::EditNotes,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // =========================================================================
    // Drawing Helpers (strictly integer + `uitk::fonts::text_width` measured)
    // =========================================================================

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        r: Rect,
        label: &str,
        bg: Color,
        border: Color,
        fg: Color,
        px: u16,
        bold: bool,
    ) {
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);
        let weight = if bold { Weight::Bold } else { Weight::Regular };
        let fitted = fit_text_ellipsis(weight, px, label, r.width() - 8);
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = r.left + ((r.width() - tw) / 2).max(4);
        let ty = r.top + ((r.height() - px as i32) / 2).max(2) - 1;
        let clip = Rect::from_xywh(r.left + 2, r.top + 1, (r.width() - 4).max(1), (r.height() - 2).max(1));
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, fg, clip);
    }

    fn draw_textbox_field(
        &self,
        surf: &mut SurfaceMut<'_>,
        r: Rect,
        text: &str,
        placeholder: &str,
        focused: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = c(p.inset);
        let border = if focused {
            COL_SKY
        } else if hovered {
            blend(c(p.line), COL_SKY, 1, 2)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(r, 5, bg);
        surf.draw_rounded_outline(r, 5, border);

        let pad = 6;
        let max_w = (r.width() - pad * 2 - 4).max(4);
        let clip = Rect::from_xywh(r.left + 4, r.top + 2, (r.width() - 8).max(1), (r.height() - 4).max(1));
        let ty = r.top + ((r.height() - 12) / 2).max(2) - 1;

        if text.is_empty() && !focused {
            let ph = fit_text_ellipsis(Weight::Regular, 12, placeholder, max_w);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, r.left + pad, ty, &ph, c(p.muted), clip);
        } else {
            let ime_text = if focused {
                self.ime.shown(text)
            } else {
                String::from(text)
            };
            let shown = if focused {
                fit_text_tail(Weight::Regular, 12, &ime_text, max_w)
            } else {
                fit_text_ellipsis(Weight::Regular, 12, &ime_text, max_w)
            };
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, r.left + pad, ty, &shown, c(p.text), clip);
            if focused {
                let cw = fonts::text_width(Weight::Regular, 12, &shown);
                let cx = (r.left + pad + cw + 1).min(r.right - 5);
                surf.fill_rect(Rect::from_xywh(cx, r.top + 5, 2, (r.height() - 10).max(8)), COL_SKY);
            }
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let bar_bg = blend(c(p.surface), c(p.raised), 1, 2);
        surf.fill_rect(TOOLBAR_RECT, bar_bg);
        surf.fill_rect(
            Rect::from_xywh(0, TOOLBAR_RECT.bottom - 1, WIN_W, 1),
            c(p.line),
        );

        self.draw_textbox_field(
            surf,
            layout::path_input_rect(),
            &self.doc.file_path,
            "/home/references.bib",
            self.doc.focus == FocusField::FilePath,
            self.hover == Some(UiTarget::PathInput),
            p,
        );

        let has_sel = self.doc.selected_entry().is_some();
        let draw_tb = |surf: &mut SurfaceMut<'_>,
                       rect: Rect,
                       target: UiTarget,
                       lbl: &str,
                       enabled: bool,
                       accent: Option<Color>| {
            let hov = self.hover == Some(target) && enabled;
            let (bg, border, fg) = if !enabled {
                (blend(c(p.surface), c(p.inset), 1, 2), c(p.line), c(p.muted))
            } else if let Some(ac) = accent {
                let b = if hov {
                    blend(ac, Color::rgb(255, 255, 255), 1, 6)
                } else {
                    blend(c(p.raised), ac, 2, 5)
                };
                (b, ac, Color::rgb(245, 250, 255))
            } else if hov {
                (blend(c(p.raised), COL_SKY, 1, 4), COL_SKY, c(p.text))
            } else {
                (c(p.raised), c(p.line), c(p.text))
            };
            self.draw_pill_btn(surf, rect, lbl, bg, border, fg, 11, accent.is_some());
        };

        draw_tb(surf, layout::import_file_rect(), UiTarget::ImportFile, "Import", true, Some(COL_SKY));
        draw_tb(surf, layout::export_bib_rect(), UiTarget::ExportBib, ".bib", true, None);
        draw_tb(surf, layout::export_ris_rect(), UiTarget::ExportRis, ".ris", true, None);
        draw_tb(surf, layout::export_md_rect(), UiTarget::ExportMd, ".md", true, None);
        draw_tb(surf, layout::export_pdf_rect(), UiTarget::ExportPdf, "PDF", true, Some(COL_VIOLET));

        // Subtle separators
        for sx in [423, 575, 685] {
            surf.fill_rect(Rect::from_xywh(sx, 40, 1, 20), c(p.line));
        }

        draw_tb(surf, layout::add_entry_rect(), UiTarget::AddEntry, "+ Add", true, Some(COL_EMERALD));
        draw_tb(surf, layout::dup_entry_rect(), UiTarget::DupEntry, "Dup", has_sel, None);
        draw_tb(surf, layout::del_entry_rect(), UiTarget::DelEntry, "Del", has_sel, None);

        draw_tb(surf, layout::undo_rect(), UiTarget::Undo, "Undo", self.doc.can_undo(), None);
        draw_tb(surf, layout::redo_rect(), UiTarget::Redo, "Redo", self.doc.can_redo(), None);

        draw_tb(surf, layout::copy_cite_rect(), UiTarget::CopyCite, "Copy Cite", has_sel, Some(COL_SKY));
        draw_tb(surf, layout::copy_latex_rect(), UiTarget::CopyLatex, "\\cite{}", has_sel, None);
        draw_tb(surf, layout::reload_demo_rect(), UiTarget::ReloadDemo, "Demo", true, None);
    }

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let sb_bg = blend(c(p.surface), c(p.inset), 2, 5);
        surf.fill_rect(SIDEBAR_RECT, sb_bg);
        surf.fill_rect(
            Rect::from_xywh(SIDEBAR_RECT.right - 1, SIDEBAR_RECT.top, 1, SIDEBAR_RECT.height()),
            c(p.line),
        );

        // Section: COLLECTIONS
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            10,
            78,
            "COLLECTIONS",
            c(p.muted),
            Rect::from_xywh(8, 76, 152, 16),
        );

        for (i, col) in Collection::SIDEBAR.iter().copied().enumerate() {
            let r = layout::col_btn_rect(i);
            let active = self.doc.collection == col;
            let hov = self.hover == Some(UiTarget::Collection(i));
            let acc = collection_accent(col);
            let (bg, border, fg) = if active {
                (blend(c(p.raised), acc, 1, 3), acc, Color::rgb(248, 250, 252))
            } else if hov {
                (c(p.raised), blend(c(p.line), acc, 1, 2), c(p.text))
            } else {
                (blend(sb_bg, c(p.raised), 1, 2), c(p.line), c(p.text))
            };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, border);
            // Color dot
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 7, r.top + 9, 7, 7), 3, acc);

            let cnt = format!("{}", self.doc.collection_count(col));
            let cnt_w = fonts::text_width(Weight::Bold, 10, &cnt);
            let badge_w = (cnt_w + 10).max(20);
            let badge_r = Rect::from_xywh(r.right - badge_w - 5, r.top + 4, badge_w, 18);
            surf.fill_rounded_rect(badge_r, 4, if active { acc } else { c(p.inset) });
            let bfg = if active { COL_INK_DARK } else { c(p.muted) };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                badge_r.left + (badge_r.width() - cnt_w) / 2,
                badge_r.top + 3,
                &cnt,
                bfg,
                badge_r,
            );

            let name_max_w = (badge_r.left - (r.left + 19) - 4).max(16);
            let lbl = fit_text_ellipsis(
                if active { Weight::Bold } else { Weight::Regular },
                12,
                col.label(),
                name_max_w,
            );
            fonts::draw_text(
                surf,
                &self.font,
                if active { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 19,
                r.top + 6,
                &lbl,
                fg,
                Rect::from_xywh(r.left + 18, r.top + 2, name_max_w + 2, r.height() - 4),
            );
        }

        // Section: READING STATUS
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            10,
            256,
            "READING STATUS",
            c(p.muted),
            Rect::from_xywh(8, 254, 152, 16),
        );

        let st_defs: [(&str, Option<ReadStatus>, Color); 4] = [
            ("All", None, COL_SKY),
            ("Unread", Some(ReadStatus::Unread), COL_SLATE_BADGE),
            ("Reading", Some(ReadStatus::Reading), COL_AMBER),
            ("Done", Some(ReadStatus::Done), COL_EMERALD),
        ];
        for (i, (name, filt, acc)) in st_defs.iter().enumerate() {
            let r = layout::status_filter_rect(i);
            let active = self.doc.status_filter == *filt;
            let hov = self.hover == Some(UiTarget::StatusFilter(i));
            let cnt = match filt {
                None => self.doc.entries.len(),
                Some(s) => self.doc.status_count(*s),
            };
            let lbl = format!("{name} {cnt}");
            let (bg, border, fg) = if active {
                (blend(c(p.raised), *acc, 1, 3), *acc, Color::rgb(248, 250, 252))
            } else if hov {
                (c(p.raised), *acc, c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.text))
            };
            self.draw_pill_btn(surf, r, &lbl, bg, border, fg, 10, active);
        }

        // Section: POPULAR TAGS
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            10,
            340,
            "TAGS",
            c(p.muted),
            Rect::from_xywh(8, 338, 152, 16),
        );

        let tag_n = self.doc.popular_tags.len().min(POPULAR_TAG_SLOTS);
        for i in 0..tag_n {
            let r = layout::tag_slot_rect(i);
            let (ref tag, _) = self.doc.popular_tags[i];
            let active = self
                .doc
                .tag_filter
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case(tag))
                .unwrap_or(false);
            let hov = self.hover == Some(UiTarget::TagSlot(i));
            let lbl = format!("#{tag}");
            let (bg, border, fg) = if active {
                (COL_VIOLET_BG, COL_VIOLET, Color::rgb(245, 240, 255))
            } else if hov {
                (c(p.raised), COL_VIOLET, c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.muted))
            };
            self.draw_pill_btn(surf, r, &lbl, bg, border, fg, 10, active);
        }

        // Reset Filters button
        let any_filter = self.doc.collection != Collection::All
            || self.doc.status_filter.is_some()
            || self.doc.tag_filter.is_some()
            || !self.doc.search_query.is_empty();
        let clr_r = layout::clear_filters_rect();
        let clr_hov = self.hover == Some(UiTarget::ClearFilters) && any_filter;
        let (cbg, cbd, cfg) = if any_filter {
            (
                if clr_hov {
                    blend(c(p.raised), COL_ROSE, 1, 3)
                } else {
                    c(p.raised)
                },
                COL_ROSE,
                Color::rgb(255, 232, 238),
            )
        } else {
            (c(p.inset), c(p.line), c(p.muted))
        };
        self.draw_pill_btn(surf, clr_r, "Reset Filters", cbg, cbd, cfg, 11, any_filter);

        // Bottom Library Summary Card
        let sr = layout::library_stats_rect();
        surf.fill_rounded_rect(sr, 6, c(p.inset));
        surf.draw_rounded_outline(sr, 6, c(p.line));
        let inner_w = sr.width() - 14;
        let l1 = fit_text_ellipsis(
            Weight::Bold,
            11,
            &format!("Library: {} papers", self.doc.entries.len()),
            inner_w,
        );
        let l2 = fit_text_ellipsis(
            Weight::Regular,
            10,
            &format!(
                "Done {}  Reading {}  Unread {}",
                self.doc.status_count(ReadStatus::Done),
                self.doc.status_count(ReadStatus::Reading),
                self.doc.status_count(ReadStatus::Unread),
            ),
            inner_w,
        );
        let l3 = fit_text_ellipsis(
            Weight::Regular,
            10,
            &format!(
                "Starred: {}  |  Shown: {}",
                self.doc.starred_count(),
                self.doc.filtered_indices.len()
            ),
            inner_w,
        );
        let l4 = fit_text_ellipsis(
            Weight::Regular,
            10,
            &format!("Style: {}", self.doc.citation_style.full_label()),
            inner_w,
        );
        let clip = Rect::from_xywh(sr.left + 6, sr.top + 4, inner_w + 2, sr.height() - 8);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, sr.left + 7, sr.top + 7, &l1, COL_SKY, clip);
        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 7, sr.top + 24, &l2, c(p.text), clip);
        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 7, sr.top + 39, &l3, COL_GOLD, clip);
        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 7, sr.top + 54, &l4, c(p.muted), clip);
    }

    fn draw_paper_list(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LIST_PANE_RECT, c(p.surface));
        surf.fill_rect(
            Rect::from_xywh(LIST_PANE_RECT.right - 1, LIST_PANE_RECT.top, 1, LIST_PANE_RECT.height()),
            c(p.line),
        );

        // Search input + Clear
        self.draw_textbox_field(
            surf,
            layout::search_input_rect(),
            &self.doc.search_query,
            "Search author, title, year, DOI, tag...",
            self.doc.focus == FocusField::Search,
            self.hover == Some(UiTarget::SearchInput),
            p,
        );
        let clr_en = !self.doc.search_query.is_empty();
        self.draw_pill_btn(
            surf,
            layout::clear_search_rect(),
            "Clear",
            if clr_en { c(p.raised) } else { c(p.inset) },
            if clr_en && self.hover == Some(UiTarget::ClearSearch) {
                COL_SKY
            } else {
                c(p.line)
            },
            if clr_en { c(p.text) } else { c(p.muted) },
            11,
            false,
        );

        // Sort bar + scroll controls
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            176,
            109,
            "Sort:",
            c(p.muted),
            Rect::from_xywh(174, 104, 36, 24),
        );
        for (i, ord) in SortOrder::ALL.iter().copied().enumerate() {
            let r = layout::sort_btn_rect(i);
            let active = self.doc.sort_order == ord;
            let hov = self.hover == Some(UiTarget::SortOrder(i));
            let (bg, border, fg) = if active {
                (COL_SKY_BG, COL_SKY, Color::rgb(235, 248, 255))
            } else if hov {
                (c(p.raised), COL_SKY, c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.muted))
            };
            self.draw_pill_btn(surf, r, ord.label(), bg, border, fg, 10, active);
        }

        // Compact scroll counter + up/down buttons
        let can_up = self.doc.list_scroll > 0;
        let can_dn = self.doc.list_scroll + VISIBLE_PAPER_ROWS < self.doc.filtered_indices.len();
        let range_txt = format!("{}/{}", self.doc.filtered_indices.len(), self.doc.entries.len());
        let rw = fonts::text_width(Weight::Regular, 10, &range_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            (482 - rw).max(454),
            110,
            &range_txt,
            c(p.muted),
            Rect::from_xywh(454, 104, 30, 24),
        );
        self.draw_pill_btn(
            surf,
            layout::scroll_up_rect(),
            "^",
            if can_up { c(p.raised) } else { c(p.inset) },
            if can_up && self.hover == Some(UiTarget::ScrollUp) {
                COL_SKY
            } else {
                c(p.line)
            },
            if can_up { c(p.text) } else { c(p.muted) },
            11,
            true,
        );
        self.draw_pill_btn(
            surf,
            layout::scroll_down_rect(),
            "v",
            if can_dn { c(p.raised) } else { c(p.inset) },
            if can_dn && self.hover == Some(UiTarget::ScrollDown) {
                COL_SKY
            } else {
                c(p.line)
            },
            if can_dn { c(p.text) } else { c(p.muted) },
            11,
            true,
        );

        // Divider below controls
        surf.fill_rect(Rect::from_xywh(174, 134, 368, 1), c(p.line));

        let rows = self.doc.visible_rows_count();
        if rows == 0 {
            let empty_r = Rect::from_xywh(186, 180, 344, 68);
            surf.fill_rounded_rect(empty_r, 6, c(p.inset));
            surf.draw_rounded_outline(empty_r, 6, c(p.line));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                13,
                empty_r.left + 16,
                empty_r.top + 16,
                "No papers match active filters",
                c(p.text),
                empty_r,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                empty_r.left + 16,
                empty_r.top + 38,
                "Clear search or click 'Reset Filters' in the sidebar.",
                c(p.muted),
                empty_r,
            );
            return;
        }

        for row in 0..rows {
            let Some(entry) = self.doc.visible_entry_at(row) else {
                continue;
            };
            let r = layout::paper_row_rect(row);
            let sel = self.doc.selected_id == Some(entry.id);
            let hov = self.hover == Some(UiTarget::PaperRow(row));
            let col_acc = collection_accent(entry.collection);

            let (bg, border) = if sel {
                (blend(c(p.raised), COL_SKY, 1, 5), COL_SKY)
            } else if hov {
                (blend(c(p.surface), c(p.raised), 3, 4), blend(c(p.line), COL_SKY, 1, 2))
            } else {
                (blend(c(p.surface), c(p.inset), 1, 3), c(p.line))
            };
            surf.fill_rounded_rect(r, 6, bg);
            surf.draw_rounded_outline(r, 6, border);

            // Left collection color stripe
            surf.fill_rounded_rect(
                Rect::from_xywh(r.left + 2, r.top + 5, 3, r.height() - 10),
                1,
                col_acc,
            );

            // Top row: [Year] badge + Title + [Star] + [Status Pill]
            let yr_txt = if entry.year > 0 {
                format!("{}", entry.year)
            } else {
                String::from("n.d.")
            };
            let yr_r = Rect::from_xywh(r.left + 10, r.top + 5, 38, 17);
            surf.fill_rounded_rect(yr_r, 4, c(p.inset));
            let yw = fonts::text_width(Weight::Bold, 10, &yr_txt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                yr_r.left + (yr_r.width() - yw) / 2,
                yr_r.top + 3,
                &yr_txt,
                COL_SKY,
                yr_r,
            );

            // Right-aligned status pill
            let st_txt = entry.status.short_label();
            let st_w = (fonts::text_width(Weight::Bold, 10, st_txt) + 12).max(46);
            let st_r = Rect::from_xywh(r.right - st_w - 6, r.top + 5, st_w, 17);
            surf.fill_rounded_rect(st_r, 4, status_bg(entry.status));
            let sw = fonts::text_width(Weight::Bold, 10, st_txt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                st_r.left + (st_r.width() - sw) / 2,
                st_r.top + 3,
                st_txt,
                status_fg(entry.status),
                st_r,
            );

            // Optional Gold Star chip immediately left of status pill
            let title_right = if entry.starred {
                let star_r = Rect::from_xywh(st_r.left - 20, r.top + 5, 16, 17);
                surf.fill_rounded_rect(star_r, 4, COL_GOLD_BG);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    11,
                    star_r.left + 4,
                    star_r.top + 2,
                    "*",
                    COL_GOLD,
                    star_r,
                );
                star_r.left - 5
            } else {
                st_r.left - 6
            };

            let title_x = yr_r.right + 6;
            let title_max_w = (title_right - title_x).max(20);
            let disp_title = entry.display_title();
            let title_fit = fit_text_ellipsis(Weight::Bold, 12, &disp_title, title_max_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                title_x,
                r.top + 6,
                &title_fit,
                if sel { Color::rgb(250, 252, 255) } else { c(p.text) },
                Rect::from_xywh(title_x, r.top + 3, title_max_w, 20),
            );

            // Bottom row: Authors · Venue (left) + first #tag chip (right)
            let mut meta_right = r.right - 6;
            if let Some(first_tag) = entry.tags.first() {
                let tag_lbl = format!("#{first_tag}");
                let tw = fonts::text_width(Weight::Regular, 10, &tag_lbl);
                let pill_w = (tw + 10).min(96);
                let tag_r = Rect::from_xywh(meta_right - pill_w, r.top + 26, pill_w, 16);
                surf.fill_rounded_rect(tag_r, 4, COL_VIOLET_BG);
                let tfit = fit_text_ellipsis(Weight::Regular, 10, &tag_lbl, pill_w - 6);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    tag_r.left + 4,
                    tag_r.top + 2,
                    &tfit,
                    COL_VIOLET,
                    tag_r,
                );
                meta_right = tag_r.left - 6;
            }

            let meta_x = r.left + 10;
            let meta_max_w = (meta_right - meta_x).max(20);
            let meta_raw = format!(
                "{}  -  {}",
                entry.short_authors_display(),
                entry.display_venue()
            );
            let meta_fit = fit_text_ellipsis(Weight::Regular, 11, &meta_raw, meta_max_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                meta_x,
                r.top + 28,
                &meta_fit,
                c(p.muted),
                Rect::from_xywh(meta_x, r.top + 25, meta_max_w, 18),
            );
        }
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let insp_bg = blend(c(p.surface), c(p.inset), 1, 4);
        surf.fill_rect(INSPECTOR_RECT, insp_bg);

        // Inspector Tabs
        let tabs = [
            (layout::tab_cite_rect(), UiTarget::TabCite, "Cite & BibTeX", InspectorTab::Citation),
            (layout::tab_edit_rect(), UiTarget::TabEdit, "Edit Entry", InspectorTab::Edit),
            (layout::tab_notes_rect(), UiTarget::TabNotes, "Notes & RIS", InspectorTab::Notes),
        ];
        for (r, target, lbl, tab_kind) in tabs {
            let active = self.doc.inspector_tab == tab_kind;
            let hov = self.hover == Some(target);
            let (bg, border, fg) = if active {
                (COL_SKY_BG, COL_SKY, Color::rgb(245, 250, 255))
            } else if hov {
                (c(p.raised), COL_SKY, c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.muted))
            };
            self.draw_pill_btn(surf, r, lbl, bg, border, fg, 11, active);
        }

        // Selected Entry Quick Action Strip
        let has_sel = self.doc.selected_entry().is_some();
        let (starred, st_lbl, st_fg, st_bg, ty_lbl, col_lbl, col_acc) =
            match self.doc.selected_entry() {
                Some(e) => (
                    e.starred,
                    e.status.label(),
                    status_fg(e.status),
                    status_bg(e.status),
                    e.entry_type.short_label(),
                    e.collection.short_label(),
                    collection_accent(e.collection),
                ),
                None => (
                    false,
                    "Status",
                    c(p.muted),
                    c(p.inset),
                    "@type",
                    "Folder",
                    c(p.muted),
                ),
            };

        let star_lbl = if starred { "* Starred" } else { "+ Star" };
        self.draw_pill_btn(
            surf,
            layout::toggle_star_rect(),
            star_lbl,
            if starred { COL_GOLD_BG } else { c(p.inset) },
            if starred {
                COL_GOLD
            } else if self.hover == Some(UiTarget::ToggleStar) && has_sel {
                COL_GOLD
            } else {
                c(p.line)
            },
            if starred { COL_GOLD } else if has_sel { c(p.text) } else { c(p.muted) },
            10,
            starred,
        );
        self.draw_pill_btn(
            surf,
            layout::cycle_status_rect(),
            st_lbl,
            st_bg,
            if has_sel { st_fg } else { c(p.line) },
            st_fg,
            10,
            has_sel,
        );
        self.draw_pill_btn(
            surf,
            layout::cycle_type_rect(),
            ty_lbl,
            if has_sel { COL_VIOLET_BG } else { c(p.inset) },
            if has_sel && self.hover == Some(UiTarget::CycleType) {
                COL_VIOLET
            } else {
                c(p.line)
            },
            if has_sel { COL_VIOLET } else { c(p.muted) },
            10,
            false,
        );
        self.draw_pill_btn(
            surf,
            layout::cycle_col_rect(),
            col_lbl,
            if has_sel {
                blend(c(p.inset), col_acc, 1, 4)
            } else {
                c(p.inset)
            },
            if has_sel { col_acc } else { c(p.line) },
            if has_sel { col_acc } else { c(p.muted) },
            10,
            false,
        );

        match self.doc.inspector_tab {
            InspectorTab::Citation => self.draw_inspector_citation(surf, p),
            InspectorTab::Edit => self.draw_inspector_edit(surf, p),
            InspectorTab::Notes => self.draw_inspector_notes(surf, p),
        }
    }

    fn draw_inspector_citation(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // 1. Selected paper summary card
        let mr = layout::selected_meta_rect();
        surf.fill_rounded_rect(mr, 6, c(p.raised));
        surf.draw_rounded_outline(mr, 6, c(p.line));
        let inner_w = mr.width() - 16;

        if let Some(e) = self.doc.selected_entry() {
            let tlines = wrap_text_lines(Weight::Bold, 12, &e.display_title(), inner_w, 2);
            let mut ty = mr.top + 6;
            for line in &tlines {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    mr.left + 8,
                    ty,
                    line,
                    Color::rgb(248, 250, 252),
                    Rect::from_xywh(mr.left + 6, ty - 1, inner_w + 4, 16),
                );
                ty += 15;
            }
            let key_doi = if e.doi.is_empty() {
                format!("@{}  |  {}", e.citekey, e.display_venue())
            } else {
                format!("@{}  |  DOI: {}", e.citekey, e.doi)
            };
            let kd_fit = fit_text_ellipsis(Weight::Regular, 10, &key_doi, inner_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                mr.left + 8,
                mr.bottom - 18,
                &kd_fit,
                COL_TEAL,
                Rect::from_xywh(mr.left + 6, mr.bottom - 20, inner_w + 4, 16),
            );
        } else {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                mr.left + 10,
                mr.top + 22,
                "No paper selected.",
                c(p.muted),
                mr,
            );
        }

        // 2. Five Citation Style buttons
        for (i, st) in CitationStyle::ALL.iter().copied().enumerate() {
            let r = layout::style_btn_rect(i);
            let active = self.doc.citation_style == st;
            let hov = self.hover == Some(UiTarget::CitationStyle(i));
            let (bg, border, fg) = if active {
                (COL_SKY_BG, COL_SKY, Color::rgb(240, 250, 255))
            } else if hov {
                (c(p.raised), COL_SKY, c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.muted))
            };
            self.draw_pill_btn(surf, r, st.short_label(), bg, border, fg, 10, active);
        }

        // 3. Live Formatted Citation Preview Card
        let cr = layout::citation_preview_rect();
        surf.fill_rounded_rect(cr, 6, c(p.inset));
        surf.draw_rounded_outline(cr, 6, blend(c(p.line), COL_SKY, 1, 2));
        let hdr = format!(
            "FORMATTED CITATION ({})",
            self.doc.citation_style.full_label()
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            cr.left + 8,
            cr.top + 6,
            &hdr,
            COL_SKY,
            Rect::from_xywh(cr.left + 6, cr.top + 4, cr.width() - 12, 14),
        );

        let cite_txt = self.doc.selected_citation_text();
        let clines = wrap_text_lines(Weight::Regular, 11, &cite_txt, cr.width() - 18, 5);
        let mut cy = cr.top + 24;
        for line in &clines {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                cr.left + 9,
                cy,
                line,
                Color::rgb(236, 242, 250),
                Rect::from_xywh(cr.left + 6, cy - 1, cr.width() - 12, 16),
            );
            cy += 15;
        }

        // Bottom tag chips inside citation card footer
        if let Some(e) = self.doc.selected_entry() {
            let footer_txt = format!("\\cite{{{}}}  |  {}", e.citekey, e.tags_csv());
            let ffit = fit_text_ellipsis(Weight::Regular, 10, &footer_txt, cr.width() - 18);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                cr.left + 9,
                cr.bottom - 16,
                &ffit,
                COL_VIOLET,
                Rect::from_xywh(cr.left + 6, cr.bottom - 18, cr.width() - 12, 15),
            );
        }

        // 4. Source Inspector Header & Toggle (`BibTeX .bib` / `RIS .ris`)
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            558,
            360,
            "SOURCE INSPECTOR",
            c(p.muted),
            Rect::from_xywh(556, 354, 150, 22),
        );
        self.draw_pill_btn(
            surf,
            layout::source_bib_rect(),
            "BibTeX .bib",
            if self.doc.source_format == SourceFormat::BibTex {
                COL_VIOLET_BG
            } else {
                c(p.inset)
            },
            if self.doc.source_format == SourceFormat::BibTex {
                COL_VIOLET
            } else {
                c(p.line)
            },
            if self.doc.source_format == SourceFormat::BibTex {
                Color::rgb(245, 240, 255)
            } else {
                c(p.muted)
            },
            10,
            self.doc.source_format == SourceFormat::BibTex,
        );
        self.draw_pill_btn(
            surf,
            layout::source_ris_rect(),
            "RIS .ris",
            if self.doc.source_format == SourceFormat::Ris {
                COL_EMERALD_BG
            } else {
                c(p.inset)
            },
            if self.doc.source_format == SourceFormat::Ris {
                COL_EMERALD
            } else {
                c(p.line)
            },
            if self.doc.source_format == SourceFormat::Ris {
                Color::rgb(235, 255, 245)
            } else {
                c(p.muted)
            },
            10,
            self.doc.source_format == SourceFormat::Ris,
        );

        // 5. Syntax-Highlighted BibTeX / RIS Source Box
        let sr = layout::source_preview_rect();
        surf.fill_rounded_rect(sr, 6, Color::rgb(14, 19, 30));
        surf.draw_rounded_outline(sr, 6, c(p.line));
        let src = self.doc.selected_source_text();
        self.draw_syntax_source(surf, sr, &src, self.doc.source_format, p);
    }

    fn draw_syntax_source(
        &self,
        surf: &mut SurfaceMut<'_>,
        sr: Rect,
        src: &str,
        fmt: SourceFormat,
        p: &gui_core::appearance::Palette,
    ) {
        let inner_w = sr.width() - 16;
        let max_rows = ((sr.height() - 12) / 14).max(1) as usize;
        let mut sy = sr.top + 7;

        for raw_line in src.lines().take(max_rows) {
            let clip = Rect::from_xywh(sr.left + 6, sy - 1, inner_w + 4, 14);
            match fmt {
                SourceFormat::BibTex => {
                    if raw_line.starts_with('@') {
                        if let Some(brace) = raw_line.find('{') {
                            let head = &raw_line[..brace];
                            let rest = &raw_line[brace..];
                            let hw = fonts::text_width(Weight::Bold, 10, head);
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Bold,
                                10,
                                sr.left + 8,
                                sy,
                                head,
                                COL_VIOLET,
                                clip,
                            );
                            let rfit = fit_text_ellipsis(Weight::Bold, 10, rest, (inner_w - hw).max(10));
                            fonts::draw_text(
                                surf,
                                &self.font,
                                Weight::Bold,
                                10,
                                sr.left + 8 + hw,
                                sy,
                                &rfit,
                                COL_GOLD,
                                clip,
                            );
                        } else {
                            let fit = fit_text_ellipsis(Weight::Regular, 10, raw_line, inner_w);
                            fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8, sy, &fit, COL_VIOLET, clip);
                        }
                    } else if let Some(eq) = raw_line.find(" = ") {
                        let key = &raw_line[..eq];
                        let eq_str = " = ";
                        let val = &raw_line[eq + 3..];
                        let kw = fonts::text_width(Weight::Bold, 10, key);
                        let ew = fonts::text_width(Weight::Regular, 10, eq_str);
                        fonts::draw_text(surf, &self.font, Weight::Bold, 10, sr.left + 8, sy, key, COL_SKY, clip);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8 + kw, sy, eq_str, c(p.muted), clip);
                        let vfit = fit_text_ellipsis(Weight::Regular, 10, val, (inner_w - kw - ew).max(10));
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8 + kw + ew, sy, &vfit, COL_EMERALD, clip);
                    } else {
                        let fit = fit_text_ellipsis(Weight::Regular, 10, raw_line, inner_w);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8, sy, &fit, c(p.muted), clip);
                    }
                }
                SourceFormat::Ris => {
                    if raw_line.len() >= 5 && &raw_line[2..5] == "  -" {
                        let tag = &raw_line[0..2];
                        let sep = "  - ";
                        let val = if raw_line.len() > 5 { raw_line[5..].trim() } else { "" };
                        let tw = fonts::text_width(Weight::Bold, 10, tag);
                        let sw = fonts::text_width(Weight::Regular, 10, sep);
                        fonts::draw_text(surf, &self.font, Weight::Bold, 10, sr.left + 8, sy, tag, COL_TEAL, clip);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8 + tw, sy, sep, c(p.muted), clip);
                        let vfit = fit_text_ellipsis(Weight::Regular, 10, val, (inner_w - tw - sw).max(10));
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8 + tw + sw, sy, &vfit, Color::rgb(230, 238, 248), clip);
                    } else {
                        let fit = fit_text_ellipsis(Weight::Regular, 10, raw_line, inner_w);
                        fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8, sy, &fit, c(p.muted), clip);
                    }
                }
            }
            sy += 14;
        }
    }

    fn draw_inspector_edit(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let Some(e) = self.doc.selected_entry() else {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                564,
                160,
                "Select or add a reference to edit fields.",
                c(p.muted),
                Rect::from_xywh(556, 150, 316, 30),
            );
            return;
        };

        let draw_row_label = |surf: &mut SurfaceMut<'_>, y: i32, lbl: &str| {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                556,
                y + 6,
                lbl,
                c(p.muted),
                Rect::from_xywh(556, y, 64, 24),
            );
        };

        draw_row_label(surf, 140, "Citekey");
        self.draw_textbox_field(
            surf,
            layout::edit_citekey_rect(),
            &e.citekey,
            "author2025key",
            self.doc.focus == FocusField::EditCitekey,
            self.hover == Some(UiTarget::EditCitekey),
            p,
        );

        draw_row_label(surf, 174, "Title");
        self.draw_textbox_field(
            surf,
            layout::edit_title_rect(),
            &e.title,
            "Paper title",
            self.doc.focus == FocusField::EditTitle,
            self.hover == Some(UiTarget::EditTitle),
            p,
        );

        draw_row_label(surf, 208, "Authors");
        self.draw_textbox_field(
            surf,
            layout::edit_authors_rect(),
            &e.authors,
            "Last, First and Last2, First2",
            self.doc.focus == FocusField::EditAuthors,
            self.hover == Some(UiTarget::EditAuthors),
            p,
        );

        draw_row_label(surf, 242, "Venue");
        self.draw_textbox_field(
            surf,
            layout::edit_venue_rect(),
            &e.venue,
            "Journal or Conference",
            self.doc.focus == FocusField::EditVenue,
            self.hover == Some(UiTarget::EditVenue),
            p,
        );

        draw_row_label(surf, 276, "Year");
        let yr_owned = if self.doc.focus == FocusField::EditYear {
            self.year_buf.clone()
        } else if e.year > 0 {
            format!("{}", e.year)
        } else {
            String::new()
        };
        self.draw_textbox_field(
            surf,
            layout::edit_year_rect(),
            &yr_owned,
            "2025",
            self.doc.focus == FocusField::EditYear,
            self.hover == Some(UiTarget::EditYear),
            p,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            722,
            282,
            "Vol",
            c(p.muted),
            Rect::from_xywh(720, 276, 26, 24),
        );
        self.draw_textbox_field(
            surf,
            layout::edit_volume_rect(),
            &e.volume,
            "30",
            self.doc.focus == FocusField::EditVolume,
            self.hover == Some(UiTarget::EditVolume),
            p,
        );

        draw_row_label(surf, 310, "Pages");
        self.draw_textbox_field(
            surf,
            layout::edit_pages_rect(),
            &e.pages,
            "5998-6008",
            self.doc.focus == FocusField::EditPages,
            self.hover == Some(UiTarget::EditPages),
            p,
        );

        draw_row_label(surf, 344, "DOI");
        self.draw_textbox_field(
            surf,
            layout::edit_doi_rect(),
            &e.doi,
            "10.1145/...",
            self.doc.focus == FocusField::EditDoi,
            self.hover == Some(UiTarget::EditDoi),
            p,
        );

        draw_row_label(surf, 378, "URL");
        self.draw_textbox_field(
            surf,
            layout::edit_url_rect(),
            &e.url,
            "https://...",
            self.doc.focus == FocusField::EditUrl,
            self.hover == Some(UiTarget::EditUrl),
            p,
        );

        draw_row_label(surf, 412, "Tags");
        let tags_owned = if self.doc.focus == FocusField::EditTags {
            self.tags_buf.clone()
        } else {
            e.tags_csv()
        };
        self.draw_textbox_field(
            surf,
            layout::edit_tags_rect(),
            &tags_owned,
            "transformers, attention, llm",
            self.doc.focus == FocusField::EditTags,
            self.hover == Some(UiTarget::EditTags),
            p,
        );

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            558,
            448,
            "ABSTRACT",
            c(p.muted),
            Rect::from_xywh(556, 446, 120, 16),
        );
        let abs_r = layout::edit_abstract_rect();
        let abs_focused = self.doc.focus == FocusField::EditAbstract;
        surf.fill_rounded_rect(abs_r, 5, c(p.inset));
        surf.draw_rounded_outline(abs_r, 5, if abs_focused { COL_SKY } else { c(p.line) });
        let abs_display = if abs_focused {
            self.ime.shown(&e.abstract_text)
        } else {
            e.abstract_text.clone()
        };
        let alines = wrap_text_lines(Weight::Regular, 10, &abs_display, abs_r.width() - 12, 3);
        let mut ay = abs_r.top + 5;
        for line in &alines {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                abs_r.left + 6,
                ay,
                line,
                c(p.text),
                Rect::from_xywh(abs_r.left + 4, ay - 1, abs_r.width() - 8, 13),
            );
            ay += 13;
        }

        self.draw_pill_btn(
            surf,
            layout::auto_citekey_rect(),
            "Auto-Gen Citekey",
            if self.hover == Some(UiTarget::AutoCitekey) {
                COL_SKY_BG
            } else {
                c(p.raised)
            },
            COL_SKY,
            Color::rgb(235, 248, 255),
            11,
            true,
        );
        self.draw_pill_btn(
            surf,
            layout::copy_bib_rect(),
            "Copy BibTeX",
            if self.hover == Some(UiTarget::CopyBib) {
                COL_VIOLET_BG
            } else {
                c(p.raised)
            },
            COL_VIOLET,
            Color::rgb(245, 240, 255),
            11,
            true,
        );
    }

    fn draw_inspector_notes(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // 1. Paper Abstract Box
        let ar = layout::abstract_box_rect();
        surf.fill_rounded_rect(ar, 6, c(p.inset));
        surf.draw_rounded_outline(ar, 6, c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            ar.left + 8,
            ar.top + 6,
            "ABSTRACT",
            COL_SKY,
            Rect::from_xywh(ar.left + 6, ar.top + 4, ar.width() - 12, 14),
        );
        let abs = self
            .doc
            .selected_entry()
            .map(|e| e.abstract_text.as_str())
            .unwrap_or("No reference selected.");
        let alines = wrap_text_lines(Weight::Regular, 10, abs, ar.width() - 16, 6);
        let mut ay = ar.top + 22;
        for line in &alines {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                ar.left + 8,
                ay,
                line,
                c(p.text),
                Rect::from_xywh(ar.left + 6, ay - 1, ar.width() - 12, 14),
            );
            ay += 13;
        }

        // 2. Reading Notes Editor
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            558,
            254,
            "READING NOTES (CLICK TO EDIT)",
            COL_AMBER,
            Rect::from_xywh(556, 252, 316, 16),
        );
        let nr = layout::edit_notes_rect();
        let n_foc = self.doc.focus == FocusField::EditNotes;
        surf.fill_rounded_rect(nr, 6, c(p.inset));
        surf.draw_rounded_outline(
            nr,
            6,
            if n_foc {
                COL_AMBER
            } else if self.hover == Some(UiTarget::EditNotes) {
                blend(c(p.line), COL_AMBER, 1, 2)
            } else {
                c(p.line)
            },
        );
        let notes_str = self
            .doc
            .selected_entry()
            .map(|e| e.notes.as_str())
            .unwrap_or("");
        let notes_display = if n_foc {
            self.ime.shown(notes_str)
        } else {
            String::from(notes_str)
        };
        if notes_display.is_empty() && !n_foc {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                nr.left + 8,
                nr.top + 10,
                "Click to record key takeaways, critiques, or quotes...",
                c(p.muted),
                nr,
            );
        } else {
            let nlines = wrap_text_lines(Weight::Regular, 11, &notes_display, nr.width() - 16, 6);
            let mut ny = nr.top + 8;
            for line in &nlines {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    nr.left + 8,
                    ny,
                    line,
                    Color::rgb(248, 245, 232),
                    Rect::from_xywh(nr.left + 6, ny - 1, nr.width() - 12, 16),
                );
                ny += 16;
            }
            if n_foc {
                let last_w = nlines
                    .last()
                    .map(|l| fonts::text_width(Weight::Regular, 11, l))
                    .unwrap_or(0);
                let cy = (ny - 16).max(nr.top + 8);
                let cx = (nr.left + 8 + last_w + 2).min(nr.right - 6);
                surf.fill_rect(Rect::from_xywh(cx, cy, 2, 13), COL_AMBER);
            }
        }

        // 3. Action row
        let has_sel = self.doc.selected_entry().is_some();
        self.draw_pill_btn(
            surf,
            layout::clear_notes_rect(),
            "Clear Notes",
            c(p.raised),
            if has_sel && self.hover == Some(UiTarget::ClearNotes) {
                COL_ROSE
            } else {
                c(p.line)
            },
            if has_sel { c(p.text) } else { c(p.muted) },
            10,
            false,
        );
        self.draw_pill_btn(
            surf,
            layout::copy_ris_rect(),
            "Copy RIS",
            if has_sel { COL_EMERALD_BG } else { c(p.inset) },
            if has_sel { COL_EMERALD } else { c(p.line) },
            if has_sel { COL_EMERALD } else { c(p.muted) },
            10,
            has_sel,
        );
        self.draw_pill_btn(
            surf,
            layout::copy_bib_notes_rect(),
            "Copy BibTeX",
            if has_sel { COL_VIOLET_BG } else { c(p.inset) },
            if has_sel { COL_VIOLET } else { c(p.line) },
            if has_sel { COL_VIOLET } else { c(p.muted) },
            10,
            has_sel,
        );

        // 4. RIS Record Preview
        let rr = layout::ris_preview_rect();
        surf.fill_rounded_rect(rr, 6, Color::rgb(14, 19, 30));
        surf.draw_rounded_outline(rr, 6, c(p.line));
        let ris = self.doc.selected_ris_text();
        self.draw_syntax_source(surf, rr, &ris, SourceFormat::Ris, p);
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.inset));
        surf.fill_rect(Rect::from_xywh(0, STATUS_RECT.top, WIN_W, 1), c(p.line));

        let right_meta = format!(
            "{} | {} refs | Undo:{} Redo:{} | Ctrl+C Cite  S Star  R Status",
            self.doc.citation_style.short_label(),
            self.doc.filtered_indices.len(),
            self.doc.undo_depth(),
            self.doc.redo_depth()
        );
        let right_w = fonts::text_width(Weight::Regular, 10, &right_meta).min(360);
        let right_x = WIN_W - right_w - 10;
        let left_max_w = (right_x - 20).max(120);

        let left_fit = fit_text_ellipsis(Weight::Regular, 11, &self.doc.status, left_max_w);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            10,
            STATUS_RECT.top + 6,
            &left_fit,
            c(p.text),
            Rect::from_xywh(8, STATUS_RECT.top + 2, left_max_w + 4, STATUS_RECT.height() - 4),
        );

        let right_fit = fit_text_ellipsis(Weight::Regular, 10, &right_meta, WIN_W - right_x - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            right_x,
            STATUS_RECT.top + 7,
            &right_fit,
            c(p.muted),
            Rect::from_xywh(
                right_x,
                STATUS_RECT.top + 2,
                WIN_W - right_x - 6,
                STATUS_RECT.height() - 4,
            ),
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.sync_edit_buffers(false);
        let theme = desktop_theme();
        let p = theme.palette();
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(
                &mut surf,
                &self.font,
                "CiteVault — Academic Reference & Citation Workstation",
                win.active,
                true,
            );
            self.draw_toolbar(&mut surf, p);
            self.draw_sidebar(&mut surf, p);
            self.draw_paper_list(&mut surf, p);
            self.draw_inspector(&mut surf, p);
            self.draw_status_bar(&mut surf, p);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "CiteVault",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees safe bare-metal 64 KiB user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        let ts = App::now_ms();
                        app.doc.sem_log.log_human(
                            ts,
                            semantic::NID_APP_CTL,
                            "key",
                            "keyboard",
                            &app.doc.status,
                        );
                        app.flush_clipboard(&mut client);
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    app.flush_ime();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("citevault"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        App::now_ms(),
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        app.sync_edit_buffers(true);
                        app.flush_clipboard(&mut client);
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            if let Some(target) = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.visible_rows_count(),
                                app.doc.popular_tags.len(),
                                app.doc.inspector_tab,
                            ) {
                                let is_focus_only = matches!(
                                    target,
                                    UiTarget::SearchInput
                                        | UiTarget::PathInput
                                        | UiTarget::EditCitekey
                                        | UiTarget::EditTitle
                                        | UiTarget::EditAuthors
                                        | UiTarget::EditVenue
                                        | UiTarget::EditYear
                                        | UiTarget::EditVolume
                                        | UiTarget::EditPages
                                        | UiTarget::EditDoi
                                        | UiTarget::EditUrl
                                        | UiTarget::EditTags
                                        | UiTarget::EditAbstract
                                        | UiTarget::EditNotes
                                );
                                app.handle_ui_click(target);
                                if is_focus_only {
                                    let (nid, verb, tgt) = App::target_log_info(target);
                                    app.doc.sem_log.log_human(
                                        App::now_ms(),
                                        nid,
                                        verb,
                                        tgt,
                                        &app.doc.status,
                                    );
                                }
                                app.flush_clipboard(&mut client);
                                redraw = true;
                                publish_sem = true;
                            } else {
                                app.set_focus(FocusField::None);
                                redraw = true;
                                publish_sem = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.visible_rows_count(),
                                app.doc.popular_tags.len(),
                                app.doc.inspector_tab,
                            );
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if LIST_PANE_RECT.contains_point(p.x, p.y) {
                            let changed = if p.wheel > 0 {
                                app.doc.scroll_list(-2)
                            } else if p.wheel < 0 {
                                app.doc.scroll_list(2)
                            } else {
                                false
                            };
                            if changed {
                                app.doc.sem_log.log_human(
                                    App::now_ms(),
                                    semantic::NID_PAPER_LIST,
                                    "scroll",
                                    "paper_list",
                                    if p.wheel > 0 { "up" } else { "down" },
                                );
                                redraw = true;
                                publish_sem = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }
        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
