//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for BookRead. Pure `no_std + alloc` so it is shared identically between
//! host `cargo test` and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8, verb_eq, CommandSpec,
    Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    FocusZone, PendingOsAction, ReaderState, ReadingTheme, SidebarTab, FONT_SIZES,
};

// ============================================================================
// Stable Semantic Node ID Constants (NID_APP_CTL = 1 is reserved)
// ============================================================================

// Navigation tabs (10..29)
pub const NODE_TAB_CHAPTERS: u32 = 10;
pub const NODE_TAB_BOOKMARKS: u32 = 11;
pub const NODE_TAB_LIBRARY: u32 = 12;

// Toolbar & reading navigation actions / toggles (30..59)
pub const NODE_BTN_TOGGLE_SIDEBAR: u32 = 30;
pub const NODE_BTN_THEME_LIGHT: u32 = 31;
pub const NODE_BTN_THEME_SEPIA: u32 = 32;
pub const NODE_BTN_THEME_DARK: u32 = 33;
pub const NODE_BTN_FONT_DOWN: u32 = 34;
pub const NODE_BTN_FONT_UP: u32 = 35;
pub const NODE_BTN_BOOKMARK_TOGGLE: u32 = 36;
pub const NODE_BTN_OPEN_LIBRARY: u32 = 37;

pub const NODE_BTN_PREV_CHAPTER: u32 = 40;
pub const NODE_BTN_PREV_PAGE: u32 = 41;
pub const NODE_BTN_NEXT_PAGE: u32 = 42;
pub const NODE_BTN_NEXT_CHAPTER: u32 = 43;
pub const NODE_BTN_SEARCH_PREV: u32 = 44;
pub const NODE_BTN_SEARCH_NEXT: u32 = 45;
pub const NODE_BTN_ADD_BOOKMARK: u32 = 46;
pub const NODE_BTN_PICK_FILE: u32 = 47;
pub const NODE_BTN_SCAN_HOME: u32 = 48;

// Inputs, reading document, sidebar ScrollArea & scrollbar Slider (60..79)
pub const NODE_INPUT_SEARCH: u32 = 60;
pub const NODE_DOCUMENT_PAGE: u32 = 61;
pub const NODE_LIST_SIDEBAR: u32 = 62;
pub const NODE_SCROLLBAR: u32 = 63;

// Visible chapter items (80..119 for chapters 0..39; 1000+idx for >= 40)
pub const NODE_CHAPTER_BASE: u32 = 80;
pub const NODE_CHAPTER_OVERFLOW_BASE: u32 = 1000;

// Output / result / status readouts & font slider (120..139)
pub const NODE_INFO_FONT_SIZE: u32 = 120;
pub const NODE_INFO_BOOK: u32 = 121;
pub const NODE_INFO_PAGE: u32 = 122;
pub const NODE_INFO_PROGRESS: u32 = 123;
pub const NODE_INFO_STATUS: u32 = 124;
pub const NODE_INFO_CHAPTER: u32 = 125;

// Tab-specific dynamic list item bands (collision-free across tabs)
pub const NODE_BOOKMARK_JUMP_BASE: u32 = 200;
pub const NODE_BOOKMARK_DEL_BASE: u32 = 300;
pub const NODE_LIB_BOOK_BASE: u32 = 400;
pub const NODE_LIB_FILE_BASE: u32 = 500;

const MAX_LIST_BAND: usize = 100;

/// Complete declarative Semantic Control v3 command surface for BookRead.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "book.open",
        args: "<idx|title>",
        summary: "Open a starter or library book",
    },
    CommandSpec {
        verb: "file.open",
        args: "<path>",
        summary: "Open local .epub, .md, or .txt file",
    },
    CommandSpec {
        verb: "file.pick",
        args: "",
        summary: "Open OS file picker dialog",
    },
    CommandSpec {
        verb: "file.scan",
        args: "",
        summary: "Scan /home folders for local books",
    },
    CommandSpec {
        verb: "chapter",
        args: "<1..N|next|prev|first|last|+N|-N>",
        summary: "Navigate chapters in active book",
    },
    CommandSpec {
        verb: "page",
        args: "<next|prev|top|bottom>",
        summary: "Turn page or jump to top/bottom",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N|=N>",
        summary: "Scroll reading pane vertically",
    },
    CommandSpec {
        verb: "theme",
        args: "<dark|sepia|light|next>",
        summary: "Switch reading theme palette",
    },
    CommandSpec {
        verb: "font",
        args: "<12|14|16|20|up|down|+1|-1|min|max>",
        summary: "Adjust reading font size",
    },
    CommandSpec {
        verb: "sidebar",
        args: "<on|off|toggle>",
        summary: "Toggle navigation sidebar or focus mode",
    },
    CommandSpec {
        verb: "tab",
        args: "<chapters|bookmarks|library>",
        summary: "Switch active sidebar tab",
    },
    CommandSpec {
        verb: "sidebar.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll active sidebar list",
    },
    CommandSpec {
        verb: "search",
        args: "<query|clear>",
        summary: "Search text in active book",
    },
    CommandSpec {
        verb: "search.next",
        args: "",
        summary: "Jump to next search match",
    },
    CommandSpec {
        verb: "search.prev",
        args: "",
        summary: "Jump to previous search match",
    },
    CommandSpec {
        verb: "bookmark.toggle",
        args: "",
        summary: "Toggle bookmark at current position",
    },
    CommandSpec {
        verb: "bookmark.add",
        args: "",
        summary: "Add bookmark at current position",
    },
    CommandSpec {
        verb: "bookmark.jump",
        args: "<idx>",
        summary: "Jump to saved bookmark by index",
    },
    CommandSpec {
        verb: "bookmark.delete",
        args: "<idx>",
        summary: "Delete saved bookmark by index",
    },
    CommandSpec {
        verb: "focus",
        args: "<reading|search|sidebar|next|prev>",
        summary: "Move active keyboard focus zone",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save reading progress and bookmarks",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh book, chapter, and progress status",
    },
];

