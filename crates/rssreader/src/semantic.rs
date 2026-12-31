//! Pure, host-testable OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command
//! catalog & schema generator, and direct `OP_SEMANTIC_ACT` action dispatcher for FreeModOS
//! RSS Reader (`no_std + alloc`, zero-float).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_TOGGLE, ST_CHECKED,
    ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{FilterMode, FocusPane, InputFocus, ReaderState, SidebarView};
use crate::layout::{self, Layout, CARD_STEP, FEED_ROW_STEP};
use crate::samples::QUICK_PRESET_FEEDS;

// --- Stable, readable node IDs (NID_APP_CTL = 1 reserved by app_semantic) --------------------
// 10..29: Sidebar smart view tabs & list filter tabs
pub const NODE_VIEW_ALL: u32 = 10;
pub const NODE_VIEW_UNREAD: u32 = 11;
pub const NODE_VIEW_STARRED: u32 = 12;

pub const NODE_FILTER_ALL: u32 = 20;
pub const NODE_FILTER_UNREAD: u32 = 21;
pub const NODE_FILTER_STARRED: u32 = 22;

// 30..59: Toolbar, add-feed drawer, sidebar footer, and reader action controls
pub const NODE_BTN_REFRESH: u32 = 30;
pub const NODE_BTN_ADD_FEED: u32 = 31;
pub const NODE_BTN_MARK_ALL_READ: u32 = 32;
pub const NODE_BTN_EXPORT_OPML: u32 = 33;
pub const NODE_BTN_IMPORT_OPML: u32 = 34;
pub const NODE_BTN_SEARCH_CLEAR: u32 = 35;
pub const NODE_BTN_SIDEBAR_ACTION: u32 = 36;

pub const NODE_BTN_ADD_SUBMIT: u32 = 40;
pub const NODE_BTN_ADD_CANCEL: u32 = 41;
pub const NODE_BTN_PRESET_BASE: u32 = 42; // 42, 43, 44

pub const NODE_BTN_READER_STAR: u32 = 50;
pub const NODE_BTN_READER_READ: u32 = 51;
pub const NODE_BTN_READER_COPY: u32 = 52;
pub const NODE_BTN_READER_PREV: u32 = 53;
pub const NODE_BTN_READER_NEXT: u32 = 54;

// 60..79: Text inputs
pub const NODE_INPUT_SEARCH: u32 = 60;
pub const NODE_INPUT_ADD_URL: u32 = 61;

// 80..119: Visible subscribed feed rows (80..95) and visible article cards (96..107)
pub const NODE_FEED_BASE: u32 = 80;
pub const MAX_SEM_FEEDS: usize = 16;

pub const NODE_ARTICLE_BASE: u32 = 96;
pub const MAX_SEM_ARTICLES: usize = 12;

// 120..139: Readable outputs, ScrollArea containers, article content, metadata, URL, tags, status
pub const NODE_LIST_SUMMARY: u32 = 120;
pub const NODE_READER_TITLE: u32 = 121;
pub const NODE_READER_META: u32 = 122;
pub const NODE_READER_BODY: u32 = 123;
pub const NODE_READER_LINK: u32 = 124;
pub const NODE_READER_TAGS: u32 = 125;
pub const NODE_FEEDS_SCROLL: u32 = 126;
pub const NODE_ARTICLES_SCROLL: u32 = 127;
pub const NODE_STATUS_TEXT: u32 = 130;
pub const NODE_SYNC_STATUS: u32 = 131;
pub const NODE_SUBSCRIPTIONS_INFO: u32 = 132;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "view",
        args: "<all|unread|starred|feed <idx|id|name>>",
        summary: "Switch sidebar smart view or select feed",
    },
    CommandSpec {
        verb: "feed.select",
        args: "<idx|id|name>",
        summary: "Select subscribed feed by index, id, or title",
    },
    CommandSpec {
        verb: "feed.add",
        args: "<url> [title=<T>]",
        summary: "Subscribe to RSS/Atom feed URL and sync",
    },
    CommandSpec {
        verb: "feed.remove",
        args: "[idx|id|name]",
        summary: "Unsubscribe from selected or specified feed",
    },
    CommandSpec {
        verb: "feed.refresh",
        args: "[idx|id|name]",
        summary: "Refresh active or specified feed over network",
    },
    CommandSpec {
        verb: "feed.preset",
        args: "<0..2>",
        summary: "Open Add Feed bar with quick preset feed URL",
    },
    CommandSpec {
        verb: "feed.restore",
        args: "",
        summary: "Restore built-in RSS 2.0 / Atom 1.0 sample feeds",
    },
    CommandSpec {
        verb: "addbar",
        args: "<open|close|toggle>",
        summary: "Open, close, or toggle Add Feed URL drawer",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|unread|starred>",
        summary: "Switch article list filter tab",
    },
    CommandSpec {
        verb: "search",
        args: "<query|clear>",
        summary: "Filter articles by keyword or clear search",
    },
    CommandSpec {
        verb: "article.select",
        args: "<idx|id>",
        summary: "Select and open article by visible index or ID",
    },
    CommandSpec {
        verb: "article.next",
        args: "",
        summary: "Advance to next article in current list",
    },
    CommandSpec {
        verb: "article.prev",
        args: "",
        summary: "Move to previous article in current list",
    },
    CommandSpec {
        verb: "article.star",
        args: "[on|off|toggle]",
        summary: "Star or unstar selected article",
    },
    CommandSpec {
        verb: "article.read",
        args: "[on|off|toggle]",
        summary: "Mark selected article read or unread",
    },
    CommandSpec {
        verb: "article.copy_link",
        args: "",
        summary: "Copy selected article URL to clipboard",
    },
    CommandSpec {
        verb: "mark_all_read",
        args: "",
        summary: "Mark all visible articles in view as read",
    },
    CommandSpec {
        verb: "opml.export",
        args: "",
        summary: "Export subscriptions to OPML 2.0 XML file",
    },
    CommandSpec {
        verb: "opml.import",
        args: "",
        summary: "Import subscriptions from OPML 2.0 XML file",
    },
    CommandSpec {
        verb: "scroll",
        args: "<sidebar|list|reader> <up|down|top|bottom|+N|-N>",
        summary: "Scroll sidebar feeds, article list, or reader pane",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available RSS Reader commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh feed, unread, starred, and sync summary",
    },
];

