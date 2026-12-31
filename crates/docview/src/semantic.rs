//! Cross-target OS-Native Semantic Control v3 tree builder, declarative command catalog,
//! schema generator, and `OP_SEMANTIC_ACT` dispatcher for DocView Reader.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_INVOKE, CAP_TOGGLE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    now_ms, PendingIo, ReaderEngine, SidebarTab, StatusKind, DEFAULT_EXPORT_PATH,
    DEFAULT_PRINT_PATH, SIDEBAR_VISIBLE_ROWS, ZOOM_LEVELS,
};

/// Stable, non-zero semantic node IDs for DocView Reader.
/// (`NID_APP_CTL = 1` is reserved by `app_semantic`.)
pub mod ids {
    // Top toolbar controls (10..29)
    pub const BTN_TOGGLE_OUTLINE: u32 = 10;
    pub const BTN_PREV_PAGE: u32 = 11;
    pub const INFO_PAGE: u32 = 12;
    pub const BTN_NEXT_PAGE: u32 = 13;
    pub const BTN_ZOOM_OUT: u32 = 14;
    pub const INFO_ZOOM: u32 = 15;
    pub const BTN_ZOOM_IN: u32 = 16;
    pub const BTN_BOOKMARK: u32 = 17;
    pub const CHK_PAPER_THEME: u32 = 18;
    pub const INPUT_SEARCH: u32 = 19;
    pub const INFO_SEARCH_COUNT: u32 = 20;
    pub const BTN_NEXT_HIT: u32 = 21;

    // Left sidebar tabs & items (30..59)
    pub const TAB_OUTLINE: u32 = 30;
    pub const TAB_FILES: u32 = 31;
    pub const TAB_BOOKMARKS: u32 = 32;
    pub const BTN_REFRESH_FILES: u32 = 33;
    pub const SIDEBAR_LIST: u32 = 34;
    pub const BTN_SB_UP: u32 = 35;
    pub const BTN_SB_DN: u32 = 36;
    pub const SIDEBAR_ITEM_BASE: u32 = 40; // 40..49 (children of SIDEBAR_LIST)