#[inline]
pub fn chapter_node_id(idx: usize) -> u32 {
    if idx < 40 {
        NODE_CHAPTER_BASE + idx as u32
    } else {
        NODE_CHAPTER_OVERFLOW_BASE + idx as u32
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for BookRead.
pub fn schema_json(state: &ReaderState) -> String {
    let tree = build_semantic_tree(state);
    app_semantic::format_schema_json("bookread", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced inside a semantic handler into the primary logger.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

/// Build the complete, deterministic OS-native Semantic Control v3 tree from the current
/// `ReaderState` and its exact painted `Layout` rectangles.
pub fn build_semantic_tree(state: &ReaderState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let l = state.layout();
    let book = state.current_book();
    let chapter = state.current_chapter();
    let ch_count = book.chapters.len();
    let pct = state.book_progress_pct();
    let (cur_pg, tot_pg) = state.page_numbers();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | Ch {}/{} | Pg {}/{} | {} | {}px | {}%",
        book.title,
        state.chapter_idx + 1,
        ch_count,
        cur_pg,
        tot_pg,
        state.theme.name(),
        state.font_px(),
        pct
    );
    tree.app_control(l.app_control_rect(), "BookRead Control", &ctl_summary);

    // 1. Toolbar tabs & controls
    tree.checkbox(
        NODE_BTN_TOGGLE_SIDEBAR,
        l.btn_toc,
        "Toggle Sidebar",
        state.sidebar_open,
        true,
    );
    tree.tab(
        NODE_TAB_CHAPTERS,
        l.tab_chapters,
        "Chapters",
        state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters,
        false,
    );
    tree.tab(
        NODE_TAB_BOOKMARKS,
        l.tab_bookmarks,
        "Bookmarks",
        state.sidebar_open && state.sidebar_tab == SidebarTab::Bookmarks,
        false,
    );
    tree.tab(
        NODE_TAB_LIBRARY,
        l.tab_library,
        "Library",
        state.sidebar_open && state.sidebar_tab == SidebarTab::Library,
        false,
    );

    tree.button(
        NODE_BTN_THEME_LIGHT,
        l.btn_theme_light,
        "Light Theme",
        true,
        state.theme == ReadingTheme::Light,
    );
    tree.button(
        NODE_BTN_THEME_SEPIA,
        l.btn_theme_sepia,
        "Sepia Theme",
        true,
        state.theme == ReadingTheme::Sepia,
    );
    tree.button(
        NODE_BTN_THEME_DARK,
        l.btn_theme_dark,
        "Dark Theme",
        true,
        state.theme == ReadingTheme::Dark,
    );

    tree.button(
        NODE_BTN_FONT_DOWN,
        l.btn_font_down,
        "Decrease Font Size",
        state.font_idx > 0,
        false,
    );
    let font_val = format!("{}px", state.font_px());
    tree.slider(
        NODE_INFO_FONT_SIZE,
        l.font_badge,
        "Font Size",
        &font_val,
        true,
        false,
    );
    tree.button(
        NODE_BTN_FONT_UP,
        l.btn_font_up,
        "Increase Font Size",
        state.font_idx + 1 < FONT_SIZES.len(),
        false,
    );

    tree.checkbox(
        NODE_BTN_BOOKMARK_TOGGLE,
        l.btn_bookmark,
        "Bookmark Page",
        state.current_bookmark_index().is_some(),
        true,
    );
    tree.button(NODE_BTN_OPEN_LIBRARY, l.btn_open, "Open Library", true, false);

    // 2. Book & chapter readout panels
    let book_rect = if state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters {
        l.book_card
    } else {
        Rect::new(
            l.page_card.left + 12,
            l.page_card.top + 2,
            l.page_card.right - 40,
            l.page_card.top + 14,
        )
    };
    let book_summary = format!("{} by {} ({}%)", book.title, book.author, pct);
    tree.panel(NODE_INFO_BOOK, book_rect, "Current Book", &book_summary);

    let ch_heading_rect = Rect::new(
        l.page_text.left,
        l.page_text.top,
        l.page_text.right,
        (l.page_text.top + 24).min(l.page_text.bottom),
    );
    let ch_summary = format!("Ch {}/{}: {}", state.chapter_idx + 1, ch_count, chapter.title);
    tree.label_val(NODE_INFO_CHAPTER, ch_heading_rect, "Current Chapter", &ch_summary);

    // 3. Reading document, scrollbar slider, & bottom navigation controls
    let preview = state.visible_page_preview();
    let mut doc_states = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_COMMAND
        | CAP_SET_VALUE;
    if state.focus == FocusZone::ReadingPane {
        doc_states |= ST_FOCUSED;
    }
    tree.push(
        NODE_DOCUMENT_PAGE,
        Role::Document,
        doc_states,
        l.page_card,
        "Reading Pane",
        &preview,
    );

    let ch_scroll_pct = if state.max_scroll() <= 0 {
        0
    } else {
        ((state.scroll_y.max(0) as i64 * 100) / (state.max_scroll() as i64)).clamp(0, 100) as i32
    };
    let sb_val = format!("{}% ({}/{})", ch_scroll_pct, state.scroll_y, state.max_scroll());
    tree.push(
        NODE_SCROLLBAR,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_SCROLL,
        l.scrollbar,
        "Reading Scrollbar",
        &sb_val,
    );

    tree.button(
        NODE_BTN_PREV_CHAPTER,
        l.btn_prev_ch,
        "Previous Chapter",
        state.chapter_idx > 0,
        false,
    );
    tree.button(
        NODE_BTN_PREV_PAGE,
        l.btn_prev_pg,
        "Previous Page",
        state.can_page_up(),
        false,
    );
    let page_summary = format!(
        "Page {} of {} • Ch {}/{} • {}",
        cur_pg,
        tot_pg,
        state.chapter_idx + 1,
        ch_count,
        state.theme.name()
    );
    tree.label_val(NODE_INFO_PAGE, l.page_nav_mid(), "Page Position", &page_summary);
    tree.button(
        NODE_BTN_NEXT_PAGE,
        l.btn_next_pg,
        "Next Page",
        state.can_page_down(),
        false,
    );
    tree.button(
        NODE_BTN_NEXT_CHAPTER,
        l.btn_next_ch,
        "Next Chapter",
        state.chapter_idx + 1 < ch_count,
        false,
    );

    // 4. Status bar readouts
    let progress_txt = format!(
        "{}% • ~{} min left • {} bookmarks",
        pct,
        state.est_minutes_left(),
        state.bookmarks.len()
    );
    tree.label_val(NODE_INFO_PROGRESS, l.status_left(), "Reading Progress", &progress_txt);
    tree.label_val(NODE_INFO_STATUS, l.status_mid(), "Status", &state.status_msg);

    // 5. Active sidebar controls, ScrollArea container, & visible child list items
    if state.sidebar_open {
        match state.sidebar_tab {
            SidebarTab::Chapters => {
                tree.textbox(
                    NODE_INPUT_SEARCH,
                    l.search_box,
                    "Search in book",
                    &state.search_query,
                    state.search_focused(),
                );
                let has_hits = !state.search_hits.is_empty();
                tree.button(
                    NODE_BTN_SEARCH_PREV,
                    l.search_prev,
                    "Previous Search Match",
                    has_hits,
                    false,
                );
                tree.button(
                    NODE_BTN_SEARCH_NEXT,
                    l.search_next,
                    "Next Search Match",
                    has_hits,
                    false,
                );

                let list_val = format!("{} chapters (scroll {})", ch_count, state.sidebar_scroll);
                tree.push(
                    NODE_LIST_SIDEBAR,
                    Role::ScrollArea,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
                    l.chapter_list,
                    "Chapter List",
                    &list_val,
                );

                let clip = l.chapter_list;
                for (idx, ch) in book.chapters.iter().enumerate() {
                    let row = l.chapter_row_rect(idx, state.sidebar_scroll);
                    let vis = row.intersect(clip);
                    if vis.width() <= 0 || vis.height() <= 0 {
                        continue;
                    }
                    let lbl = format!("{:02} {}", idx + 1, ch.title);
                    let val = match (idx == state.chapter_idx, state.chapter_has_bookmark(idx)) {
                        (true, true) => "Current • Bookmarked",
                        (true, false) => "Current",
                        (false, true) => "Bookmarked",
                        (false, false) => "",
                    };
                    tree.list_item_in(
                        chapter_node_id(idx),
                        NODE_LIST_SIDEBAR,
                        vis,
                        &lbl,
                        val,
                        idx == state.chapter_idx,
                    );
                }
            }
            SidebarTab::Bookmarks => {
                tree.button(
                    NODE_BTN_ADD_BOOKMARK,
                    l.bm_add_btn,
                    "Add Bookmark Here",
                    true,
                    false,
                );
                let list_val = format!(
                    "{} bookmarks (scroll {})",
                    state.bookmarks.len(),
                    state.sidebar_scroll
                );
                tree.push(
                    NODE_LIST_SIDEBAR,
                    Role::ScrollArea,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
                    l.bm_list,
                    "Bookmarks List",
                    &list_val,
                );

                let clip = l.bm_list;
                for (idx, bm) in state.bookmarks.iter().enumerate().take(MAX_LIST_BAND) {
                    let row = l.bookmark_row_rect(idx, state.sidebar_scroll);
                    let vis = row.intersect(clip);
                    if vis.width() <= 0 || vis.height() <= 0 {
                        continue;
                    }
                    let del_vis = l.bookmark_delete_rect(idx, state.sidebar_scroll).intersect(clip);
                    let jump_vis = if del_vis.width() > 0 && del_vis.left > vis.left + 4 {
                        Rect::new(vis.left, vis.top, del_vis.left - 2, vis.bottom)
                    } else {
                        vis
                    };
                    let lbl = format!("Bookmark {}: {}", idx + 1, bm.chapter_title);
                    let val = format!("{} — {}", bm.book_title, bm.excerpt);
                    tree.list_item_in(
                        NODE_BOOKMARK_JUMP_BASE + idx as u32,
                        NODE_LIST_SIDEBAR,
                        jump_vis,
                        &lbl,
                        &val,
                        state.focus == FocusZone::SidebarList && state.sidebar_cursor == idx,
                    );
                    if del_vis.width() >= 6 && del_vis.height() >= 6 {
                        let del_lbl = format!("Delete Bookmark {}", idx + 1);
                        tree.push_child(
                            NODE_BOOKMARK_DEL_BASE + idx as u32,
                            NODE_LIST_SIDEBAR,
                            Role::Button,
                            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                            del_vis,
                            &del_lbl,
                            "",
                        );
                    }
                }
            }
            SidebarTab::Library => {
                tree.button(NODE_BTN_PICK_FILE, l.lib_pick_btn, "Open File", true, false);
                tree.button(NODE_BTN_SCAN_HOME, l.lib_scan_btn, "Scan Home Files", true, false);
                let list_val = format!(
                    "{} books, {} local files",
                    state.books.len(),
                    state.local_files.len()
                );
                tree.push(
                    NODE_LIST_SIDEBAR,
                    Role::ScrollArea,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
                    l.lib_list,
                    "Library Books",
                    &list_val,
                );

                let clip = l.lib_list;
                for (idx, bk) in state.books.iter().enumerate().take(MAX_LIST_BAND) {
                    let row = l.library_book_row_rect(idx, state.sidebar_scroll);
                    let vis = row.intersect(clip);
                    if vis.width() <= 0 || vis.height() <= 0 {
                        continue;
                    }
                    let lbl = format!("Book {}: {}", idx + 1, bk.title);
                    let val = format!(
                        "{} • {} ch • {}%",
                        bk.author,
                        bk.chapters.len(),
                        state.progress_pct_for_book(idx)
                    );
                    tree.list_item_in(
                        NODE_LIB_BOOK_BASE + idx as u32,
                        NODE_LIST_SIDEBAR,
                        vis,
                        &lbl,
                        &val,
                        idx == state.active_book,
                    );
                }

                for (idx, f) in state.local_files.iter().enumerate().take(MAX_LIST_BAND) {
                    let row =
                        l.library_file_row_rect(state.books.len(), idx, state.sidebar_scroll);
                    let vis = row.intersect(clip);
                    if vis.width() <= 0 || vis.height() <= 0 {
                        continue;
                    }
                    let lbl = format!("File {}: {}", idx + 1, f.name);
                    let val = format!("{} • {}", f.format.badge(), f.path);
                    tree.list_item_in(
                        NODE_LIB_FILE_BASE + idx as u32,
                        NODE_LIST_SIDEBAR,
                        vis,
                        &lbl,
                        &val,
                        false,
                    );
                }
            }
        }
    }

    tree
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
        Some(!cur)
    } else if a.eq_ignore_ascii_case("on") || a.eq_ignore_ascii_case("true") || a == "1" {
        Some(true)
    } else if a.eq_ignore_ascii_case("off") || a.eq_ignore_ascii_case("false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

fn scroll_reading_arg(state: &mut ReaderState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if s.eq_ignore_ascii_case("down") {
        state.scroll_by(54);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("up") {
        state.scroll_by(-54);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("next") {
        state.page_down();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("prev") {
        state.page_up();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("min") {
        state.scroll_y = 0;
        state.save_current_position();
        state.status_msg = String::from("Top of chapter");
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("max") {
        state.scroll_y = state.max_scroll();
        state.save_current_position();
        state.status_msg = String::from("End of chapter");
        return SemanticOutcome::Ok;
    }
    let max_s = state.max_scroll();
    if let Some(next_y) = parse_adjust_delta(s, state.scroll_y, 54, 0, max_s) {
        state.scroll_y = next_y;
        state.save_current_position();
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn scroll_sidebar_arg(state: &mut ReaderState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.max_sidebar_scroll();
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("page_down") {
        state.scroll_sidebar_by(54);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("page_up") {
        state.scroll_sidebar_by(-54);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("min") {
        state.sidebar_scroll = 0;
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("max") {
        state.sidebar_scroll = max_s;
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, state.sidebar_scroll, 54, 0, max_s) {
        state.sidebar_scroll = next;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn adjust_font_arg(state: &mut ReaderState, arg: &str) -> SemanticOutcome {
    let s = arg.trim().trim_end_matches("px").trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("inc") || s == "+" {
        state.increase_font();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("dec") || s == "-" {
        state.decrease_font();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("min") {
        state.set_font_idx(0);
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("max") {
        state.set_font_idx(FONT_SIZES.len() - 1);
        return SemanticOutcome::Ok;
    }
    // Accept exact pixel sizes ("12", "14", "16", "20", "=16")
    let stripped = s.strip_prefix('=').unwrap_or(s).trim();
    if let Ok(px) = stripped.parse::<u16>() {
        if let Some(idx) = FONT_SIZES.iter().position(|&sz| sz == px) {
            state.set_font_idx(idx);
            return SemanticOutcome::Ok;
        }
    }
    // Or index delta ("+1", "-1", "=2", "0".."3")
    if let Some(next) =
        parse_adjust_delta(s, state.font_idx as i32, 1, 0, (FONT_SIZES.len() - 1) as i32)
    {
        state.set_font_idx(next as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn adjust_scrollbar_arg(state: &mut ReaderState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if let Some(pct_str) = s.strip_suffix('%') {
        let cur_pct = if state.max_scroll() <= 0 {
            0
        } else {
            ((state.scroll_y.max(0) as i64 * 100) / state.max_scroll() as i64) as i32
        };
        if let Some(next_pct) = parse_adjust_delta(pct_str.trim(), cur_pct, 10, 0, 100) {
            state.set_scroll_pct(next_pct);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    scroll_reading_arg(state, s)
}

fn exec_app_command(state: &mut ReaderState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let mut out = String::from("Cmds: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(c.verb);
        }
        state.status_msg = out;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let s = schema_json(state);
        state.status_msg = format!(
            "Schema v3: {} cmds, {}B (<=8KiB)",
            COMMANDS.len(),
            s.len()
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let book = state.current_book();
        let (cur_pg, tot_pg) = state.page_numbers();
        state.status_msg = format!(
            "{} | Ch {}/{} | Pg {}/{} | {} | {}px | {}%",
            book.title,
            state.chapter_idx + 1,
            book.chapters.len(),
            cur_pg,
            tot_pg,
            state.theme.name(),
            state.font_px(),
            state.book_progress_pct()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "book.open") {
        let target = parse_kv_arg(args, "book")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args)
            .trim();
        if target.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(idx) = target.parse::<usize>() {
            if idx < state.books.len() {
                state.open_book_index(idx);
                state.set_tab(SidebarTab::Chapters);
                state.focus = FocusZone::ReadingPane;
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        let lower = target.to_ascii_lowercase();
        if let Some(idx) = state
            .books
            .iter()
            .position(|b| b.title.to_ascii_lowercase().contains(&lower) || b.id.eq_ignore_ascii_case(target))
        {
            state.open_book_index(idx);
            state.set_tab(SidebarTab::Chapters);
            state.focus = FocusZone::ReadingPane;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "file.open") {
        let path = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if path.is_empty() || !path.starts_with('/') {
            return SemanticOutcome::Unsupported;
        }
        state.pending_os_action = Some(PendingOsAction::OpenLocalFile(String::from(path)));
        state.status_msg = format!("Opening {path}...");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "file.pick") {
        state.pending_os_action = Some(PendingOsAction::PickFile);
        state.status_msg = String::from("Opening file picker...");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "file.scan") {
        state.pending_os_action = Some(PendingOsAction::ScanLocalFiles);
        state.status_msg = String::from("Scanning /home for local books...");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "chapter") {
        let val = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let count = state.current_book().chapters.len().max(1);
        if val.eq_ignore_ascii_case("next") {
            let _ = state.next_chapter();
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("prev") {
            let _ = state.prev_chapter();
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("first") {
            state.select_chapter(0);
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("last") {
            state.select_chapter(count - 1);
            return SemanticOutcome::Ok;
        }
        let cur1 = state.chapter_idx as i32 + 1;
        if let Some(next1) = parse_adjust_delta(val, cur1, 1, 1, count as i32) {
            state.select_chapter((next1 - 1) as usize);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "page") {
        let val = args.trim();
        if val.eq_ignore_ascii_case("next") || val.eq_ignore_ascii_case("down") {
            state.page_down();
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("prev") || val.eq_ignore_ascii_case("up") {
            state.page_up();
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("top") {
            state.scroll_y = 0;
            state.save_current_position();
            state.status_msg = String::from("Top of chapter");
            return SemanticOutcome::Ok;
        }
        if val.eq_ignore_ascii_case("bottom") {
            state.scroll_y = state.max_scroll();
            state.save_current_position();
            state.status_msg = String::from("End of chapter");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "scroll") {
        let val = parse_kv_arg(args, "dir")
            .or_else(|| parse_kv_arg(args, "y"))
            .unwrap_or(args);
        return scroll_reading_arg(state, val);
    }
    if verb_eq(verb, "theme") {
        match args.trim().to_ascii_lowercase().as_str() {
            "dark" => state.set_theme(ReadingTheme::Dark),
            "sepia" => state.set_theme(ReadingTheme::Sepia),
            "light" => state.set_theme(ReadingTheme::Light),
            "next" | "cycle" => state.cycle_theme(),
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "font") {
        let val = parse_kv_arg(args, "size").unwrap_or(args);
        return adjust_font_arg(state, val);
    }
    if verb_eq(verb, "sidebar") {
        let Some(want) = parse_bool_toggle(args, state.sidebar_open) else {
            return SemanticOutcome::Unsupported;
        };
        if state.sidebar_open != want {
            state.toggle_sidebar();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "tab") {
        match args.trim().to_ascii_lowercase().as_str() {
            "chapters" | "toc" | "1" => state.set_tab(SidebarTab::Chapters),
            "bookmarks" | "2" => state.set_tab(SidebarTab::Bookmarks),
            "library" | "books" | "3" => {
                state.set_tab(SidebarTab::Library);
                state.pending_os_action = Some(PendingOsAction::ScanLocalFiles);
            }
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "sidebar.scroll") {
        return scroll_sidebar_arg(state, args);
    }
    if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or(args)
            .trim();
        if q.is_empty() || q.eq_ignore_ascii_case("clear") {
            state.set_search_query(String::new());
        } else {
            let clean = sanitize_utf8(q, 48);
            state.set_tab(SidebarTab::Chapters);
            state.focus = FocusZone::SearchBox;
            state.set_search_query(clean);
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "search.next") {
        state.search_next();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "search.prev") {
        state.search_prev();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bookmark.toggle") {
        state.toggle_bookmark();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bookmark.add") {
        state.add_bookmark_here();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bookmark.jump") {
        let idx_s = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = idx_s.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.jump_to_bookmark(idx) {
            state.focus = FocusZone::ReadingPane;
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "bookmark.delete") {
        let idx_s = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = idx_s.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.bookmarks.len() {
            return SemanticOutcome::Unsupported;
        }
        state.delete_bookmark(idx);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "focus") {
        match args.trim().to_ascii_lowercase().as_str() {
            "reading" | "pane" | "page" => {
                state.focus = FocusZone::ReadingPane;
                state.status_msg = String::from("Focus: Reading pane");
            }
            "search" => {
                state.set_tab(SidebarTab::Chapters);
                state.focus = FocusZone::SearchBox;
                state.status_msg = String::from("Focus: Search in book");
            }
            "sidebar" | "list" => {
                state.sidebar_open = true;
                state.focus = FocusZone::SidebarList;
                state.clamp_sidebar_cursor();
                state.status_msg = String::from("Focus: Sidebar list");
            }
            "next" => state.cycle_focus(false),
            "prev" => state.cycle_focus(true),
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        state.save_current_position();
        state.dirty_persist = true;
        state.status_msg = String::from("Reading progress & bookmarks saved");
        return SemanticOutcome::Ok;
    }

    state
        .sem_log
        .log_error(0, NID_APP_CTL, "cmd.unknown", verb, raw);
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants)
/// directly onto `ReaderState`. Pure & host-testable; OS file/scan requests are recorded in
/// `state.pending_os_action` for the bare-metal event loop to execute safely after replying.
pub fn handle_semantic_act(
    state: &mut ReaderState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(state, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_CHAPTERS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_tab(SidebarTab::Chapters);
                state.focus = FocusZone::SidebarList;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_BOOKMARKS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_tab(SidebarTab::Bookmarks);
                state.focus = FocusZone::SidebarList;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_LIBRARY => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.set_tab(SidebarTab::Library);
                state.focus = FocusZone::SidebarList;
                state.pending_os_action = Some(PendingOsAction::ScanLocalFiles);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_TOGGLE_SIDEBAR => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_sidebar();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_THEME_LIGHT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_theme(ReadingTheme::Light);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_THEME_SEPIA => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_theme(ReadingTheme::Sepia);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_THEME_DARK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_theme(ReadingTheme::Dark);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FONT_DOWN => match action {
            SemanticAction::Invoke => {
                state.decrease_font();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_FONT_UP => match action {
            SemanticAction::Invoke => {
                state.increase_font();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_INFO_FONT_SIZE => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                adjust_font_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_BOOKMARK_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_bookmark();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_OPEN_LIBRARY => match action {
            SemanticAction::Invoke => {
                state.set_tab(SidebarTab::Library);
                state.focus = FocusZone::SidebarList;
                state.pending_os_action = Some(PendingOsAction::ScanLocalFiles);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_PREV_CHAPTER => match action {
            SemanticAction::Invoke => {
                let _ = state.prev_chapter();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_PREV_PAGE => match action {
            SemanticAction::Invoke => {
                state.page_up();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_NEXT_PAGE => match action {
            SemanticAction::Invoke => {
                state.page_down();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_NEXT_CHAPTER => match action {
            SemanticAction::Invoke => {
                let _ = state.next_chapter();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SEARCH_PREV => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_prev();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SEARCH_NEXT => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_next();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_ADD_BOOKMARK => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Bookmarks) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.add_bookmark_here();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_PICK_FILE => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Library) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.pending_os_action = Some(PendingOsAction::PickFile);
                    state.status_msg = String::from("Opening file picker...");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SCAN_HOME => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Library) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.pending_os_action = Some(PendingOsAction::ScanLocalFiles);
                    state.status_msg = String::from("Scanning /home for local books...");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_INPUT_SEARCH => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::SetValue(text) => {
                    let clean = sanitize_utf8(text, 48);
                    state.focus = FocusZone::SearchBox;
                    state.set_search_query(clean);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.focus = FocusZone::SearchBox;
                    state.status_msg = String::from("Search focused — enter text to search");
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    state.focus = FocusZone::SearchBox;
                    if !state.search_hits.is_empty() {
                        state.search_next();
                    } else {
                        state.status_msg = String::from("Search focused — enter text to search");
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_DOCUMENT_PAGE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusZone::ReadingPane;
                state.status_msg = String::from("Focus: Reading pane");
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                scroll_reading_arg(state, arg)
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(state, cmd)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SCROLLBAR => match action {
            SemanticAction::Adjust(arg)
            | SemanticAction::SetValue(arg)
            | SemanticAction::Scroll(arg) => adjust_scrollbar_arg(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_LIST_SIDEBAR => {
            if !state.sidebar_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusZone::SidebarList;
                    state.clamp_sidebar_cursor();
                    state.status_msg = String::from("Focus: Sidebar list");
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    scroll_sidebar_arg(state, arg)
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_INFO_BOOK
        | NODE_INFO_PAGE
        | NODE_INFO_PROGRESS
        | NODE_INFO_STATUS
        | NODE_INFO_CHAPTER => SemanticOutcome::Unsupported,

        // Chapter items (80..=119 or 1040..=1255)
        id if (NODE_CHAPTER_BASE..NODE_CHAPTER_BASE + 40).contains(&id)
            || (NODE_CHAPTER_OVERFLOW_BASE + 40..NODE_CHAPTER_OVERFLOW_BASE + 256).contains(&id) =>
        {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters) {
                return SemanticOutcome::NotFound;
            }
            let idx = if id >= NODE_CHAPTER_OVERFLOW_BASE {
                (id - NODE_CHAPTER_OVERFLOW_BASE) as usize
            } else {
                (id - NODE_CHAPTER_BASE) as usize
            };
            if idx >= state.current_book().chapters.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.select_chapter(idx);
                    state.focus = FocusZone::ReadingPane;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.focus = FocusZone::SidebarList;
                    state.sidebar_cursor = idx;
                    state.ensure_sidebar_cursor_visible();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Bookmark jump items (200..299)
        id if (NODE_BOOKMARK_JUMP_BASE..NODE_BOOKMARK_JUMP_BASE + MAX_LIST_BAND as u32)
            .contains(&id) =>
        {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Bookmarks) {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NODE_BOOKMARK_JUMP_BASE) as usize;
            if idx >= state.bookmarks.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let _ = state.jump_to_bookmark(idx);
                    state.focus = FocusZone::ReadingPane;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.focus = FocusZone::SidebarList;
                    state.sidebar_cursor = idx;
                    state.ensure_sidebar_cursor_visible();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Bookmark delete buttons (300..399)
        id if (NODE_BOOKMARK_DEL_BASE..NODE_BOOKMARK_DEL_BASE + MAX_LIST_BAND as u32)
            .contains(&id) =>
        {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Bookmarks) {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NODE_BOOKMARK_DEL_BASE) as usize;
            if idx >= state.bookmarks.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    state.delete_bookmark(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Library shelf book items (400..499)
        id if (NODE_LIB_BOOK_BASE..NODE_LIB_BOOK_BASE + MAX_LIST_BAND as u32).contains(&id) => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Library) {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NODE_LIB_BOOK_BASE) as usize;
            if idx >= state.books.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.open_book_index(idx);
                    state.set_tab(SidebarTab::Chapters);
                    state.focus = FocusZone::ReadingPane;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.focus = FocusZone::SidebarList;
                    state.sidebar_cursor = idx;
                    state.ensure_sidebar_cursor_visible();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Library local file items (500..599)
        id if (NODE_LIB_FILE_BASE..NODE_LIB_FILE_BASE + MAX_LIST_BAND as u32).contains(&id) => {
            if !(state.sidebar_open && state.sidebar_tab == SidebarTab::Library) {
                return SemanticOutcome::NotFound;
            }
            let idx = (id - NODE_LIB_FILE_BASE) as usize;
            let Some(file) = state.local_files.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            let path = file.path.clone();
            let name = file.name.clone();
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.pending_os_action = Some(PendingOsAction::OpenLocalFile(path));
                    state.status_msg = format!("Opening {name}...");
                    state.focus = FocusZone::ReadingPane;
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => {
                    state.focus = FocusZone::SidebarList;
                    state.sidebar_cursor = state.books.len() + idx;
                    state.ensure_sidebar_cursor_visible();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{estimate_text_width, LocalFileEntry, WIN_H, WIN_W};
    use crate::epub::BookFormat;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, CAP_ADJUST,
        CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE,
        ST_SELECTED,
    };

    fn unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive label '{}' (node {})",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_focus_modes() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);

        // 1. Default Chapters view
        let t_chapters = build_semantic_tree(&st);
        t_chapters.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        unique_interactive_labels(&t_chapters);
        assert!(t_chapters.len() >= 25);
        assert_eq!(t_chapters.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(t_chapters.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
        assert_eq!(t_chapters.find(NODE_INFO_FONT_SIZE).unwrap().role, Role::Slider);
        assert_eq!(t_chapters.find(NODE_SCROLLBAR).unwrap().role, Role::Slider);
        assert_eq!(t_chapters.find(NODE_LIST_SIDEBAR).unwrap().role, Role::ScrollArea);
        assert_ne!(t_chapters.find(NODE_LIST_SIDEBAR).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            t_chapters.find(chapter_node_id(0)).unwrap().parent_id,
            NODE_LIST_SIDEBAR
        );
        assert!(t_chapters.find(NODE_DOCUMENT_PAGE).unwrap().value.contains("Why Small Tools Endure"));
        assert_eq!(t_chapters.find(NODE_INFO_FONT_SIZE).unwrap().value, "14px");
        assert!(t_chapters.find(NODE_INFO_BOOK).unwrap().value.contains("The Art of Systems Craft"));
        assert!(t_chapters.find(NODE_INFO_STATUS).unwrap().value.contains("starter books"));
        assert_ne!(t_chapters.find(NODE_BTN_TOGGLE_SIDEBAR).unwrap().states & ST_CHECKED, 0);
        assert_ne!(t_chapters.find(NODE_BTN_THEME_DARK).unwrap().states & ST_SELECTED, 0);

        // 2. Bookmarks tab
        st.set_tab(SidebarTab::Bookmarks);
        let t_bm = build_semantic_tree(&st);
        t_bm.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        unique_interactive_labels(&t_bm);
        assert!(t_bm.find(NODE_BTN_ADD_BOOKMARK).is_some());
        assert_eq!(t_bm.find(NODE_BOOKMARK_JUMP_BASE).unwrap().parent_id, NODE_LIST_SIDEBAR);
        assert_eq!(t_bm.find(NODE_BOOKMARK_DEL_BASE).unwrap().parent_id, NODE_LIST_SIDEBAR);

        // 3. Library tab (with local files too)
        st.local_files.push(LocalFileEntry {
            path: String::from("/home/notes.md"),
            name: String::from("notes.md"),
            size: 2048,
            format: BookFormat::Markdown,
        });
        st.set_tab(SidebarTab::Library);
        let t_lib = build_semantic_tree(&st);
        t_lib.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        unique_interactive_labels(&t_lib);
        assert!(t_lib.find(NODE_BTN_PICK_FILE).is_some());
        assert_eq!(t_lib.find(NODE_LIB_BOOK_BASE).unwrap().parent_id, NODE_LIST_SIDEBAR);
        assert_eq!(t_lib.find(NODE_LIB_FILE_BASE).unwrap().parent_id, NODE_LIST_SIDEBAR);

        // 4. Focus reading mode (sidebar collapsed)
        st.toggle_sidebar();
        let t_focus = build_semantic_tree(&st);
        t_focus.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        unique_interactive_labels(&t_focus);
        assert_eq!(t_focus.find(NODE_BTN_TOGGLE_SIDEBAR).unwrap().states & ST_CHECKED, 0);
        assert!(t_focus.find(NODE_INPUT_SEARCH).is_none());
        assert!(t_focus.find(NODE_INFO_BOOK).is_some());
    }

    #[test]
    fn semantic_act_handles_invoke_toggle_select_set_value_focus_and_unknown() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);

        // Invoke: theme switch & font up & next chapter
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_THEME_SEPIA, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, ReadingTheme::Sepia);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_FONT_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.font_px(), 16);

        // Toggle: bookmark current page on and off, and toggle sidebar
        let bm_before = st.bookmarks.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_BOOKMARK_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.bookmarks.len(), bm_before + 1);
        let tree_bm = build_semantic_tree(&st);
        assert_ne!(tree_bm.find(NODE_BTN_BOOKMARK_TOGGLE).unwrap().states & ST_CHECKED, 0);

        // SetValue: in-book search immediately finds & jumps to match
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_SEARCH,
                SemanticAction::SetValue("typography")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search_query, "typography");
        assert!(!st.search_hits.is_empty());
        assert!(st.search_focused());
        let tree_search = build_semantic_tree(&st);
        assert_eq!(tree_search.find(NODE_INPUT_SEARCH).unwrap().value, "typography");
        assert_ne!(tree_search.find(NODE_INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);

        // Focus: return focus to reading pane
        assert_eq!(
            handle_semantic_act(&mut st, NODE_DOCUMENT_PAGE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusZone::ReadingPane);

        // Select: select chapter 2 via list item, then switch to Library tab & open book 1
        assert_eq!(
            handle_semantic_act(&mut st, chapter_node_id(1), SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.chapter_idx, 1);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_LIBRARY, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_tab, SidebarTab::Library);
        assert_eq!(st.pending_os_action, Some(PendingOsAction::ScanLocalFiles));

        assert_eq!(
            handle_semantic_act(&mut st, NODE_LIB_BOOK_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_book, 1);
        assert_eq!(st.sidebar_tab, SidebarTab::Chapters);

        // Unsupported action on a readout node & unknown node ID 999999
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INFO_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Non-canonical overflow chapter ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHAPTER_OVERFLOW_BASE, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Tab-scoped nodes return NotFound when another tab is active
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ADD_BOOKMARK, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_bookmark_delete_and_paging_and_fingerprint_change() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        let fp0 = build_semantic_tree(&st).fingerprint();

        // Next page changes semantic tree fingerprint
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_NEXT_PAGE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let fp1 = build_semantic_tree(&st).fingerprint();
        assert_ne!(fp0, fp1);

        // Switch to Bookmarks tab and delete bookmark 0
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_BOOKMARKS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let before = st.bookmarks.len();
        assert!(before >= 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BOOKMARK_DEL_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.bookmarks.len(), before - 1);

        let tree_after = build_semantic_tree(&st);
        tree_after.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn keyboard_focus_cycle_and_same_chapter_search_scroll() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);

        // Tab cycles ReadingPane -> SearchBox -> SidebarList -> ReadingPane
        assert_eq!(st.focus, FocusZone::ReadingPane);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusZone::SearchBox);
        st.cycle_focus(false);
        assert_eq!(st.focus, FocusZone::SidebarList);
        st.move_sidebar_cursor(2);
        assert_eq!(st.sidebar_cursor, 2);
        st.activate_sidebar_cursor();
        assert_eq!(st.chapter_idx, 2);
        assert_eq!(st.focus, FocusZone::ReadingPane);

        // Same-chapter search scrolls to the matched block even when chapter does not change
        st.select_chapter(0);
        st.rebuild_layout(estimate_text_width);
        st.set_search_query(String::from("cadence"));
        assert_eq!(st.chapter_idx, 0);
        assert!(st.highlight_block.is_some());
        assert!(st.scroll_y > 0 || st.max_scroll() == 0);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);

        // NID_APP_CTL Command + SetValue fallback across features
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("book.open") && st.status_msg.contains("bookmark.toggle"));

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("status")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("The Art of Systems Craft"));

        // Font slider Adjust & SetValue
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INFO_FONT_SIZE, SemanticAction::Adjust("+1")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.font_px(), 16);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INFO_FONT_SIZE, SemanticAction::SetValue("20px")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.font_px(), 20);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INFO_FONT_SIZE, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.font_px(), 12);
        st.rebuild_layout(estimate_text_width);

        // Document & Scrollbar Scroll + Adjust
        assert_eq!(
            handle_semantic_act(&mut st, NODE_DOCUMENT_PAGE, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(st.scroll_y > 0 || st.max_scroll() == 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SCROLLBAR, SemanticAction::Adjust("50%")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_DOCUMENT_PAGE, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scroll_y, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_LIST_SIDEBAR, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_LIST_SIDEBAR, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_scroll, 0);

        // Full command suite via NID_APP_CTL & NODE_DOCUMENT_PAGE
        for cmd in [
            "theme sepia",
            "theme light",
            "theme next",
            "font 16",
            "chapter 2",
            "chapter next",
            "chapter prev",
            "chapter first",
            "page next",
            "page prev",
            "page bottom",
            "page top",
            "scroll down",
            "scroll top",
            "sidebar off",
            "sidebar on",
            "tab bookmarks",
            "tab library",
            "tab chapters",
            "sidebar.scroll down",
            "sidebar.scroll top",
            "search typography",
            "search.next",
            "search.prev",
            "search clear",
            "bookmark.add",
            "bookmark.jump 0",
            "bookmark.toggle",
            "bookmark.add",
            "bookmark.delete 0",
            "focus search",
            "focus sidebar",
            "focus reading",
            "focus next",
            "focus prev",
            "book.open 1",
            "file.scan",
            "file.pick",
            "file.open /home/demo.epub",
            "save",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
            if st.layout_dirty {
                st.rebuild_layout(estimate_text_width);
            }
        }
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_DOCUMENT_PAGE,
                SemanticAction::Command("theme sepia")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, ReadingTheme::Sepia);

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "theme neon",
            "tab unknown",
            "book.open 999",
            "file.open relative.epub",
            "bookmark.delete 999",
            "focus nowhere",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree.find(NODE_INFO_FONT_SIZE).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(NODE_SCROLLBAR).unwrap().states & CAP_ADJUST, 0);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        assert!(!st.sem_log.is_empty(), "startup should log app.start");
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&st);
        let mut log = core::mem::replace(&mut st.sem_log, SemanticLogger::new("bookread"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            33,
            Some(SemanticAction::SetValue("theme sepia")),
            &mut log,
            1200,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.theme, ReadingTheme::Sepia);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().verb, "command");
        assert_eq!(log.last().unwrap().target, "BookRead Control");

        assert_logger_bounded_and_redacted(&mut log);
        st.sem_log = log;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let mut st = ReaderState::new();
        st.rebuild_layout(estimate_text_width);
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"bookread\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "bookread/semantic.schema.json must match schema_json(&default_state)"
        );
    }
}