/// Side-effect requested by a handled semantic action (executed immediately after replying
/// `OP_SEMANTIC_ACT_RESULT` on bare metal so slow network/file ops never stall `compsrv`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    Persist,
    RefreshActiveFeed,
    FetchFeed(u64, bool),
    ExportOpml,
    ImportOpml,
    CopySelectedLink,
}

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for RSS Reader.
pub fn schema_json(state: &ReaderState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("rssreader", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

fn visible_feed_slots(state: &ReaderState, lo: &Layout) -> Vec<(usize, Rect)> {
    let mut out = Vec::new();
    for i in 0..state.feeds.len() {
        if out.len() >= MAX_SEM_FEEDS {
            break;
        }
        let r = lo.feed_row_rect(i, state.sidebar_scroll);
        let vis = r.intersect(lo.feeds_viewport);
        if vis.width() > 0 && vis.height() >= 8 {
            out.push((i, vis));
        }
    }
    out
}

fn visible_article_slots(
    state: &ReaderState,
    lo: &Layout,
    vis_ids: &[u64],
) -> Vec<(usize, u64, Rect)> {
    let mut out = Vec::new();
    for (idx, &aid) in vis_ids.iter().enumerate() {
        if out.len() >= MAX_SEM_ARTICLES {
            break;
        }
        let card = lo.article_card_rect(idx, state.list_scroll);
        let vis = card.intersect(lo.cards_viewport);
        if vis.width() > 0 && vis.height() >= 10 {
            out.push((idx, aid, vis));
        }
    }
    out
}

/// Builds a complete, deterministic, bounded Semantic Control v3 `SemanticTree` from the exact painted layout.
pub fn build_semantic_tree(state: &ReaderState) -> SemanticTree {
    let lo = Layout::compute(state.show_add_bar);
    let vis_ids = state.visible_article_ids();
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let ctl_summary = format!(
        "{} | {} feeds | {} unread | {} starred | {}",
        state.active_view_title(),
        state.feeds.len(),
        state.unread_total(),
        state.starred_total(),
        state.sync_badge.label()
    );
    tree.app_control(
        layout::app_control_rect(),
        "RSS Reader Control",
        &ctl_summary,
    );

    // 1. Toolbar controls
    tree.button(NODE_BTN_REFRESH, lo.btn_refresh, "Refresh Feed", true, false);
    let mut add_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if state.show_add_bar {
        add_st |= ST_SELECTED;
    }
    tree.push(
        NODE_BTN_ADD_FEED,
        Role::Button,
        add_st,
        lo.btn_add_feed,
        "Add Feed",
        "",
    );
    tree.button(
        NODE_BTN_MARK_ALL_READ,
        lo.btn_mark_read,
        "Mark All Read",
        true,
        false,
    );
    tree.button(NODE_BTN_EXPORT_OPML, lo.btn_export_opml, "Export OPML", true, false);
    tree.button(NODE_BTN_IMPORT_OPML, lo.btn_import_opml, "Import OPML", true, false);
    tree.textbox(
        NODE_INPUT_SEARCH,
        lo.search_input,
        "Filter Articles Search",
        &state.search_query,
        state.input_focus == InputFocus::Search,
    );
    tree.button(
        NODE_BTN_SEARCH_CLEAR,
        lo.search_clear,
        "Clear Search",
        !state.search_query.is_empty(),
        false,
    );

    // 2. Add-feed drawer (when expanded)
    if state.show_add_bar {
        tree.textbox(
            NODE_INPUT_ADD_URL,
            lo.add_url_input,
            "Feed URL",
            &state.add_url_input,
            state.input_focus == InputFocus::AddUrl,
        );
        tree.button(NODE_BTN_ADD_SUBMIT, lo.add_submit, "Subscribe", true, false);
        tree.button(
            NODE_BTN_ADD_CANCEL,
            lo.add_cancel,
            "Cancel Add Feed",
            true,
            false,
        );
        for (i, &(label, url)) in QUICK_PRESET_FEEDS.iter().enumerate() {
            let selected = state.add_url_input.trim().eq_ignore_ascii_case(url);
            let lbl = format!("Preset: {}", label);
            tree.button(
                NODE_BTN_PRESET_BASE + i as u32,
                lo.add_presets[i],
                &lbl,
                true,
                selected,
            );
        }
    }

    // 3. Sidebar smart view tabs (with counts exposed in value & CAP_SELECT | CAP_INVOKE)
    let sidebar_focused =
        state.input_focus == InputFocus::None && state.focus_pane == FocusPane::Sidebar;
    let smart_specs = [
        (
            NODE_VIEW_ALL,
            lo.smart_rows[0],
            "All Articles",
            format!("{} items", state.articles.len()),
            state.view == SidebarView::All,
        ),
        (
            NODE_VIEW_UNREAD,
            lo.smart_rows[1],
            "Unread",
            format!("{} unread", state.unread_total()),
            state.view == SidebarView::Unread,
        ),
        (
            NODE_VIEW_STARRED,
            lo.smart_rows[2],
            "Starred",
            format!("{} starred", state.starred_total()),
            state.view == SidebarView::Starred,
        ),
    ];
    for (id, rect, label, val, selected) in smart_specs {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
        if selected {
            st |= ST_SELECTED;
            if sidebar_focused {
                st |= ST_FOCUSED;
            }
        }
        tree.push(id, Role::Tab, st, rect, label, &val);
    }

    tree.label_val(
        NODE_SUBSCRIPTIONS_INFO,
        lo.sidebar_feeds_header,
        "Subscriptions",
        &format!("{} feeds ({} unread)", state.feeds.len(), state.unread_total()),
    );

    // Feeds ScrollArea container + child subscribed feed rows (`parent_id = NODE_FEEDS_SCROLL`)
    let feeds_scroll_val = format!(
        "{} feeds (scroll {}px)",
        state.feeds.len(),
        state.sidebar_scroll
    );
    tree.push(
        NODE_FEEDS_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        lo.feeds_viewport,
        "Subscribed Feeds",
        &feeds_scroll_val,
    );

    for (slot, (feed_idx, rect)) in visible_feed_slots(state, &lo).into_iter().enumerate() {
        if let Some(feed) = state.feeds.get(feed_idx) {
            let unread = state.unread_for_feed(feed.id);
            let label = format!("Feed: {}", feed.title);
            let val = format!("{} unread | {}", unread, feed.format.label());
            let selected = state.view == SidebarView::Feed(feed.id);
            tree.list_item_in(
                NODE_FEED_BASE + slot as u32,
                NODE_FEEDS_SCROLL,
                rect,
                &label,
                &val,
                selected,
            );
        }
    }

    let has_selected_feed = matches!(state.view, SidebarView::Feed(_));
    tree.button(
        NODE_BTN_SIDEBAR_ACTION,
        lo.sidebar_action_btn,
        if has_selected_feed {
            "Unsubscribe Feed"
        } else {
            "Restore Sample Feeds"
        },
        true,
        false,
    );

    // 4. Article list header, filter tabs, ScrollArea container, and visible article cards
    let view_title = state.active_view_title();
    let list_val = if state.search_query.trim().is_empty() {
        format!("{} | {} items", view_title, vis_ids.len())
    } else {
        format!(
            "{} | {} matches for '{}'",
            view_title,
            vis_ids.len(),
            state.search_query.trim()
        )
    };
    tree.list(NODE_LIST_SUMMARY, lo.list_header, "Article List", &list_val);

    let list_focused =
        state.input_focus == InputFocus::None && state.focus_pane == FocusPane::ArticleList;
    let filter_specs = [
        (NODE_FILTER_ALL, lo.filter_tabs[0], "Filter: All", FilterMode::All),
        (
            NODE_FILTER_UNREAD,
            lo.filter_tabs[1],
            "Filter: Unread",
            FilterMode::Unread,
        ),
        (
            NODE_FILTER_STARRED,
            lo.filter_tabs[2],
            "Filter: Starred",
            FilterMode::Starred,
        ),
    ];
    for (id, rect, label, mode) in filter_specs {
        let selected = state.filter == mode;
        tree.tab(id, rect, label, selected, selected && list_focused);
    }

    let articles_scroll_val = format!(
        "{} articles (scroll {}px)",
        vis_ids.len(),
        state.list_scroll
    );
    tree.push(
        NODE_ARTICLES_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        lo.cards_viewport,
        "Articles Scroll Area",
        &articles_scroll_val,
    );

    for (slot, (_vis_idx, aid, rect)) in visible_article_slots(state, &lo, &vis_ids)
        .into_iter()
        .enumerate()
    {
        if let Some(art) = state.articles.iter().find(|a| a.id == aid) {
            let feed_title = state
                .feed_by_id(art.feed_id)
                .map(|f| f.title.as_str())
                .unwrap_or("Feed");
            let val = format!(
                "{} | {} | {}{}",
                feed_title,
                art.published,
                if art.read { "Read" } else { "Unread" },
                if art.starred { " | Starred" } else { "" }
            );
            let selected = state.selected_article_id == Some(aid);
            tree.list_item_in(
                NODE_ARTICLE_BASE + slot as u32,
                NODE_ARTICLES_SCROLL,
                rect,
                &art.title,
                &val,
                selected,
            );
        }
    }

    // 5. Reader pane content, metadata, and interactive controls
    if let Some(art) = state.selected_article() {
        let feed_title = state
            .feed_by_id(art.feed_id)
            .map(|f| f.title.as_str())
            .unwrap_or("Subscribed Feed");
        let feed_fmt = state
            .feed_by_id(art.feed_id)
            .map(|f| f.format.label())
            .unwrap_or("RSS 2.0");

        tree.heading(NODE_READER_TITLE, lo.reader_title_area, &art.title);
        let meta = format!(
            "{} ({}) | By {} | {} | {}{}",
            feed_title,
            feed_fmt,
            art.author,
            art.published,
            if art.read { "READ" } else { "UNREAD" },
            if art.starred { " | STARRED" } else { "" }
        );
        tree.label_val(NODE_READER_META, lo.reader_meta_area, "Article Metadata", &meta);

        // Star & Read toggle checkboxes (`CAP_TOGGLE | CAP_INVOKE`)
        let mut star_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_INVOKE;
        if art.starred {
            star_st |= ST_CHECKED;
        }
        tree.push(
            NODE_BTN_READER_STAR,
            Role::Checkbox,
            star_st,
            lo.reader_star_btn,
            "Star Article",
            if art.starred { "Starred" } else { "Not starred" },
        );

        let mut read_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_INVOKE;
        if art.read {
            read_st |= ST_CHECKED;
        }
        tree.push(
            NODE_BTN_READER_READ,
            Role::Checkbox,
            read_st,
            lo.reader_read_btn,
            "Mark Article Read",
            if art.read { "Read" } else { "Unread" },
        );

        tree.button(
            NODE_BTN_READER_COPY,
            lo.reader_copy_btn,
            "Copy Article Link",
            true,
            false,
        );

        let cur_pos = vis_ids.iter().position(|&id| id == art.id);
        let has_prev = cur_pos.map(|p| p > 0).unwrap_or(false);
        let has_next = cur_pos
            .map(|p| p + 1 < vis_ids.len())
            .unwrap_or(!vis_ids.is_empty());
        tree.button(
            NODE_BTN_READER_PREV,
            lo.reader_prev_btn,
            "Previous Article",
            has_prev,
            false,
        );
        tree.button(
            NODE_BTN_READER_NEXT,
            lo.reader_next_btn,
            "Next Article",
            has_next,
            false,
        );

        let reader_focused =
            state.input_focus == InputFocus::None && state.focus_pane == FocusPane::Reader;
        let excerpt = if !art.summary.is_empty() {
            art.summary.as_str()
        } else {
            art.content.as_str()
        };
        let body_doc_rect = Rect::new(
            lo.reader_body.left + 8,
            lo.reader_body.top + 4,
            lo.reader_body.right - 12,
            (lo.reader_body.bottom - 48).max(lo.reader_body.top + 24),
        );
        let mut body_st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST | CAP_INVOKE;
        if reader_focused {
            body_st |= ST_FOCUSED;
        }
        tree.push(
            NODE_READER_BODY,
            Role::Document,
            body_st,
            body_doc_rect,
            "Article Content",
            excerpt,
        );

        if !art.tags.is_empty() {
            let tags_rect = Rect::new(
                lo.reader_body.left + 12,
                lo.reader_body.bottom - 44,
                lo.reader_body.right - 12,
                lo.reader_body.bottom - 26,
            );
            tree.label_val(NODE_READER_TAGS, tags_rect, "Article Tags", &art.tags.join(", "));
        }

        let link_rect = Rect::new(
            lo.reader_body.left + 12,
            lo.reader_body.bottom - 24,
            lo.reader_body.right - 12,
            lo.reader_body.bottom - 4,
        );
        tree.push(
            NODE_READER_LINK,
            Role::Link,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            link_rect,
            "Article URL",
            &art.link,
        );
    } else {
        tree.heading(
            NODE_READER_TITLE,
            lo.reader_title_area,
            "No Article Selected",
        );
        tree.label_val(
            NODE_READER_META,
            lo.reader_meta_area,
            "Article Metadata",
            "Clear search or switch filters to browse articles",
        );
    }

    // 6. Status bar readouts
    tree.label_val(
        NODE_STATUS_TEXT,
        lo.status_msg_area,
        "Status",
        &state.status_msg,
    );
    let sync_summary = format!(
        "{} | {} feeds | {} unread | {} starred",
        state.sync_badge.label(),
        state.feeds.len(),
        state.unread_total(),
        state.starred_total()
    );
    tree.label_val(
        NODE_SYNC_STATUS,
        lo.status_badge_area,
        "Sync State",
        &sync_summary,
    );

    tree
}

fn scroll_offset_with_arg(cur: i32, max_v: i32, step: i32, page: i32, raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let hi = max_v.max(0);
    if verb_eq(s, "up") {
        Some((cur - step).clamp(0, hi))
    } else if verb_eq(s, "down") {
        Some((cur + step).clamp(0, hi))
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        Some((cur - page).clamp(0, hi))
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        Some((cur + page).clamp(0, hi))
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        Some(0)
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        Some(hi)
    } else {
        parse_adjust_delta(s, cur, step, 0, hi)
    }
}

fn parse_bool_toggle(cur: bool, arg: &str) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!cur)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `ReaderState`.
pub fn execute_command(state: &mut ReaderState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "view") {
        let (sub, rest) = parse_command_line(args);
        if verb_eq(sub, "all") {
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::Sidebar;
            state.select_view(SidebarView::All);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "view", "all", &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(sub, "unread") {
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::Sidebar;
            state.select_view(SidebarView::Unread);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "view", "unread", &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(sub, "starred") {
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::Sidebar;
            state.select_view(SidebarView::Starred);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "view", "starred", &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(sub, "feed") {
            let Some(fid) = state.resolve_feed_id(rest) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::Sidebar;
            state.select_view(SidebarView::Feed(fid));
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "view", rest, &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "feed.select") {
        let target = parse_kv_arg(args, "id")
            .or_else(|| parse_kv_arg(args, "feed"))
            .unwrap_or(args);
        let Some(fid) = state.resolve_feed_id(target) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        state.input_focus = InputFocus::None;
        state.focus_pane = FocusPane::Sidebar;
        state.select_view(SidebarView::Feed(fid));
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.select", target, &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "feed.add") {
        let url_arg = parse_kv_arg(args, "url")
            .or_else(|| args.split_whitespace().next())
            .unwrap_or("");
        let title_opt = parse_kv_arg(args, "title");
        let cat_opt = parse_kv_arg(args, "category");
        if url_arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        match state.add_or_get_subscription(url_arg, title_opt, cat_opt) {
            Ok((fid, is_new)) => {
                state.add_url_input.clear();
                state.show_add_bar = false;
                state.input_focus = InputFocus::None;
                state.select_view(SidebarView::Feed(fid));
                let title = state
                    .feed_by_id(fid)
                    .map(|f| f.title.clone())
                    .unwrap_or_else(|| String::from("feed"));
                state.status_msg = if is_new {
                    format!("Subscribed to {}", title)
                } else {
                    format!("Already subscribed to {}", title)
                };
                state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.add", &title, &state.status_msg);
                return (SemanticOutcome::Ok, SemanticEffect::FetchFeed(fid, is_new));
            }
            Err(err) => {
                state.status_msg = err.to_string();
                state.sem_log.log_error(0, NODE_INPUT_ADD_URL, "feed.add", url_arg, err);
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
    }

    if verb_eq(verb, "feed.remove") {
        if !args.is_empty() {
            let Some(fid) = state.resolve_feed_id(args) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            state.select_view(SidebarView::Feed(fid));
        }
        if let Some(removed) = state.remove_selected_feed() {
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.remove", &removed, "unsubscribed");
            return (SemanticOutcome::Ok, SemanticEffect::Persist);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "feed.refresh") || verb_eq(verb, "refresh") {
        if !args.is_empty() {
            let Some(fid) = state.resolve_feed_id(args) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            state.select_view(SidebarView::Feed(fid));
            state.status_msg = format!("Refreshing feed #{}...", fid);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.refresh", args, "sync");
            return (SemanticOutcome::Ok, SemanticEffect::FetchFeed(fid, false));
        }
        state.input_focus = InputFocus::None;
        state.status_msg = String::from("Refreshing active feed...");
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.refresh", "active", "sync");
        return (SemanticOutcome::Ok, SemanticEffect::RefreshActiveFeed);
    }

    if verb_eq(verb, "feed.preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let Some(&(name, url)) = QUICK_PRESET_FEEDS.get(idx) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        state.show_add_bar = true;
        state.add_url_input = url.to_string();
        state.input_focus = InputFocus::AddUrl;
        state.status_msg = format!(
            "Preset selected: {} (click Subscribe or press Enter)",
            name
        );
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.preset", name, url);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "feed.restore") {
        let before = state.feeds.len();
        state.load_built_in_samples();
        let added = state.feeds.len().saturating_sub(before);
        state.ensure_valid_selection();
        state.status_msg = if added > 0 {
            format!("Restored {} built-in sample feed(s)", added)
        } else {
            String::from("All 5 built-in sample feeds are already present")
        };
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "feed.restore", "samples", &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::Persist);
    }

    if verb_eq(verb, "addbar") {
        let next = if args.is_empty() || verb_eq(args, "toggle") {
            !state.show_add_bar
        } else if verb_eq(args, "open") || verb_eq(args, "on") {
            true
        } else if verb_eq(args, "close") || verb_eq(args, "off") {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.show_add_bar = next;
        state.input_focus = if next {
            InputFocus::AddUrl
        } else {
            InputFocus::None
        };
        state.status_msg = if next {
            String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset")
        } else {
            String::from("Closed add feed bar")
        };
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "filter") {
        let mode = if verb_eq(args, "all") {
            FilterMode::All
        } else if verb_eq(args, "unread") {
            FilterMode::Unread
        } else if verb_eq(args, "starred") {
            FilterMode::Starred
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.input_focus = InputFocus::None;
        state.focus_pane = FocusPane::ArticleList;
        state.select_filter(mode);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "filter", args, &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search") {
        if args.is_empty() || verb_eq(args, "clear") {
            state.set_search_query("");
            state.input_focus = InputFocus::None;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "search", "clear", "cleared");
        } else {
            let q = parse_kv_arg(args, "q").unwrap_or(args);
            state.input_focus = InputFocus::Search;
            state.set_search_query(q);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "search", q, &state.status_msg);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "article.select") {
        let target = parse_kv_arg(args, "id")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args);
        let Ok(n) = target.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let vis = state.visible_article_ids();
        if n < vis.len() {
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::ArticleList;
            state.select_article_by_visible_index(n, true);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "article.select", target, &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::Persist);
        }
        if state.select_article(n as u64, true) {
            state.input_focus = InputFocus::None;
            state.focus_pane = FocusPane::ArticleList;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "article.select", target, &state.status_msg);
            return (SemanticOutcome::Ok, SemanticEffect::Persist);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "article.next") {
        state.input_focus = InputFocus::None;
        state.focus_pane = FocusPane::ArticleList;
        let changed = state.step_article(1);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "article.next", "list", &state.status_msg);
        return (
            SemanticOutcome::Ok,
            if changed {
                SemanticEffect::Persist
            } else {
                SemanticEffect::None
            },
        );
    }

    if verb_eq(verb, "article.prev") {
        state.input_focus = InputFocus::None;
        state.focus_pane = FocusPane::ArticleList;
        let changed = state.step_article(-1);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "article.prev", "list", &state.status_msg);
        return (
            SemanticOutcome::Ok,
            if changed {
                SemanticEffect::Persist
            } else {
                SemanticEffect::None
            },
        );
    }

    if verb_eq(verb, "article.star") {
        let Some(cur) = state.selected_article().map(|a| a.starred) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let Some(next) = parse_bool_toggle(cur, args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if next != cur {
            state.toggle_star_selected();
        }
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "article.star",
            if next { "on" } else { "off" },
            &state.status_msg,
        );
        return (SemanticOutcome::Ok, SemanticEffect::Persist);
    }

    if verb_eq(verb, "article.read") {
        let Some(cur) = state.selected_article().map(|a| a.read) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let Some(next) = parse_bool_toggle(cur, args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if next != cur {
            state.toggle_read_selected();
        }
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "article.read",
            if next { "read" } else { "unread" },
            &state.status_msg,
        );
        return (SemanticOutcome::Ok, SemanticEffect::Persist);
    }

    if verb_eq(verb, "article.copy_link") {
        let Some(link) = state.selected_article().map(|a| a.link.clone()) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        state.status_msg = format!("Copied link: {}", link);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "article.copy_link", "clipboard", &link);
        return (SemanticOutcome::Ok, SemanticEffect::CopySelectedLink);
    }

    if verb_eq(verb, "mark_all_read") {
        state.input_focus = InputFocus::None;
        state.mark_current_view_read();
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "mark_all_read", "view", &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::Persist);
    }

    if verb_eq(verb, "opml.export") {
        state.input_focus = InputFocus::None;
        state.status_msg = format!("Exporting {} feeds to OPML...", state.feeds.len());
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "opml.export", "opml", &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::ExportOpml);
    }

    if verb_eq(verb, "opml.import") {
        state.input_focus = InputFocus::None;
        state.status_msg = String::from("Importing feeds from OPML...");
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "opml.import", "opml", &state.status_msg);
        return (SemanticOutcome::Ok, SemanticEffect::ImportOpml);
    }

    if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        let lo = Layout::compute(state.show_add_bar);
        if verb_eq(target, "sidebar") || verb_eq(target, "feeds") {
            let max_sb = state.max_sidebar_scroll(&lo);
            let Some(next) = scroll_offset_with_arg(
                state.sidebar_scroll,
                max_sb,
                FEED_ROW_STEP,
                FEED_ROW_STEP * 4,
                dir,
            ) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            state.sidebar_scroll = next;
            state.status_msg = format!("Sidebar scroll {}px", state.sidebar_scroll);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(target, "list") || verb_eq(target, "articles") {
            let vis_len = state.visible_article_ids().len();
            let max_list = state.max_list_scroll(&lo, vis_len);
            let Some(next) = scroll_offset_with_arg(
                state.list_scroll,
                max_list,
                CARD_STEP,
                CARD_STEP * 3,
                dir,
            ) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            state.list_scroll = next;
            state.status_msg = format!("Article list scroll {}px", state.list_scroll);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(target, "reader") || verb_eq(target, "article") {
            let Some(next) =
                scroll_offset_with_arg(state.reader_scroll, 8000, 80, 200, dir)
            else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            state.reader_scroll = next;
            state.status_msg = format!("Reader scroll {}px", state.reader_scroll);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "help") {
        state.status_msg = format!(
            "Commands ({}): view, feed.select/add/remove/refresh/restore, filter, search, article.select/next/prev/star/read, opml.export/import, scroll, status",
            COMMANDS.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        let tree = build_semantic_tree(state);
        state.status_msg = format!(
            "Schema v3: {} cmds, {} nodes, {}B",
            COMMANDS.len(),
            tree.len(),
            json.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        state.status_msg = format!(
            "{} | {} feeds | {} articles ({} unread, {} starred) | {}",
            state.active_view_title(),
            state.feeds.len(),
            state.articles.len(),
            state.unread_total(),
            state.starred_total(),
            state.sync_badge.label()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Applies a direct semantic action (`OP_SEMANTIC_ACT`) to `ReaderState`, covering ALL 8
/// `SemanticAction` variants, and returns the protocol outcome plus any OS side-effect.
pub fn apply_semantic_act(
    state: &mut ReaderState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    let lo = Layout::compute(state.show_add_bar);

    match node_id {
        // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback!
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Invoke => execute_command(state, "status"),
            SemanticAction::Focus => {
                state.input_focus = InputFocus::None;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Smart sidebar views
        NODE_VIEW_ALL | NODE_VIEW_UNREAD | NODE_VIEW_STARRED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::Sidebar;
                let view = match node_id {
                    NODE_VIEW_ALL => SidebarView::All,
                    NODE_VIEW_UNREAD => SidebarView::Unread,
                    _ => SidebarView::Starred,
                };
                state.select_view(view);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::Sidebar;
                state.status_msg = String::from("Focus: Sidebar");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Article list filter tabs
        NODE_FILTER_ALL | NODE_FILTER_UNREAD | NODE_FILTER_STARRED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::ArticleList;
                let mode = match node_id {
                    NODE_FILTER_ALL => FilterMode::All,
                    NODE_FILTER_UNREAD => FilterMode::Unread,
                    _ => FilterMode::Starred,
                };
                state.select_filter(mode);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::ArticleList;
                state.status_msg = String::from("Focus: Article List");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // ScrollArea containers (`Scroll`, `Adjust`, `Focus`)
        NODE_FEEDS_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let max_sb = state.max_sidebar_scroll(&lo);
                let Some(next) = scroll_offset_with_arg(
                    state.sidebar_scroll,
                    max_sb,
                    FEED_ROW_STEP,
                    FEED_ROW_STEP * 4,
                    arg,
                ) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                state.sidebar_scroll = next;
                state.status_msg = format!("Sidebar scroll {}px", state.sidebar_scroll);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::Sidebar;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_ARTICLES_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let vis_len = state.visible_article_ids().len();
                let max_list = state.max_list_scroll(&lo, vis_len);
                let Some(next) = scroll_offset_with_arg(
                    state.list_scroll,
                    max_list,
                    CARD_STEP,
                    CARD_STEP * 3,
                    arg,
                ) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                state.list_scroll = next;
                state.status_msg = format!("Article list scroll {}px", state.list_scroll);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                state.input_focus = InputFocus::None;
                state.focus_pane = FocusPane::ArticleList;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Toolbar buttons
        NODE_BTN_REFRESH => match action {
            SemanticAction::Invoke => {
                state.input_focus = InputFocus::None;
                state.status_msg = String::from("Refreshing active feed...");
                (SemanticOutcome::Ok, SemanticEffect::RefreshActiveFeed)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_ADD_FEED => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.show_add_bar = !state.show_add_bar;
                if state.show_add_bar {
                    state.input_focus = InputFocus::AddUrl;
                    state.status_msg =
                        String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset");
                } else {
                    state.input_focus = InputFocus::None;
                    state.status_msg = String::from("Closed add feed bar");
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_MARK_ALL_READ => match action {
            SemanticAction::Invoke => {
                state.input_focus = InputFocus::None;
                state.mark_current_view_read();
                (SemanticOutcome::Ok, SemanticEffect::Persist)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_EXPORT_OPML => match action {
            SemanticAction::Invoke => {
                state.input_focus = InputFocus::None;
                state.status_msg = format!("Exporting {} feeds to OPML...", state.feeds.len());
                (SemanticOutcome::Ok, SemanticEffect::ExportOpml)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_IMPORT_OPML => match action {
            SemanticAction::Invoke => {
                state.input_focus = InputFocus::None;
                state.status_msg = String::from("Importing feeds from OPML...");
                (SemanticOutcome::Ok, SemanticEffect::ImportOpml)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SEARCH_CLEAR => match action {
            SemanticAction::Invoke => {
                state.set_search_query("");
                state.input_focus = InputFocus::None;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SIDEBAR_ACTION => match action {
            SemanticAction::Invoke => {
                state.input_focus = InputFocus::None;
                if matches!(state.view, SidebarView::Feed(_)) {
                    state.remove_selected_feed();
                } else {
                    let before = state.feeds.len();
                    state.load_built_in_samples();
                    let added = state.feeds.len().saturating_sub(before);
                    state.ensure_valid_selection();
                    state.status_msg = if added > 0 {
                        format!("Restored {} built-in sample feed(s)", added)
                    } else {
                        String::from("All 5 built-in sample feeds are already present")
                    };
                }
                (SemanticOutcome::Ok, SemanticEffect::Persist)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Search textbox
        NODE_INPUT_SEARCH => match action {
            SemanticAction::SetValue(text) => {
                state.input_focus = InputFocus::Search;
                state.set_search_query(text);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.input_focus = InputFocus::Search;
                state.status_msg =
                    String::from("Search focused: type to filter articles, Esc to cancel");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Add-feed drawer controls (only present when show_add_bar is true)
        NODE_INPUT_ADD_URL => {
            if !state.show_add_bar {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::SetValue(text) => {
                    state.input_focus = InputFocus::AddUrl;
                    state.set_add_url_input(text);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::AddUrl;
                    state.status_msg =
                        String::from("Feed URL focused: enter https://... or pick a preset");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_ADD_SUBMIT => {
            if !state.show_add_bar {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    let raw = state.add_url_input.clone();
                    match state.add_or_get_subscription(&raw, None, None) {
                        Ok((fid, is_new)) => {
                            state.add_url_input.clear();
                            state.show_add_bar = false;
                            state.input_focus = InputFocus::None;
                            state.select_view(SidebarView::Feed(fid));
                            let title = state
                                .feed_by_id(fid)
                                .map(|f| f.title.clone())
                                .unwrap_or_else(|| String::from("feed"));
                            state.status_msg = if is_new {
                                format!("Subscribed to {}", title)
                            } else {
                                format!("Already subscribed to {}", title)
                            };
                            (SemanticOutcome::Ok, SemanticEffect::FetchFeed(fid, is_new))
                        }
                        Err(err) => {
                            state.status_msg = err.to_string();
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_ADD_CANCEL => {
            if !state.show_add_bar {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.show_add_bar = false;
                    state.input_focus = InputFocus::None;
                    state.status_msg = String::from("Cancelled adding feed");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        id if (NODE_BTN_PRESET_BASE..NODE_BTN_PRESET_BASE + QUICK_PRESET_FEEDS.len() as u32)
            .contains(&id) =>
        {
            if !state.show_add_bar {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let idx = (id - NODE_BTN_PRESET_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Some(&(name, url)) = QUICK_PRESET_FEEDS.get(idx) {
                        state.add_url_input = url.to_string();
                        state.input_focus = InputFocus::AddUrl;
                        state.status_msg = format!(
                            "Preset selected: {} (click Subscribe or press Enter)",
                            name
                        );
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    } else {
                        (SemanticOutcome::NotFound, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Reader controls (only present when an article is selected)
        NODE_BTN_READER_STAR => {
            if state.selected_article().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.toggle_star_selected();
                    (SemanticOutcome::Ok, SemanticEffect::Persist)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_READER_READ => {
            if state.selected_article().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.toggle_read_selected();
                    (SemanticOutcome::Ok, SemanticEffect::Persist)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_READER_COPY | NODE_READER_LINK => {
            let Some(link) = state.selected_article().map(|a| a.link.clone()) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.status_msg = format!("Copied link: {}", link);
                    (SemanticOutcome::Ok, SemanticEffect::CopySelectedLink)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_READER_PREV => {
            if state.selected_article().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::ArticleList;
                    let changed = state.step_article(-1);
                    (
                        SemanticOutcome::Ok,
                        if changed {
                            SemanticEffect::Persist
                        } else {
                            SemanticEffect::None
                        },
                    )
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_READER_NEXT => {
            if state.selected_article().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::ArticleList;
                    let changed = state.step_article(1);
                    (
                        SemanticOutcome::Ok,
                        if changed {
                            SemanticEffect::Persist
                        } else {
                            SemanticEffect::None
                        },
                    )
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_READER_BODY => {
            if state.selected_article().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::Reader;
                    state.status_msg =
                        String::from("Focus: Reader (Up/Down or Space scrolls article)");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    let Some(next) =
                        scroll_offset_with_arg(state.reader_scroll, 8000, 80, 200, arg)
                    else {
                        return (SemanticOutcome::Unsupported, SemanticEffect::None);
                    };
                    state.reader_scroll = next;
                    state.focus_pane = FocusPane::Reader;
                    state.status_msg = format!("Reader scroll {}px", state.reader_scroll);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Visible subscribed feed rows
        id if (NODE_FEED_BASE..NODE_FEED_BASE + MAX_SEM_FEEDS as u32).contains(&id) => {
            let slot = (id - NODE_FEED_BASE) as usize;
            let slots = visible_feed_slots(state, &lo);
            let Some(&(feed_idx, _)) = slots.get(slot) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            let Some((fid, title, fmt)) = state
                .feeds
                .get(feed_idx)
                .map(|f| (f.id, f.title.clone(), f.format.label()))
            else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::Sidebar;
                    state.select_view(SidebarView::Feed(fid));
                    state.status_msg = format!("{} ({})", title, fmt);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::Sidebar;
                    state.status_msg = format!("Focused feed: {}", title);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Visible article cards
        id if (NODE_ARTICLE_BASE..NODE_ARTICLE_BASE + MAX_SEM_ARTICLES as u32).contains(&id) => {
            let slot = (id - NODE_ARTICLE_BASE) as usize;
            let vis_ids = state.visible_article_ids();
            let slots = visible_article_slots(state, &lo, &vis_ids);
            let Some(&(vis_idx, _aid, _)) = slots.get(slot) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::ArticleList;
                    state.select_article_by_visible_index(vis_idx, true);
                    (SemanticOutcome::Ok, SemanticEffect::Persist)
                }
                SemanticAction::Focus => {
                    state.input_focus = InputFocus::None;
                    state.focus_pane = FocusPane::ArticleList;
                    state.status_msg = String::from("Focus: Article List");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Non-interactive readout nodes
        NODE_LIST_SUMMARY
        | NODE_READER_TITLE
        | NODE_READER_META
        | NODE_STATUS_TEXT
        | NODE_SYNC_STATUS
        | NODE_SUBSCRIPTIONS_INFO => (SemanticOutcome::Unsupported, SemanticEffect::None),
        NODE_READER_TAGS => {
            if state
                .selected_article()
                .map(|a| !a.tags.is_empty())
                .unwrap_or(false)
            {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }

        // Unknown node ID
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Host-testable convenience wrapper returning only `SemanticOutcome`.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut ReaderState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    apply_semantic_act(state, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{HEIGHT, WIDTH};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };

    #[test]
    fn semantic_tree_is_valid_across_default_and_alternate_states() {
        let mut st = ReaderState::with_samples();

        // 1. Default state
        let t_default = build_semantic_tree(&st);
        t_default.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_default.len() >= 25);
        assert!(t_default.find(NID_APP_CTL).is_some());
        assert!(t_default.find(NODE_FEEDS_SCROLL).is_some());
        assert!(t_default.find(NODE_ARTICLES_SCROLL).is_some());
        assert!(t_default.find(NODE_READER_TITLE).is_some());
        assert!(t_default.find(NODE_READER_BODY).is_some());
        assert!(t_default.find(NODE_STATUS_TEXT).is_some());
        assert!(t_default.find(NODE_INPUT_ADD_URL).is_none());

        // Verify hierarchical parent_id links
        assert_eq!(t_default.find(NODE_FEED_BASE).unwrap().parent_id, NODE_FEEDS_SCROLL);
        assert_eq!(
            t_default.find(NODE_ARTICLE_BASE).unwrap().parent_id,
            NODE_ARTICLES_SCROLL
        );

        // Ensure all interactive labels are unique and non-empty
        let mut labels: Vec<&str> = Vec::new();
        for n in t_default.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label: '{}'",
                    n.label
                );
                labels.push(n.label.as_str());
            }
        }

        // 2. Add-feed drawer open state
        st.show_add_bar = true;
        st.input_focus = InputFocus::AddUrl;
        let t_add = build_semantic_tree(&st);
        t_add.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_add.find(NODE_INPUT_ADD_URL).is_some());
        assert!(t_add.find(NODE_BTN_ADD_SUBMIT).is_some());
        assert_ne!(t_default.fingerprint(), t_add.fingerprint());

        // 3. Specific feed selected state
        st.show_add_bar = false;
        let fid = st.feeds[1].id;
        st.select_view(SidebarView::Feed(fid));
        let t_feed = build_semantic_tree(&st);
        t_feed.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_eq!(
            t_feed.find(NODE_BTN_SIDEBAR_ACTION).unwrap().label,
            "Unsubscribe Feed"
        );

        // 4. Empty search results state
        st.set_search_query("zzzz-no-such-article-999");
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_eq!(
            t_empty.find(NODE_READER_TITLE).unwrap().label,
            "No Article Selected"
        );
        assert!(t_empty.find(NODE_BTN_READER_STAR).is_none());
    }

    #[test]
    fn semantic_act_supports_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = ReaderState::with_samples();
        let initial_id = st.selected_article_id.unwrap();
        let initial_starred = st.selected_article().unwrap().starred;

        // Invoke: Next Article advances selection & marks new article read
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_READER_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_ne!(st.selected_article_id.unwrap(), initial_id);

        // Toggle: Star Article flips star state & reflects in rebuilt tree
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_READER_STAR, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        let t_star = build_semantic_tree(&st);
        assert_ne!(t_star.find(NODE_BTN_READER_STAR).unwrap().states & ST_CHECKED, 0);

        // Toggle: Mark Article Read flips read state
        let was_read = st.selected_article().unwrap().read;
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_READER_READ, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_ne!(st.selected_article().unwrap().read, was_read);

        // Select: Filter Unread tab
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FILTER_UNREAD, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, FilterMode::Unread);

        // Select: Reset to All Articles smart view & select a feed row
        assert_eq!(
            handle_semantic_act(&mut st, NODE_VIEW_ALL, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.view, SidebarView::All);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FEED_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.view, SidebarView::Feed(st.feeds[1].id));

        // Return to All and test SetValue on search input
        assert_eq!(
            handle_semantic_act(&mut st, NODE_VIEW_ALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_SEARCH, SemanticAction::SetValue("ml-dsa")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search_query, "ml-dsa");
        let t_filtered = build_semantic_tree(&st);
        t_filtered.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_filtered
            .find(NODE_STATUS_TEXT)
            .unwrap()
            .value
            .contains("ml-dsa"));

        // Clear search via Invoke
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.search_query.is_empty());

        // Focus: focus Reader document pane
        assert_eq!(
            handle_semantic_act(&mut st, NODE_READER_BODY, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus_pane, FocusPane::Reader);
        let t_focused = build_semantic_tree(&st);
        assert_ne!(t_focused.find(NODE_READER_BODY).unwrap().states & ST_FOCUSED, 0);

        // Open Add Feed bar, set URL via SetValue, and submit via Invoke
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_ADD_URL, SemanticAction::Focus),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ADD_FEED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.show_add_bar);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_ADD_URL,
                SemanticAction::SetValue("https://blog.rust-lang.org/feed.xml")
            ),
            SemanticOutcome::Ok
        );
        let (outcome, eff) = apply_semantic_act(&mut st, NODE_BTN_ADD_SUBMIT, SemanticAction::Invoke);
        assert_eq!(outcome, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::FetchFeed(_, true)));
        assert!(!st.show_add_bar);
        assert_eq!(st.feeds.len(), 6);

        // Unsupported action on a button & non-interactive label
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_REFRESH, SemanticAction::SetValue("bad")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STATUS_TEXT, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );

        // Unknown node ID must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        let _ = initial_starred;
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = ReaderState::with_samples();

        // NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("view unread")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.view, SidebarView::Unread);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("view all")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.view, SidebarView::All);

        // Feed add/select/refresh/preset/remove/restore, filter, search, article nav/star/read, OPML
        let (out_add, eff_add) = apply_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("feed.add https://example.org/rss.xml title=Example"),
        );
        assert_eq!(out_add, SemanticOutcome::Ok);
        assert!(matches!(eff_add, SemanticEffect::FetchFeed(_, true)));
        assert_eq!(st.feeds.len(), 6);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("feed.remove Example")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.feeds.len(), 5);

        let (out_ref, eff_ref) = apply_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("feed.refresh"),
        );
        assert_eq!((out_ref, eff_ref), (SemanticOutcome::Ok, SemanticEffect::RefreshActiveFeed));

        let (out_exp, eff_exp) = apply_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("opml.export"),
        );
        assert_eq!((out_exp, eff_exp), (SemanticOutcome::Ok, SemanticEffect::ExportOpml));

        let (out_imp, eff_imp) = apply_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("opml.import"),
        );
        assert_eq!((out_imp, eff_imp), (SemanticOutcome::Ok, SemanticEffect::ImportOpml));

        for cmd in [
            "feed.preset 0",
            "addbar close",
            "feed.select 1",
            "view all",
            "filter unread",
            "filter all",
            "search rust",
            "search clear",
            "article.select 1",
            "article.next",
            "article.prev",
            "article.star on",
            "article.star off",
            "article.read off",
            "article.read on",
            "article.copy_link",
            "mark_all_read",
            "feed.restore",
            "scroll list down",
            "scroll list top",
            "scroll reader down",
            "scroll reader top",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command '{cmd}' should succeed"
            );
        }

        // Scroll & Adjust directly on ScrollArea & Reader Document nodes
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ARTICLES_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(st.list_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ARTICLES_SCROLL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_READER_BODY, SemanticAction::Scroll("page_down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.reader_scroll, 200);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_READER_BODY, SemanticAction::Adjust("+40")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.reader_scroll, 240);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FEEDS_SCROLL, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_cmd", "view nowhere", "filter bogus", "scroll invalid up"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for '{bad}'"
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = ReaderState::with_samples();
        let tree = build_semantic_tree(&st);
        let mut log = core::mem::replace(&mut st.sem_log, SemanticLogger::new("rssreader"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("search uitk")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let domain_log = core::mem::replace(&mut st.sem_log, log);
        merge_semantic_log(&mut st.sem_log, &domain_log);
        assert_eq!(st.search_query, "uitk");
        assert_eq!(st.sem_log.entries()[0].kind, LogKind::Cmd);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        let st = ReaderState::with_samples();
        let generated = schema_json(&st);
        assert!(
            generated.len() <= SCHEMA_JSON_MAX,
            "rssreader schema exceeded 8 KiB: {}B",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"rssreader\""));
        for c in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", c.verb);
            assert!(generated.contains(&needle), "missing verb {}", c.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "checked-in rssreader/semantic.schema.json must match schema_json(&ReaderState::with_samples())"
        );
    }

    #[test]
    fn tab_focus_cycling_covers_all_panes_and_inputs() {
        let mut st = ReaderState::with_samples();
        assert_eq!(st.input_focus, InputFocus::None);
        assert_eq!(st.focus_pane, FocusPane::ArticleList);

        st.cycle_focus(false);
        assert_eq!(st.focus_pane, FocusPane::Reader);
        st.cycle_focus(false);
        assert_eq!(st.input_focus, InputFocus::Search);
        st.cycle_focus(false);
        assert_eq!(st.input_focus, InputFocus::None);
        assert_eq!(st.focus_pane, FocusPane::Sidebar);
        st.cycle_focus(false);
        assert_eq!(st.focus_pane, FocusPane::ArticleList);

        // Reverse cycling with add bar open includes AddUrl
        st.show_add_bar = true;
        st.cycle_focus(true);
        assert_eq!(st.focus_pane, FocusPane::Sidebar);
        st.cycle_focus(true);
        assert_eq!(st.input_focus, InputFocus::AddUrl);
        st.cycle_focus(true);
        assert_eq!(st.input_focus, InputFocus::Search);
    }

    #[test]
    fn semantic_tree_handles_scrolling_and_full_unsubscribe_restore_cycle() {
        let mut st = ReaderState::with_samples();
        // Scroll mid-way down the article list and verify all clipped rects remain valid
        st.list_scroll = 210;
        let t_scrolled = build_semantic_tree(&st);
        t_scrolled.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_scrolled.find(NODE_ARTICLE_BASE).is_some());

        // Select an article card via semantic act and verify selection updates
        let prev_id = st.selected_article_id;
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ARTICLE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_ne!(st.selected_article_id, prev_id);

        // Unsubscribe from every feed via semantic actions, verify empty-state tree, then restore
        while !st.feeds.is_empty() {
            assert_eq!(
                handle_semantic_act(&mut st, NODE_FEED_BASE, SemanticAction::Select),
                SemanticOutcome::Ok
            );
            assert_eq!(
                handle_semantic_act(&mut st, NODE_BTN_SIDEBAR_ACTION, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert!(st.feeds.is_empty());
        let t_no_feeds = build_semantic_tree(&st);
        t_no_feeds.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_eq!(
            t_no_feeds.find(NODE_BTN_SIDEBAR_ACTION).unwrap().label,
            "Restore Sample Feeds"
        );

        // Restore built-in sample feeds via semantic act
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SIDEBAR_ACTION, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.feeds.len(), 5);
        let t_restored = build_semantic_tree(&st);
        t_restored.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }
}