    // Main document canvas & status bar (70..79)
    pub const DOC_PAGE_PREVIEW: u32 = 70;
    pub const INFO_STATUS: u32 = 71;
}

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "page",
        args: "<1..N|next|prev|first|last|+N|-N>",
        summary: "Navigate document pages",
    },
    CommandSpec {
        verb: "zoom",
        args: "<75|90|100|115|130|150|in|out|reset|+N|-N>",
        summary: "Adjust or reset document zoom level",
    },
    CommandSpec {
        verb: "search",
        args: "[QUERY]",
        summary: "Search document text (empty clears search)",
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
        verb: "outline",
        args: "<open|close|toggle|1..N>",
        summary: "Toggle outline sidebar or jump to heading",
    },
    CommandSpec {
        verb: "sidebar",
        args: "<outline|files|bookmarks|open|close|toggle>",
        summary: "Switch sidebar tab or toggle visibility",
    },
    CommandSpec {
        verb: "sidebar.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll active sidebar list",
    },
    CommandSpec {
        verb: "bookmark",
        args: "<toggle|add|remove|goto 1..N>",
        summary: "Manage or jump to page bookmarks",
    },
    CommandSpec {
        verb: "theme",
        args: "<paper|dark|toggle>",
        summary: "Switch Paper Light or Dark Slate theme",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Rescan /home directories for documents",
    },
    CommandSpec {
        verb: "open",
        args: "<welcome|1..N|path=<PATH>>",
        summary: "Open built-in guide, listed file, or VFS path",
    },
    CommandSpec {
        verb: "load_text",
        args: "title=<TITLE> text=<TEXT>",
        summary: "Load inline text or Markdown document",
    },
    CommandSpec {
        verb: "print",
        args: "[page=<1..N|all>] [path=<PATH>]",
        summary: "Format and spool document for printing",
    },
    CommandSpec {
        verb: "export",
        args: "[page=<cur|all>] [path=<PATH>]",
        summary: "Export extracted document text to file",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|pageup|pagedown|top|bottom|+N|-N|=N>",
        summary: "Scroll active document page viewport",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available DocView commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full document, page, zoom, and search status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DocView Reader.
pub fn schema_json(eng: &ReaderEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("docview", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain entries captured in a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `ReaderEngine.sem_log`).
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

/// Build the complete, bounded window-local Semantic Control v3 tree matching exact painted rects.
pub fn build_semantic_tree(eng: &ReaderEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = eng.layout();

    // --- 0. Root Command/Action Controller (`NID_APP_CTL = 1`) ---
    let ctl_summary = eng.status_summary();
    tree.app_control(lay.app_control, "DocView Control", &ctl_summary);

    // --- Top Toolbar ---
    let mut st_out = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if eng.sidebar_open {
        st_out |= ST_SELECTED;
    }
    tree.push(
        ids::BTN_TOGGLE_OUTLINE,
        Role::Button,
        st_out,
        lay.btn_outline,
        "Toggle Outline Sidebar",
        "",
    );
    tree.button(
        ids::BTN_PREV_PAGE,
        lay.btn_prev,
        "Previous Page",
        eng.current_page > 0,
        false,
    );
    let page_val = format!("{} / {}", eng.current_page + 1, eng.page_count());
    tree.slider(
        ids::INFO_PAGE,
        lay.page_badge,
        "Page",
        &page_val,
        eng.page_count() > 1,
        false,
    );
    tree.button(
        ids::BTN_NEXT_PAGE,
        lay.btn_next,
        "Next Page",
        eng.current_page + 1 < eng.page_count(),
        false,
    );

    tree.button(
        ids::BTN_ZOOM_OUT,
        lay.btn_zoom_out,
        "Zoom Out",
        eng.zoom_idx > 0,
        false,
    );
    let zoom_val = format!("{}%", eng.zoom_pct());
    tree.slider(
        ids::INFO_ZOOM,
        lay.zoom_badge,
        "Zoom",
        &zoom_val,
        true,
        false,
    );
    tree.button(
        ids::BTN_ZOOM_IN,
        lay.btn_zoom_in,
        "Zoom In",
        eng.zoom_idx + 1 < ZOOM_LEVELS.len(),
        false,
    );

    let is_bm = eng.is_current_page_bookmarked();
    let mut st_bm = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if is_bm {
        st_bm |= ST_SELECTED;
    }
    tree.push(
        ids::BTN_BOOKMARK,
        Role::Button,
        st_bm,
        lay.btn_bookmark,
        if is_bm { "Remove Bookmark" } else { "Bookmark Page" },
        "",
    );
    tree.checkbox(
        ids::CHK_PAPER_THEME,
        lay.btn_theme,
        "Paper Light Theme",
        eng.paper_theme,
        true,
    );

    tree.textbox(
        ids::INPUT_SEARCH,
        lay.search_input,
        "Search Document",
        &eng.search_query,
        eng.search_focused,
    );
    let search_val = eng.search_counter_text();
    tree.label_val(
        ids::INFO_SEARCH_COUNT,
        lay.search_badge,
        "Search Matches",
        &search_val,
    );
    tree.button(
        ids::BTN_NEXT_HIT,
        lay.btn_next_hit,
        "Next Search Match",
        !eng.search_hits.is_empty(),
        false,
    );

    // --- Left Sidebar (when open) ---
    if eng.sidebar_open {
        tree.tab(
            ids::TAB_OUTLINE,
            lay.tab_outline,
            "Outline",
            eng.sidebar_tab == SidebarTab::Outline,
            false,
        );
        tree.tab(
            ids::TAB_FILES,
            lay.tab_files,
            "Files",
            eng.sidebar_tab == SidebarTab::Files,
            false,
        );
        tree.tab(
            ids::TAB_BOOKMARKS,
            lay.tab_bookmarks,
            "Bookmarks",
            eng.sidebar_tab == SidebarTab::Bookmarks,
            false,
        );

        if eng.sidebar_tab == SidebarTab::Files {
            tree.button(
                ids::BTN_REFRESH_FILES,
                lay.btn_refresh_files,
                "Refresh /home Files",
                true,
                false,
            );
        }

        let total_items = eng.sidebar_item_count();
        let (list_label, list_val) = match eng.sidebar_tab {
            SidebarTab::Outline => ("Document Outline", format!("{} headings", total_items)),
            SidebarTab::Files => ("/home Documents", format!("{} files", total_items)),
            SidebarTab::Bookmarks => ("Page Bookmarks", format!("{} bookmarks", total_items)),
        };
        tree.scrollarea(ids::SIDEBAR_LIST, lay.sidebar_list, list_label, &list_val);

        for vis in 0..SIDEBAR_VISIBLE_ROWS {
            let abs = eng.sidebar_scroll + vis;
            let row_rect = lay.sidebar_row(vis);
            let node_id = ids::SIDEBAR_ITEM_BASE + (vis as u32);
            match eng.sidebar_tab {
                SidebarTab::Outline => {
                    if let Some(item) = eng.doc.outline.get(abs) {
                        let val = format!("Page {}", item.page_index + 1);
                        let selected = item.page_index == eng.current_page;
                        tree.list_item_in(
                            node_id,
                            ids::SIDEBAR_LIST,
                            row_rect,
                            &item.title,
                            &val,
                            selected,
                        );
                    }
                }
                SidebarTab::Files => {
                    if let Some(f) = eng.files.get(abs) {
                        let val = format!("{} | {} B", f.format.short_label(), f.size);
                        let selected = f.path == eng.doc.meta.source_path;
                        tree.list_item_in(
                            node_id,
                            ids::SIDEBAR_LIST,
                            row_rect,
                            &f.name,
                            &val,
                            selected,
                        );
                    }
                }
                SidebarTab::Bookmarks => {
                    let bms = eng.current_doc_bookmarks();
                    if let Some(bm) = bms.get(abs) {
                        let val = format!("Page {}", bm.page_index + 1);
                        let selected = bm.page_index == eng.current_page;
                        tree.list_item_in(
                            node_id,
                            ids::SIDEBAR_LIST,
                            row_rect,
                            &bm.label,
                            &val,
                            selected,
                        );
                    }
                }
            }
        }

        let max_off = total_items.saturating_sub(SIDEBAR_VISIBLE_ROWS);
        tree.button(
            ids::BTN_SB_UP,
            lay.btn_sb_up,
            "Scroll Sidebar Up",
            eng.sidebar_scroll > 0,
            false,
        );
        tree.button(
            ids::BTN_SB_DN,
            lay.btn_sb_dn,
            "Scroll Sidebar Down",
            eng.sidebar_scroll < max_off,
            false,
        );
    }

    // --- Active Page Canvas (`Role::Document`, `CAP_SET_VALUE | CAP_SCROLL`) ---
    let doc_label = format!(
        "Page {} of {}: {}",
        eng.current_page + 1,
        eng.page_count(),
        eng.doc.meta.title
    );
    let doc_preview = eng.active_page_preview_text();
    tree.document(
        ids::DOC_PAGE_PREVIEW,
        lay.viewport,
        &doc_label,
        &doc_preview,
        !eng.search_focused,
    );

    // --- Status Bar ---
    let theme_lbl = if eng.paper_theme { "Paper Light" } else { "Dark" };
    let status_val = format!(
        "{} | {} | {} | {}",
        eng.doc.meta.format.short_label(),
        page_val,
        theme_lbl,
        eng.status_msg
    );
    tree.label_val(ids::INFO_STATUS, lay.status_bar, "Status", &status_val);

    tree
}

fn unescape_inline_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn apply_doc_scroll(eng: &mut ReaderEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    if verb_eq(s, "up") {
        eng.scroll_by(-48);
        return true;
    }
    if verb_eq(s, "down") {
        eng.scroll_by(48);
        return true;
    }
    if verb_eq(s, "pageup") || verb_eq(s, "page_up") || verb_eq(s, "pgup") {
        eng.scroll_by(-240);
        return true;
    }
    if verb_eq(s, "pagedown") || verb_eq(s, "page_down") || verb_eq(s, "pgdn") {
        eng.scroll_by(240);
        return true;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.scroll_to_y(0);
        return true;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        let max_y = eng.max_scroll_y();
        eng.scroll_to_y(max_y);
        return true;
    }
    let max_y = eng.max_scroll_y();
    if let Some(next_y) = parse_adjust_delta(s, eng.scroll_y, 48, 0, max_y) {
        eng.scroll_to_y(next_y);
        return true;
    }
    false
}

fn apply_sidebar_scroll(eng: &mut ReaderEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let max_off = eng
        .sidebar_item_count()
        .saturating_sub(SIDEBAR_VISIBLE_ROWS) as i32;
    if verb_eq(s, "up") {
        eng.scroll_sidebar(-3);
        return true;
    }
    if verb_eq(s, "down") {
        eng.scroll_sidebar(3);
        return true;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.sidebar_scroll = 0;
        return true;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.sidebar_scroll = max_off.max(0) as usize;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, eng.sidebar_scroll as i32, 3, 0, max_off) {
        eng.sidebar_scroll = next.max(0) as usize;
        return true;
    }
    false
}

fn apply_page_arg(eng: &mut ReaderEngine, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let total = eng.page_count();
    if verb_eq(s, "next") || verb_eq(s, "inc") {
        eng.next_page();
        return true;
    }
    if verb_eq(s, "prev") || verb_eq(s, "previous") || verb_eq(s, "dec") {
        eng.prev_page();
        return true;
    }
    if verb_eq(s, "first") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.goto_page(0);
        return true;
    }
    if verb_eq(s, "last") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.goto_page(total.saturating_sub(1));
        return true;
    }
    // Reject out-of-range bare positive integers (e.g. "999" on a 3-page doc).
    if s.bytes().all(|b| b.is_ascii_digit()) {
        let Ok(one_based) = s.parse::<usize>() else {
            return false;
        };
        if one_based == 0 || one_based > total {
            return false;
        }
        eng.goto_page(one_based - 1);
        return true;
    }
    let cur_1 = (eng.current_page + 1) as i32;
    if let Some(target_1) = parse_adjust_delta(s, cur_1, 1, 1, total as i32) {
        eng.goto_page((target_1 - 1).max(0) as usize);
        return true;
    }
    false
}

