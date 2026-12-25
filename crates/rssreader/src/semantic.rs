//! Pure, host-testable OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT`
//! action dispatcher for FreeModOS RSS Reader (`no_std + alloc`, zero-float).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_CHECKED, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

use crate::engine::{FilterMode, FocusPane, InputFocus, ReaderState, SidebarView};
use crate::layout::Layout;
use crate::samples::QUICK_PRESET_FEEDS;

// --- Stable, readable node IDs ---------------------------------------------------------------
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

// 120..139: Readable outputs, article content, metadata, URL, tags, and status readouts
pub const NODE_LIST_SUMMARY: u32 = 120;
pub const NODE_READER_TITLE: u32 = 121;
pub const NODE_READER_META: u32 = 122;
pub const NODE_READER_BODY: u32 = 123;
pub const NODE_READER_LINK: u32 = 124;
pub const NODE_READER_TAGS: u32 = 125;
pub const NODE_STATUS_TEXT: u32 = 130;
pub const NODE_SYNC_STATUS: u32 = 131;
pub const NODE_SUBSCRIPTIONS_INFO: u32 = 132;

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

fn visible_article_slots(state: &ReaderState, lo: &Layout, vis_ids: &[u64]) -> Vec<(usize, u64, Rect)> {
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

/// Builds a complete, deterministic, bounded `SemanticTree` from the exact painted layout.
pub fn build_semantic_tree(state: &ReaderState) -> SemanticTree {
    let lo = Layout::compute(state.show_add_bar);
    let vis_ids = state.visible_article_ids();
    let mut tree = SemanticTree::new();

    // 1. Toolbar controls
    tree.button(NODE_BTN_REFRESH, lo.btn_refresh, "Refresh Feed", true, false);
    tree.button(
        NODE_BTN_ADD_FEED,
        lo.btn_add_feed,
        "Add Feed",
        true,
        state.show_add_bar,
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

    // 3. Sidebar smart view tabs (with counts exposed in value)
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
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

    // Visible subscribed feeds
    for (slot, (feed_idx, rect)) in visible_feed_slots(state, &lo).into_iter().enumerate() {
        if let Some(feed) = state.feeds.get(feed_idx) {
            let unread = state.unread_for_feed(feed.id);
            let label = format!("Feed: {}", feed.title);
            let val = format!("{} unread | {}", unread, feed.format.label());
            let selected = state.view == SidebarView::Feed(feed.id);
            tree.list_item(NODE_FEED_BASE + slot as u32, rect, &label, &val, selected);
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

    // 4. Article list header, filter tabs, and visible article cards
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
            tree.list_item(
                NODE_ARTICLE_BASE + slot as u32,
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

        // Star & Read toggle checkboxes (also support Invoke!)
        let mut star_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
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

        let mut read_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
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
        tree.document(
            NODE_READER_BODY,
            body_doc_rect,
            "Article Content",
            excerpt,
            reader_focused,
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
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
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

/// Applies a direct semantic action (`OP_SEMANTIC_ACT`) to `ReaderState` and returns the
/// protocol outcome plus any bare-metal OS side-effect to run after replying.
pub fn apply_semantic_act(
    state: &mut ReaderState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    let lo = Layout::compute(state.show_add_bar);

    match node_id {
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
    use app_semantic::ST_INTERACTIVE;

    #[test]
    fn semantic_tree_is_valid_across_default_and_alternate_states() {
        let mut st = ReaderState::with_samples();

        // 1. Default state
        let t_default = build_semantic_tree(&st);
        t_default.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t_default.len() >= 25);
        assert!(t_default.find(NODE_READER_TITLE).is_some());
        assert!(t_default.find(NODE_READER_BODY).is_some());
        assert!(t_default.find(NODE_STATUS_TEXT).is_some());
        assert!(t_default.find(NODE_INPUT_ADD_URL).is_none());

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
        t_add.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t_add.find(NODE_INPUT_ADD_URL).is_some());
        assert!(t_add.find(NODE_BTN_ADD_SUBMIT).is_some());
        assert_ne!(t_default.fingerprint(), t_add.fingerprint());

        // 3. Specific feed selected state
        st.show_add_bar = false;
        let fid = st.feeds[1].id;
        st.select_view(SidebarView::Feed(fid));
        let t_feed = build_semantic_tree(&st);
        t_feed.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(
            t_feed.find(NODE_BTN_SIDEBAR_ACTION).unwrap().label,
            "Unsubscribe Feed"
        );

        // 4. Empty search results state
        st.set_search_query("zzzz-no-such-article-999");
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid(WIDTH as i32, HEIGHT as i32);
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
        t_filtered.assert_valid(WIDTH as i32, HEIGHT as i32);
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
        // Ensure initial_starred check didn't warn unused
        let _ = initial_starred;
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
        t_scrolled.assert_valid(WIDTH as i32, HEIGHT as i32);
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
        t_no_feeds.assert_valid(WIDTH as i32, HEIGHT as i32);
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
        t_restored.assert_valid(WIDTH as i32, HEIGHT as i32);
    }
}