fn apply_zoom_arg(eng: &mut ReaderEngine, raw: &str) -> bool {
    let s = raw.trim().trim_end_matches('%').trim();
    if s.is_empty() {
        return false;
    }
    if verb_eq(s, "in") || verb_eq(s, "inc") {
        eng.zoom_in();
        return true;
    }
    if verb_eq(s, "out") || verb_eq(s, "dec") {
        eng.zoom_out();
        return true;
    }
    if verb_eq(s, "reset") {
        eng.zoom_reset();
        return true;
    }
    if verb_eq(s, "min") {
        eng.set_zoom_pct(ZOOM_LEVELS[0]);
        return true;
    }
    if verb_eq(s, "max") {
        eng.set_zoom_pct(ZOOM_LEVELS[ZOOM_LEVELS.len() - 1]);
        return true;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        let Ok(pct) = s.parse::<u16>() else {
            return false;
        };
        if !(50..=200).contains(&pct) {
            return false;
        }
        eng.set_zoom_pct(pct);
        return true;
    }
    let cur = eng.zoom_pct() as i32;
    let lo = ZOOM_LEVELS[0] as i32;
    let hi = ZOOM_LEVELS[ZOOM_LEVELS.len() - 1] as i32;
    if let Some(next_pct) = parse_adjust_delta(s, cur, 15, lo, hi) {
        eng.set_zoom_pct(next_pct as u16);
        return true;
    }
    false
}

fn handle_app_command(eng: &mut ReaderEngine, raw: &str) -> (SemanticOutcome, Option<PendingIo>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }
    let ts = now_ms();

    if verb_eq(verb, "page") {
        if apply_page_arg(eng, args) {
            eng.search_focused = false;
            eng.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "page",
                "document",
                &format!("{}/{}", eng.current_page + 1, eng.page_count()),
            );
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "zoom") {
        if apply_zoom_arg(eng, args) {
            eng.search_focused = false;
            eng.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "zoom",
                "viewport",
                &format!("{}%", eng.zoom_pct()),
            );
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "search") {
        let q = args.trim();
        eng.set_search_query(q);
        if q.is_empty() {
            eng.set_status(StatusKind::Info, "Search cleared");
        }
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "search", "document", &eng.search_counter_text());
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "search.next") {
        eng.next_search_hit();
        eng.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "search.next",
            "document",
            &eng.search_counter_text(),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "search.prev") {
        eng.prev_search_hit();
        eng.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "search.prev",
            "document",
            &eng.search_counter_text(),
        );
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "outline") {
        let a = args.trim();
        eng.search_focused = false;
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_sidebar();
        } else if verb_eq(a, "open") || verb_eq(a, "show") {
            eng.set_sidebar_tab(SidebarTab::Outline);
        } else if verb_eq(a, "close") || verb_eq(a, "hide") {
            eng.set_sidebar_open(false);
        } else if let Ok(one_based) = a.parse::<usize>() {
            if one_based == 0 || one_based > eng.doc.outline.len() {
                return (SemanticOutcome::Unsupported, None);
            }
            eng.set_sidebar_tab(SidebarTab::Outline);
            eng.activate_sidebar_item(one_based - 1);
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "outline", "sidebar", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "sidebar") {
        let a = args.trim();
        eng.search_focused = false;
        if verb_eq(a, "outline") {
            eng.set_sidebar_tab(SidebarTab::Outline);
        } else if verb_eq(a, "files") {
            eng.set_sidebar_tab(SidebarTab::Files);
        } else if verb_eq(a, "bookmarks") {
            eng.set_sidebar_tab(SidebarTab::Bookmarks);
        } else if verb_eq(a, "open") || verb_eq(a, "show") {
            eng.set_sidebar_open(true);
        } else if verb_eq(a, "close") || verb_eq(a, "hide") {
            eng.set_sidebar_open(false);
        } else if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_sidebar();
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "sidebar", "sidebar", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "sidebar.scroll") {
        if apply_sidebar_scroll(eng, args) {
            eng.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "sidebar.scroll",
                "sidebar",
                &format!("offset={}", eng.sidebar_scroll),
            );
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "bookmark") {
        let (sub, rest) = parse_command_line(args);
        eng.search_focused = false;
        if sub.is_empty() || verb_eq(sub, "toggle") {
            eng.toggle_bookmark();
        } else if verb_eq(sub, "add") {
            if !eng.is_current_page_bookmarked() {
                eng.toggle_bookmark();
            }
        } else if verb_eq(sub, "remove") || verb_eq(sub, "del") {
            if eng.is_current_page_bookmarked() {
                eng.toggle_bookmark();
            }
        } else if verb_eq(sub, "goto") {
            let Ok(one_based) = rest.trim().parse::<usize>() else {
                return (SemanticOutcome::Unsupported, None);
            };
            let bms_len = eng.current_doc_bookmarks().len();
            if one_based == 0 || one_based > bms_len {
                return (SemanticOutcome::Unsupported, None);
            }
            eng.set_sidebar_tab(SidebarTab::Bookmarks);
            eng.activate_sidebar_item(one_based - 1);
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "bookmark", "document", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        eng.search_focused = false;
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_theme();
        } else if verb_eq(a, "paper") || verb_eq(a, "light") {
            eng.set_paper_theme(true);
        } else if verb_eq(a, "dark") || verb_eq(a, "slate") {
            eng.set_paper_theme(false);
        } else {
            return (SemanticOutcome::Unsupported, None);
        }
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "theme", "reader", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "files.refresh") {
        eng.set_status(StatusKind::Info, "Scanning /home for documents...");
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "files.refresh", "/home", "scan");
        return (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles));
    }

    if verb_eq(verb, "open") {
        let a = args.trim();
        eng.search_focused = false;
        if verb_eq(a, "welcome") || verb_eq(a, "guide") {
            eng.load_builtin_welcome();
            eng.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "open", "welcome", &eng.status_msg);
            return (SemanticOutcome::Ok, None);
        }
        if let Some(p) = parse_kv_arg(a, "path").filter(|p| !p.is_empty()) {
            let name = p.rsplit('/').next().unwrap_or(p);
            eng.set_status(StatusKind::Info, format!("Opening {}...", p));
            eng.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "open", p, "load file");
            return (
                SemanticOutcome::Ok,
                Some(PendingIo::LoadFile {
                    name: String::from(name),
                    path: String::from(p),
                }),
            );
        }
        if let Ok(one_based) = a.parse::<usize>() {
            if one_based == 0 || one_based > eng.files.len() {
                return (SemanticOutcome::Unsupported, None);
            }
            eng.set_sidebar_tab(SidebarTab::Files);
            let op = eng.activate_sidebar_item(one_based - 1);
            eng.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "open", "files", &eng.status_msg);
            return (SemanticOutcome::Ok, op);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "load_text") {
        let Some(text_raw) = parse_kv_arg(args, "text") else {
            return (SemanticOutcome::Unsupported, None);
        };
        let title = parse_kv_arg(args, "title").unwrap_or("inline.md");
        let expanded = unescape_inline_newlines(text_raw);
        let src_path = format!("inline://{}", title);
        eng.load_bytes(title, &src_path, expanded.as_bytes());
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "load_text", title, &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "print") {
        let path = parse_kv_arg(args, "path")
            .filter(|p| !p.is_empty())
            .unwrap_or(DEFAULT_PRINT_PATH);
        let page_only = match parse_kv_arg(args, "page") {
            None => None,
            Some(p) if verb_eq(p, "all") => None,
            Some(p) if verb_eq(p, "cur") || verb_eq(p, "current") => Some(eng.current_page),
            Some(p) => {
                let Ok(n) = p.parse::<usize>() else {
                    return (SemanticOutcome::Unsupported, None);
                };
                if n == 0 || n > eng.page_count() {
                    return (SemanticOutcome::Unsupported, None);
                }
                Some(n - 1)
            }
        };
        let spool = eng.format_print_spool(page_only);
        eng.set_status(
            StatusKind::Info,
            format!("Queued print job ({} B) -> {}", spool.len(), path),
        );
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "print", path, &format!("{}B", spool.len()));
        return (
            SemanticOutcome::Ok,
            Some(PendingIo::PrintJob {
                path: String::from(path),
                page_only,
            }),
        );
    }

    if verb_eq(verb, "export") {
        let path = parse_kv_arg(args, "path")
            .filter(|p| !p.is_empty())
            .unwrap_or(DEFAULT_EXPORT_PATH);
        let page_only = match parse_kv_arg(args, "page") {
            None => false,
            Some(p) if verb_eq(p, "all") => false,
            Some(p) if verb_eq(p, "cur") || verb_eq(p, "current") => true,
            Some(_) => return (SemanticOutcome::Unsupported, None),
        };
        let text = eng.export_plain_text(page_only);
        eng.set_status(
            StatusKind::Info,
            format!("Exporting text ({} B) -> {}", text.len(), path),
        );
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export", path, &format!("{}B", text.len()));
        return (
            SemanticOutcome::Ok,
            Some(PendingIo::ExportText {
                path: String::from(path),
                page_only,
            }),
        );
    }

    if verb_eq(verb, "scroll") {
        if apply_doc_scroll(eng, args) {
            eng.set_status(
                StatusKind::Info,
                format!("Scrolled page {} (y={}/{})", eng.current_page + 1, eng.scroll_y, eng.max_scroll_y()),
            );
            eng.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "scroll", "viewport", &eng.status_msg);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "help") {
        eng.set_status(
            StatusKind::Info,
            "Commands: page, zoom, search, search.next/prev, outline, sidebar, bookmark, theme, files.refresh, open, load_text, print, export, scroll, schema, status",
        );
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "help", "docview", "listed commands");
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(eng);
        eng.set_status(
            StatusKind::Info,
            format!("Schema v3: {} cmds, {}B json", COMMANDS.len(), js.len()),
        );
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "schema", "docview", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "status") {
        let sum = eng.status_summary();
        eng.set_status(StatusKind::Info, sum);
        eng.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "docview", &eng.status_msg);
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants).
pub fn handle_semantic_act(
    eng: &mut ReaderEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<PendingIo>) {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                handle_app_command(eng, raw)
            }
            SemanticAction::Scroll(arg) => {
                if apply_doc_scroll(eng, arg) {
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_TOGGLE_OUTLINE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.search_focused = false;
                eng.toggle_sidebar();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_PREV_PAGE => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.prev_page();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_PAGE => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if apply_page_arg(eng, arg) {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_NEXT_PAGE => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.next_page();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.zoom_out();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_ZOOM => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if apply_zoom_arg(eng, arg) {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.zoom_reset();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.zoom_in();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_BOOKMARK => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                eng.search_focused = false;
                eng.toggle_bookmark();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::CHK_PAPER_THEME => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.toggle_theme();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                let s = v.trim();
                if verb_eq(s, "paper") || verb_eq(s, "light") || verb_eq(s, "on") || verb_eq(s, "true") {
                    eng.set_paper_theme(true);
                    (SemanticOutcome::Ok, None)
                } else if verb_eq(s, "dark") || verb_eq(s, "off") || verb_eq(s, "false") {
                    eng.set_paper_theme(false);
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::Focus => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INPUT_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.search_focused = true;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(val) => {
                eng.search_focused = true;
                eng.set_search_query(val);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::BTN_NEXT_HIT => match action {
            SemanticAction::Invoke => {
                eng.next_search_hit();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::TAB_OUTLINE => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Outline);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::TAB_FILES => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Files);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::TAB_BOOKMARKS => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    eng.search_focused = false;
                    eng.set_sidebar_tab(SidebarTab::Bookmarks);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_REFRESH_FILES => {
            if !eng.sidebar_open || eng.sidebar_tab != SidebarTab::Files {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles))
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::SIDEBAR_LIST => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_sidebar_scroll(eng, arg) {
                        (SemanticOutcome::Ok, None)
                    } else {
                        (SemanticOutcome::Unsupported, None)
                    }
                }
                SemanticAction::Focus => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_SB_UP => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.scroll_sidebar(-3);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::BTN_SB_DN => {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.scroll_sidebar(3);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, None),
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        id if (ids::SIDEBAR_ITEM_BASE..ids::SIDEBAR_ITEM_BASE + SIDEBAR_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            if !eng.sidebar_open {
                return (SemanticOutcome::NotFound, None);
            }
            let vis = (id - ids::SIDEBAR_ITEM_BASE) as usize;
            let abs = eng.sidebar_scroll + vis;
            if abs >= eng.sidebar_item_count() {
                return (SemanticOutcome::NotFound, None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    eng.search_focused = false;
                    let op = eng.activate_sidebar_item(abs);
                    (SemanticOutcome::Ok, op)
                }
                SemanticAction::Focus => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        ids::DOC_PAGE_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                eng.search_focused = false;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if apply_doc_scroll(eng, arg) {
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::SetValue(text) => {
                let expanded = unescape_inline_newlines(text);
                eng.load_bytes("inline.md", "inline://inline.md", expanded.as_bytes());
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        ids::INFO_SEARCH_COUNT | ids::INFO_STATUS => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{WIN_H, WIN_W};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, CAP_COMMAND,
        CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED,
    };

    #[test]
    fn semantic_tree_v3_valid_on_launch_and_sidebar_closed() {
        let mut eng = ReaderEngine::new();
        let tree_open = build_semantic_tree(&eng);
        tree_open.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        let ctl = tree_open.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DocView Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        // Verify key controls are present with exact expected roles & parent links.
        assert_eq!(tree_open.find(ids::INFO_PAGE).unwrap().role, Role::Slider);
        assert_eq!(tree_open.find(ids::INFO_PAGE).unwrap().value, "1 / 3");
        assert_eq!(tree_open.find(ids::INFO_ZOOM).unwrap().role, Role::Slider);
        assert_eq!(tree_open.find(ids::INFO_ZOOM).unwrap().value, "100%");
        assert_eq!(
            tree_open.find(ids::CHK_PAPER_THEME).unwrap().role,
            Role::Checkbox
        );
        assert_ne!(
            tree_open.find(ids::CHK_PAPER_THEME).unwrap().states & ST_CHECKED,
            0
        );
        assert_eq!(
            tree_open.find(ids::INPUT_SEARCH).unwrap().role,
            Role::Textbox
        );
        assert_eq!(
            tree_open.find(ids::DOC_PAGE_PREVIEW).unwrap().role,
            Role::Document
        );
        assert_eq!(
            tree_open.find(ids::SIDEBAR_LIST).unwrap().role,
            Role::ScrollArea
        );
        assert_eq!(
            tree_open.find(ids::SIDEBAR_ITEM_BASE).unwrap().parent_id,
            ids::SIDEBAR_LIST
        );
        assert_eq!(tree_open.find(ids::TAB_OUTLINE).unwrap().role, Role::Tab);
        assert_ne!(
            tree_open.find(ids::TAB_OUTLINE).unwrap().states & ST_SELECTED,
            0
        );

        // Zero secrets leaked anywhere in semantic tree.
        for n in tree_open.nodes() {
            assert_ne!(n.role, Role::Password);
            assert_eq!(n.states & ST_SECRET, 0);
        }

        // Toggle sidebar closed and re-validate bounds & IDs.
        eng.toggle_sidebar();
        let tree_closed = build_semantic_tree(&eng);
        tree_closed.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(tree_closed.find(ids::TAB_OUTLINE).is_none());
        assert!(tree_closed.find(ids::SIDEBAR_LIST).is_none());
        assert!(tree_closed.find(ids::DOC_PAGE_PREVIEW).is_some());
    }

    #[test]
    fn semantic_act_drives_navigation_zoom_theme_search_scroll_and_adjust() {
        let mut eng = ReaderEngine::new();

        // Next page via Invoke
        let (out, op) = handle_semantic_act(&mut eng, ids::BTN_NEXT_PAGE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(op.is_none());
        assert_eq!(eng.current_page, 1);

        // Adjust page slider & zoom slider
        assert_eq!(
            handle_semantic_act(&mut eng, ids::INFO_PAGE, SemanticAction::Adjust("inc")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_page, 2);
        assert_eq!(
            handle_semantic_act(&mut eng, ids::INFO_ZOOM, SemanticAction::Adjust("inc")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 115);
        assert_eq!(
            handle_semantic_act(&mut eng, ids::INFO_ZOOM, SemanticAction::SetValue("150%")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 150);

        // Scroll document viewport and sidebar list
        assert_eq!(
            handle_semantic_act(&mut eng, ids::DOC_PAGE_PREVIEW, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, ids::SIDEBAR_LIST, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );

        // Toggle Paper Light -> Dark via Toggle
        let (out, _) = handle_semantic_act(&mut eng, ids::CHK_PAPER_THEME, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.paper_theme);
        let t = build_semantic_tree(&eng);
        assert_eq!(t.find(ids::CHK_PAPER_THEME).unwrap().states & ST_CHECKED, 0);

        // SetValue on Search box
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_SEARCH,
            SemanticAction::SetValue("FlateDecode"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.search_query, "FlateDecode");
        assert!(!eng.search_hits.is_empty());

        let t2 = build_semantic_tree(&eng);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.find(ids::INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t2.find(ids::INPUT_SEARCH).unwrap().value, "FlateDecode");

        // Focus document canvas unfocuses search
        let (out, _) =
            handle_semantic_act(&mut eng, ids::DOC_PAGE_PREVIEW, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.search_focused);
    }

    #[test]
    fn nid_app_ctl_commands_and_set_value_fallback_cover_all_features() {
        let mut eng = ReaderEngine::new();
        eng.refresh_home_files(&[(
            String::from("spec.pdf"),
            String::from("/home/spec.pdf"),
            2048,
        )]);

        // Page & Zoom commands + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("page 2")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_page, 1);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::SetValue("zoom 130")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.zoom_pct(), 130);

        // Search commands
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("search Paper Light")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert!(!eng.search_hits.is_empty());
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search.next")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search.prev")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.search_query.is_empty());

        // Outline, Sidebar, Bookmark, Theme
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("outline 1")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("sidebar files")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.sidebar_tab, SidebarTab::Files);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("sidebar.scroll top")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("bookmark add")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.is_current_page_bookmarked());
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("bookmark goto 1")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("theme dark")).0,
            SemanticOutcome::Ok
        );
        assert!(!eng.paper_theme);

        // Files refresh, open, load_text, print, export
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("files.refresh")),
            (SemanticOutcome::Ok, Some(PendingIo::RefreshFiles))
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("open path=/home/spec.pdf")
            ),
            (
                SemanticOutcome::Ok,
                Some(PendingIo::LoadFile {
                    name: String::from("spec.pdf"),
                    path: String::from("/home/spec.pdf"),
                })
            )
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("load_text title=demo.md text=\"# Hello\\nWorld\"")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.doc.meta.title, "Hello");
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("print page=1 path=/home/job.txt")
            ),
            (
                SemanticOutcome::Ok,
                Some(PendingIo::PrintJob {
                    path: String::from("/home/job.txt"),
                    page_only: Some(0),
                })
            )
        );
        assert!(eng.format_print_spool(Some(0)).contains("DOCVIEW PRINT JOB"));
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("export page=all path=/home/doc.txt")
            ),
            (
                SemanticOutcome::Ok,
                Some(PendingIo::ExportText {
                    path: String::from("/home/doc.txt"),
                    page_only: false,
                })
            )
        );
        assert!(eng.export_plain_text(false).contains("World"));

        // Scroll, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("scroll top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("export"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status")).0,
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "page 999",
            "zoom 999",
            "outline 999",
            "sidebar bogus",
            "bookmark goto 99",
            "theme neon",
            "open 999",
            "print page=999",
            "export page=bogus",
            "scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&eng).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_act_switches_tabs_selects_files_and_handles_missing_ids() {
        let mut eng = ReaderEngine::new();
        eng.refresh_home_files(&[(
            String::from("spec.pdf"),
            String::from("/home/spec.pdf"),
            2048,
        )]);

        let (out, _) = handle_semantic_act(&mut eng, ids::TAB_FILES, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.sidebar_tab, SidebarTab::Files);

        let tree = build_semantic_tree(&eng);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(tree.find(ids::BTN_REFRESH_FILES).is_some());

        // Select second file row (index 1 -> spec.pdf)
        let (out, op) = handle_semantic_act(
            &mut eng,
            ids::SIDEBAR_ITEM_BASE + 1,
            SemanticAction::Select,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(
            op,
            Some(PendingIo::LoadFile {
                name: String::from("spec.pdf"),
                path: String::from("/home/spec.pdf"),
            })
        );

        // Out-of-range row returns NotFound
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::SIDEBAR_ITEM_BASE + 9,
            SemanticAction::Invoke,
        );
        assert_eq!(out, SemanticOutcome::NotFound);

        // Unsupported action returns Unsupported
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::BTN_ZOOM_IN,
            SemanticAction::SetValue("200"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        // Unknown ID returns NotFound
        let (out, _) = handle_semantic_act(&mut eng, 9999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut eng = ReaderEngine::new();
        assert!(!eng.sem_log.is_empty());
        assert_eq!(eng.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&eng);
        let mut log = core::mem::replace(&mut eng.sem_log, SemanticLogger::new("docview"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("page 3")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act).0,
        );
        let domain = core::mem::replace(&mut eng.sem_log, log);
        merge_semantic_log(&mut eng.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.current_page, 2);
        assert!(eng
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let eng = ReaderEngine::new();
        let json = schema_json(&eng);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"docview\""));
        for cmd in COMMANDS {
            assert!(
                json.contains(&format!("\"verb\":\"{}\"", cmd.verb)),
                "missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&ReaderEngine::new())"
        );
    }

    #[test]
    fn semantic_tree_updates_fingerprint_and_document_preview_across_pages() {
        let mut eng = ReaderEngine::new();
        let t1 = build_semantic_tree(&eng);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let fp1 = t1.fingerprint();
        let doc1 = t1.find(ids::DOC_PAGE_PREVIEW).unwrap();
        assert!(doc1.label.contains("Page 1 of 3"));
        assert!(doc1.value.contains("FreeModOS DocView Reader"));

        // Invoke Next Page & verify fingerprint and Role::Document preview change cleanly
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_NEXT_PAGE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let t2 = build_semantic_tree(&eng);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t2.fingerprint(), fp1);
        let doc2 = t2.find(ids::DOC_PAGE_PREVIEW).unwrap();
        assert!(doc2.label.contains("Page 2 of 3"));
        assert!(doc2.value.contains("Keyboard Shortcuts"));
    }
}
