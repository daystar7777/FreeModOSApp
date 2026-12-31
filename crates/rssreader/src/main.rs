//! Native FreeModOS `uitk` RSS 2.0 & Atom 1.0 Feed Reader (`no_std + alloc`, zero-float).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod samples;
mod semantic;
mod xml;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        NID_APP_CTL,
    };
    use fetch::http::{parse_response_head, parse_url, resolve_redirect, ChunkedDecoder};
    use fetch::net::NetClient;
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        desktop_theme, fonts, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
    };
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        truncate_to_width, wrap_article_body, wrap_single_paragraph, Article, FilterMode,
        FocusPane, InputFocus, ReaderState, SidebarView, StyledLineKind, SyncBadge,
    };
    use crate::layout::{
        HitTarget, Layout, Pane, CARD_STEP, FEED_ROW_STEP, HEIGHT, WIDTH, WIN_X, WIN_Y,
    };
    use crate::samples::QUICK_PRESET_FEEDS;
    use crate::semantic::{
        apply_semantic_act, build_semantic_tree, merge_semantic_log, SemanticEffect,
        NODE_ARTICLES_SCROLL, NODE_ARTICLE_BASE, NODE_BTN_ADD_CANCEL, NODE_BTN_ADD_FEED,
        NODE_BTN_ADD_SUBMIT, NODE_BTN_EXPORT_OPML, NODE_BTN_IMPORT_OPML, NODE_BTN_MARK_ALL_READ,
        NODE_BTN_PRESET_BASE, NODE_BTN_READER_COPY, NODE_BTN_READER_NEXT, NODE_BTN_READER_PREV,
        NODE_BTN_READER_READ, NODE_BTN_READER_STAR, NODE_BTN_REFRESH, NODE_BTN_SEARCH_CLEAR,
        NODE_BTN_SIDEBAR_ACTION, NODE_FEEDS_SCROLL, NODE_FEED_BASE, NODE_FILTER_ALL,
        NODE_INPUT_ADD_URL, NODE_INPUT_SEARCH, NODE_READER_BODY, NODE_VIEW_ALL,
    };
    use crate::xml::parse_feed_xml;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    const APPDATA_ROOT: &str = "/home/.appdata";
    const APPDATA_DIR: &str = "/home/.appdata/rssreader";
    const STATE_FILE: &str = "/home/.appdata/rssreader/state.db";
    const STATE_TMP: &str = "/home/.appdata/rssreader/state.tmp";
    const OPML_FILE: &str = "/home/.appdata/rssreader/subscriptions.opml";
    const OPML_FALLBACK: &str = "/home/subscriptions.opml";
    const MAX_LOCAL_FILE: usize = 512 * 1024;
    const MAX_FEED_BYTES: usize = 512 * 1024;
    const NET_TIMEOUT_NS: u64 = 5_000_000_000;

    const AMBER_BRIGHT: Color = Color::rgb(245, 158, 11);
    const AMBER_DEEP: Color = Color::rgb(217, 119, 6);
    const GOLD_STAR: Color = Color::rgb(251, 191, 36);
    const EMERALD: Color = Color::rgb(52, 211, 153);
    const WHITE: Color = Color::rgb(255, 255, 255);

    struct PaletteColors {
        bar: Color,
        surface: Color,
        raised: Color,
        inset: Color,
        line: Color,
        text: Color,
        muted: Color,
        accent: Color,
        selection: Color,
        on_selection: Color,
        danger: Color,
        is_light: bool,
    }

    impl PaletteColors {
        fn current() -> Self {
            let theme = desktop_theme();
            let p = theme.palette();
            let c = Color::from_xrgb_u32;
            let surf = c(p.surface);
            let luma = (surf.r as u32) * 3 + (surf.g as u32) * 6 + (surf.b as u32);
            Self {
                bar: c(p.bar),
                surface: surf,
                raised: c(p.raised),
                inset: c(p.inset),
                line: c(p.line),
                text: c(p.text),
                muted: c(p.muted),
                accent: c(p.accent),
                selection: c(p.selection),
                on_selection: c(p.on_selection),
                danger: c(p.danger),
                is_light: luma > 1280,
            }
        }
    }

    struct RssApp {
        state: ReaderState,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
        drag: Option<(i32, i32)>,
        last_mouse: (i32, i32),
        last_reader_max_scroll: i32,
        semantic_hash: u64,
    }

    impl RssApp {
        fn new() -> Self {
            let ts = now_ms();
            let (mut state, restored) = match load_persisted_state() {
                Some(st) => (st, true),
                None => (ReaderState::with_samples(), false),
            };
            if restored {
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "state.load",
                    STATE_FILE,
                    &format!("{} feeds {} arts", state.feeds.len(), state.articles.len()),
                );
            }
            state.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "rssreader",
                &format!("feeds={} unread={}", state.feeds.len(), state.unread_total()),
            );
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                last_mouse: (0, 0),
                last_reader_max_scroll: 0,
                semantic_hash: 0,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "rssreader",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn execute_semantic_effect(
            &mut self,
            eff: SemanticEffect,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            match eff {
                SemanticEffect::None => {}
                SemanticEffect::Persist => self.save(LogActor::Agent),
                SemanticEffect::RefreshActiveFeed => self.refresh_active_feed(client, win, font, LogActor::Agent),
                SemanticEffect::FetchFeed(fid, is_new) => {
                    self.fetch_and_merge_feed(fid, client, win, font);
                    if !is_new && self.state.sync_badge == SyncBadge::Offline {
                        self.state.status_msg =
                            String::from("Already subscribed • offline mode (using local cache)");
                    }
                    self.save(LogActor::Agent);
                }
                SemanticEffect::ExportOpml => self.do_export_opml(LogActor::Agent),
                SemanticEffect::ImportOpml => self.do_import_opml(LogActor::Agent),
                SemanticEffect::CopySelectedLink => self.copy_selected_link(client, LogActor::Agent),
            }
        }

        fn layout(&self) -> Layout {
            Layout::compute(self.state.show_add_bar)
        }

        fn save(&mut self, actor: LogActor) {
            let ts = now_ms();
            let serialized = self.state.serialize_state();
            match write_file_atomic(STATE_FILE, STATE_TMP, serialized.as_bytes()) {
                Ok(()) => {
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "state.save",
                        STATE_FILE,
                        &format!("{}B {} feeds", serialized.len(), self.state.feeds.len()),
                    );
                }
                Err(_) => {
                    self.state.sem_log.log_error(
                        ts,
                        0,
                        "state.save",
                        STATE_FILE,
                        "atomic write failed",
                    );
                }
            }
        }

        fn hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let lo = self.layout();
            let vis_count = self.state.visible_article_ids().len();
            let has_feed = matches!(self.state.view, SidebarView::Feed(_));
            let has_article = self.state.selected_article().is_some();
            lo.hit_test(
                x,
                y,
                self.state.feeds.len(),
                self.state.sidebar_scroll,
                vis_count,
                self.state.list_scroll,
                has_feed,
                has_article,
            )
        }

        fn clamp_scrolls(&mut self, lo: &Layout, visible_articles: usize) {
            let max_sb = ((self.state.feeds.len() as i32) * FEED_ROW_STEP
                - lo.feeds_viewport.height()
                + 8)
            .max(0);
            self.state.sidebar_scroll = self.state.sidebar_scroll.clamp(0, max_sb);

            let max_list =
                ((visible_articles as i32) * CARD_STEP - lo.cards_viewport.height() + 12).max(0);
            self.state.list_scroll = self.state.list_scroll.clamp(0, max_list);

            self.state.reader_scroll = self
                .state
                .reader_scroll
                .clamp(0, self.last_reader_max_scroll.max(0));
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            let lo = self.layout();
            let steps = if wheel.abs() >= 60 {
                wheel / 40
            } else {
                wheel * 2
            };
            if steps == 0 {
                return false;
            }
            let delta = -steps * 22;
            let vis_count = self.state.visible_article_ids().len();
            let (nid, target_name) = match lo.pane_at(x, y) {
                Some(Pane::Sidebar) => {
                    self.state.sidebar_scroll += delta;
                    (NODE_FEEDS_SCROLL, "Subscribed Feeds")
                }
                Some(Pane::ArticleList) => {
                    self.state.list_scroll += delta;
                    (NODE_ARTICLES_SCROLL, "Articles Scroll Area")
                }
                Some(Pane::Reader) => {
                    self.state.reader_scroll += delta;
                    (NODE_READER_BODY, "Article Content")
                }
                None => return false,
            };
            self.clamp_scrolls(&lo, vis_count);
            self.state.sem_log.log_human(
                now_ms(),
                nid,
                "wheel.scroll",
                target_name,
                &format!("dy={}", delta),
            );
            true
        }

        fn handle_click(
            &mut self,
            target: HitTarget,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) -> bool {
            let ts = now_ms();
            match target {
                HitTarget::BtnRefresh => {
                    self.state.input_focus = InputFocus::None;
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_REFRESH, "refresh", "Feed", "clicked");
                    self.refresh_active_feed(client, win, font, LogActor::Human);
                    true
                }
                HitTarget::BtnAddFeed => {
                    self.state.show_add_bar = !self.state.show_add_bar;
                    if self.state.show_add_bar {
                        self.state.input_focus = InputFocus::AddUrl;
                        self.state.status_msg =
                            String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset");
                    } else {
                        self.state.input_focus = InputFocus::None;
                        self.state.status_msg = String::from("Closed add feed bar");
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_ADD_FEED,
                        "toggle",
                        "Add Feed",
                        if self.state.show_add_bar { "open" } else { "close" },
                    );
                    true
                }
                HitTarget::BtnMarkAllRead => {
                    self.state.input_focus = InputFocus::None;
                    self.state.mark_current_view_read();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_MARK_ALL_READ,
                        "mark_all_read",
                        "Article List",
                        &self.state.status_msg,
                    );
                    self.save(LogActor::Human);
                    true
                }
                HitTarget::BtnExportOpml => {
                    self.state.input_focus = InputFocus::None;
                    self.do_export_opml(LogActor::Human);
                    true
                }
                HitTarget::BtnImportOpml => {
                    self.state.input_focus = InputFocus::None;
                    self.do_import_opml(LogActor::Human);
                    true
                }
                HitTarget::SearchInput => {
                    self.state.input_focus = InputFocus::Search;
                    self.state.status_msg =
                        String::from("Search focused: type to filter articles, Esc to cancel");
                    self.state
                        .sem_log
                        .log_human(ts, NODE_INPUT_SEARCH, "focus", "Search", "editing");
                    true
                }
                HitTarget::SearchClear => {
                    self.state.set_search_query("");
                    self.state.input_focus = InputFocus::None;
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_SEARCH_CLEAR, "search.clear", "Search", "cleared");
                    true
                }
                HitTarget::AddUrlInput => {
                    self.state.input_focus = InputFocus::AddUrl;
                    self.state
                        .sem_log
                        .log_human(ts, NODE_INPUT_ADD_URL, "focus", "Feed URL", "editing");
                    true
                }
                HitTarget::AddSubmit => {
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_ADD_SUBMIT, "feed.subscribe", "Add Feed", "submit");
                    self.submit_add_feed(client, win, font);
                    true
                }
                HitTarget::AddCancel => {
                    self.state.show_add_bar = false;
                    self.state.input_focus = InputFocus::None;
                    self.state.status_msg = String::from("Cancelled adding feed");
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_ADD_CANCEL, "addbar.cancel", "Add Feed", "closed");
                    true
                }
                HitTarget::AddPreset(idx) => {
                    if let Some(&(name, url)) = QUICK_PRESET_FEEDS.get(idx) {
                        self.state.add_url_input = url.to_string();
                        self.state.input_focus = InputFocus::AddUrl;
                        self.state.status_msg =
                            format!("Preset selected: {} (click Subscribe or press Enter)", name);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_PRESET_BASE + idx as u32,
                            "feed.preset",
                            name,
                            url,
                        );
                    }
                    true
                }
                HitTarget::SmartView(idx) => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Sidebar;
                    let view = match idx {
                        0 => SidebarView::All,
                        1 => SidebarView::Unread,
                        _ => SidebarView::Starred,
                    };
                    self.state.select_view(view);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_VIEW_ALL + idx as u32,
                        "view.select",
                        &self.state.active_view_title(),
                        &self.state.status_msg,
                    );
                    true
                }
                HitTarget::FeedRow(idx) => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Sidebar;
                    if let Some(feed) = self.state.feeds.get(idx) {
                        let fid = feed.id;
                        let title = feed.title.clone();
                        let fmt = feed.format.label();
                        self.state.select_view(SidebarView::Feed(fid));
                        self.state.status_msg = format!("{} ({})", title, fmt);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_FEED_BASE + (idx as u32).min(15),
                            "feed.select",
                            &title,
                            fmt,
                        );
                    }
                    true
                }
                HitTarget::SidebarRemoveFeed => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Sidebar;
                    if let Some(removed) = self.state.remove_selected_feed() {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_SIDEBAR_ACTION,
                            "feed.remove",
                            &removed,
                            "unsubscribed",
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
                HitTarget::SidebarRestoreSamples => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Sidebar;
                    let before = self.state.feeds.len();
                    self.state.load_built_in_samples();
                    let added = self.state.feeds.len().saturating_sub(before);
                    self.state.ensure_valid_selection();
                    self.state.status_msg = if added > 0 {
                        format!("Restored {} built-in sample feed(s)", added)
                    } else {
                        String::from("All 5 built-in sample feeds are already present")
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_SIDEBAR_ACTION,
                        "feed.restore",
                        "Samples",
                        &format!("added={}", added),
                    );
                    self.save(LogActor::Human);
                    true
                }
                HitTarget::FilterTab(idx) => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::ArticleList;
                    let filter = match idx {
                        0 => FilterMode::All,
                        1 => FilterMode::Unread,
                        _ => FilterMode::Starred,
                    };
                    self.state.select_filter(filter);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_FILTER_ALL + idx as u32,
                        "filter.select",
                        "Article List",
                        &self.state.status_msg,
                    );
                    true
                }
                HitTarget::ArticleCard(vis_idx) => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::ArticleList;
                    self.state.select_article_by_visible_index(vis_idx, true);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_ARTICLE_BASE + (vis_idx as u32).min(11),
                        "article.select",
                        "Article",
                        &self.state.status_msg,
                    );
                    self.save(LogActor::Human);
                    true
                }
                HitTarget::ArticleStar(vis_idx) => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::ArticleList;
                    let vis = self.state.visible_article_ids();
                    if let Some(&aid) = vis.get(vis_idx) {
                        self.state.toggle_star(aid);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_STAR,
                            "article.star",
                            &format!("id={}", aid),
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
                HitTarget::ReaderStar => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Reader;
                    if self.state.toggle_star_selected().is_some() {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_STAR,
                            "article.star",
                            "Reader",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
                HitTarget::ReaderToggleRead => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Reader;
                    if self.state.toggle_read_selected().is_some() {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_READ,
                            "article.read",
                            "Reader",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
                HitTarget::ReaderCopyLink => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::Reader;
                    self.copy_selected_link(client, LogActor::Human);
                    true
                }
                HitTarget::ReaderPrev => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::ArticleList;
                    if self.state.step_article(-1) {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_PREV,
                            "article.prev",
                            "Reader",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
                HitTarget::ReaderNext => {
                    self.state.input_focus = InputFocus::None;
                    self.state.focus_pane = FocusPane::ArticleList;
                    if self.state.step_article(1) {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_NEXT,
                            "article.next",
                            "Reader",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                    }
                    true
                }
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if vk == VK_TAB && !ctrl {
                self.state.cycle_focus(shift);
                return true;
            }

            if vk == VK_ESCAPE {
                if self.state.show_add_bar {
                    self.state.show_add_bar = false;
                    self.state.input_focus = InputFocus::None;
                    self.state.status_msg = String::from("Cancelled adding feed");
                    return true;
                }
                if self.state.input_focus != InputFocus::None {
                    self.state.input_focus = InputFocus::None;
                    self.state.status_msg =
                        format!("Focus: {}", self.state.focus_pane.label());
                    return true;
                }
                if !self.state.search_query.is_empty() {
                    self.state.set_search_query("");
                    return true;
                }
                return false;
            }

            // Global Ctrl shortcuts
            if ctrl {
                match vk {
                    0x46 => {
                        // Ctrl+F -> Search
                        self.state.input_focus = InputFocus::Search;
                        self.state.status_msg =
                            String::from("Search focused: type to filter articles, Esc to cancel");
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N -> Add Feed
                        self.state.show_add_bar = true;
                        self.state.input_focus = InputFocus::AddUrl;
                        self.state.status_msg =
                            String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset");
                        return true;
                    }
                    0x53 => {
                        // Ctrl+S -> Save local state cache immediately
                        self.save(LogActor::Human);
                        self.state.status_msg =
                            String::from("Saved feeds & reading state to local cache");
                        return true;
                    }
                    0x45 => {
                        // Ctrl+E -> Export OPML
                        self.do_export_opml(LogActor::Human);
                        return true;
                    }
                    0x49 => {
                        // Ctrl+I -> Import OPML
                        self.do_import_opml(LogActor::Human);
                        return true;
                    }
                    0x52 => {
                        // Ctrl+R -> Refresh
                        self.refresh_active_feed(client, win, font, LogActor::Human);
                        return true;
                    }
                    0x43 if self.state.input_focus == InputFocus::None => {
                        // Ctrl+C -> Copy article link
                        self.copy_selected_link(client, LogActor::Human);
                        return true;
                    }
                    0x56 if self.state.input_focus != InputFocus::None => {
                        // Ctrl+V -> Paste into active text input
                        if let Some(clip) = client.clipboard_get_text() {
                            let clean: String = clip
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(200)
                                .collect();
                            match self.state.input_focus {
                                InputFocus::Search => {
                                    let mut next = self.state.search_query.clone();
                                    next.push_str(&clean);
                                    self.state.set_search_query(&next);
                                }
                                InputFocus::AddUrl => {
                                    let mut next = self.state.add_url_input.clone();
                                    next.push_str(&clean);
                                    self.state.set_add_url_input(&next);
                                }
                                InputFocus::None => {}
                            }
                            return true;
                        }
                        return false;
                    }
                    0x55 if self.state.input_focus != InputFocus::None => {
                        // Ctrl+U -> Clear active input
                        match self.state.input_focus {
                            InputFocus::Search => self.state.set_search_query(""),
                            InputFocus::AddUrl => self.state.set_add_url_input(""),
                            InputFocus::None => {}
                        }
                        return true;
                    }
                    _ => return false,
                }
            }

            // Text input mode (Search or Add URL)
            if self.state.input_focus != InputFocus::None {
                match vk {
                    VK_BACK => {
                        match self.state.input_focus {
                            InputFocus::Search => {
                                let mut next = self.state.search_query.clone();
                                next.pop();
                                self.state.set_search_query(&next);
                            }
                            InputFocus::AddUrl => {
                                let mut next = self.state.add_url_input.clone();
                                next.pop();
                                self.state.set_add_url_input(&next);
                            }
                            InputFocus::None => {}
                        }
                        return true;
                    }
                    VK_RETURN => {
                        match self.state.input_focus {
                            InputFocus::AddUrl => self.submit_add_feed(client, win, font),
                            InputFocus::Search => {
                                self.state.input_focus = InputFocus::None;
                                self.state.focus_pane = FocusPane::ArticleList;
                                self.state.ensure_valid_selection();
                                let count = self.state.visible_article_ids().len();
                                self.state.status_msg = if self.state.search_query.trim().is_empty() {
                                    String::from("Focus: Article List")
                                } else {
                                    format!(
                                        "Filter applied: {} matching article{}",
                                        count,
                                        if count == 1 { "" } else { "s" }
                                    )
                                };
                            }
                            InputFocus::None => {}
                        }
                        return true;
                    }
                    _ => {
                        if let Some(b) = vk_to_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&b) {
                                let ch = b as char;
                                match self.state.input_focus {
                                    InputFocus::Search => {
                                        if self.state.search_query.len() < 80 {
                                            let mut next = self.state.search_query.clone();
                                            next.push(ch);
                                            self.state.set_search_query(&next);
                                        }
                                    }
                                    InputFocus::AddUrl => {
                                        if self.state.add_url_input.len() < 240 {
                                            let mut next = self.state.add_url_input.clone();
                                            next.push(ch);
                                            self.state.set_add_url_input(&next);
                                        }
                                    }
                                    InputFocus::None => {}
                                }
                                return true;
                            }
                        }
                        return false;
                    }
                }
            }

            // Navigation & reader shortcuts (pane-aware arrows + universal J/K/M/S/R shortcuts)
            let ts = now_ms();
            match vk {
                VK_DOWN => {
                    match self.state.focus_pane {
                        FocusPane::Sidebar => self.state.step_sidebar_feed(1),
                        FocusPane::Reader => {
                            self.state.reader_scroll = (self.state.reader_scroll + 42)
                                .min(self.last_reader_max_scroll.max(0));
                        }
                        FocusPane::ArticleList => {
                            if self.state.step_article(1) {
                                self.save(LogActor::Human);
                            }
                        }
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_ARTICLES_SCROLL,
                        "key.down",
                        self.state.focus_pane.label(),
                        &self.state.status_msg,
                    );
                    return true;
                }
                VK_UP => {
                    match self.state.focus_pane {
                        FocusPane::Sidebar => self.state.step_sidebar_feed(-1),
                        FocusPane::Reader => {
                            self.state.reader_scroll = (self.state.reader_scroll - 42).max(0);
                        }
                        FocusPane::ArticleList => {
                            if self.state.step_article(-1) {
                                self.save(LogActor::Human);
                            }
                        }
                    }
                    self.state.sem_log.log_human(
                        ts,
                        NODE_ARTICLES_SCROLL,
                        "key.up",
                        self.state.focus_pane.label(),
                        &self.state.status_msg,
                    );
                    return true;
                }
                VK_HOME => {
                    match self.state.focus_pane {
                        FocusPane::Sidebar => self.state.select_view(SidebarView::All),
                        FocusPane::Reader => self.state.reader_scroll = 0,
                        FocusPane::ArticleList => {
                            if self.state.select_article_by_visible_index(0, true) {
                                self.save(LogActor::Human);
                            }
                        }
                    }
                    return true;
                }
                VK_END => {
                    match self.state.focus_pane {
                        FocusPane::Sidebar => {
                            if let Some(last_feed) = self.state.feeds.last() {
                                let fid = last_feed.id;
                                self.state.select_view(SidebarView::Feed(fid));
                            }
                        }
                        FocusPane::Reader => {
                            self.state.reader_scroll = self.last_reader_max_scroll.max(0);
                        }
                        FocusPane::ArticleList => {
                            let len = self.state.visible_article_ids().len();
                            if len > 0 && self.state.select_article_by_visible_index(len - 1, true)
                            {
                                self.save(LogActor::Human);
                            }
                        }
                    }
                    return true;
                }
                VK_RETURN => {
                    match self.state.focus_pane {
                        FocusPane::Sidebar => {
                            self.state.focus_pane = FocusPane::ArticleList;
                            self.state.status_msg = String::from("Focus: Article List");
                        }
                        FocusPane::ArticleList => {
                            if let Some(aid) = self.state.selected_article_id {
                                self.state.select_article(aid, true);
                                self.save(LogActor::Human);
                            }
                            self.state.focus_pane = FocusPane::Reader;
                            self.state.status_msg =
                                String::from("Focus: Reader (Up/Down or Space scrolls article)");
                        }
                        FocusPane::Reader => {
                            self.state.reader_scroll = (self.state.reader_scroll + 140)
                                .min(self.last_reader_max_scroll.max(0));
                        }
                    }
                    return true;
                }
                VK_RIGHT => {
                    if self.state.focus_pane == FocusPane::Reader {
                        if self.state.step_article(1) {
                            self.save(LogActor::Human);
                        }
                    } else {
                        self.state.step_sidebar_feed(1);
                    }
                    return true;
                }
                VK_LEFT => {
                    if self.state.focus_pane == FocusPane::Reader {
                        if self.state.step_article(-1) {
                            self.save(LogActor::Human);
                        }
                    } else {
                        self.state.step_sidebar_feed(-1);
                    }
                    return true;
                }
                VK_NEXT | VK_SPACE => {
                    self.state.reader_scroll = (self.state.reader_scroll + 140)
                        .min(self.last_reader_max_scroll.max(0));
                    self.state.sem_log.log_human(
                        ts,
                        NODE_READER_BODY,
                        "key.scroll",
                        "Article Content",
                        &format!("y={}", self.state.reader_scroll),
                    );
                    return true;
                }
                VK_PRIOR => {
                    self.state.reader_scroll = (self.state.reader_scroll - 140).max(0);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_READER_BODY,
                        "key.scroll",
                        "Article Content",
                        &format!("y={}", self.state.reader_scroll),
                    );
                    return true;
                }
                VK_DELETE => {
                    if let Some(removed) = self.state.remove_selected_feed() {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_SIDEBAR_ACTION,
                            "key.feed_remove",
                            &removed,
                            "unsubscribed",
                        );
                        self.save(LogActor::Human);
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            if let Some(b) = vk_to_ascii(vk, mods) {
                match b {
                    b'j' | b'J' => {
                        if self.state.step_article(1) {
                            self.state.sem_log.log_human(
                                ts,
                                NODE_BTN_READER_NEXT,
                                "key.next",
                                "Article",
                                &self.state.status_msg,
                            );
                            self.save(LogActor::Human);
                        }
                        return true;
                    }
                    b'k' | b'K' => {
                        if self.state.step_article(-1) {
                            self.state.sem_log.log_human(
                                ts,
                                NODE_BTN_READER_PREV,
                                "key.prev",
                                "Article",
                                &self.state.status_msg,
                            );
                            self.save(LogActor::Human);
                        }
                        return true;
                    }
                    b's' | b'S' => {
                        if self.state.toggle_star_selected().is_some() {
                            self.state.sem_log.log_human(
                                ts,
                                NODE_BTN_READER_STAR,
                                "key.star",
                                "Article",
                                &self.state.status_msg,
                            );
                            self.save(LogActor::Human);
                        }
                        return true;
                    }
                    b'm' | b'M' => {
                        if self.state.toggle_read_selected().is_some() {
                            self.state.sem_log.log_human(
                                ts,
                                NODE_BTN_READER_READ,
                                "key.read",
                                "Article",
                                &self.state.status_msg,
                            );
                            self.save(LogActor::Human);
                        }
                        return true;
                    }
                    b'a' if shift => {
                        self.state.mark_current_view_read();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_MARK_ALL_READ,
                            "key.mark_all_read",
                            "View",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                        return true;
                    }
                    b'A' => {
                        self.state.mark_current_view_read();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_MARK_ALL_READ,
                            "key.mark_all_read",
                            "View",
                            &self.state.status_msg,
                        );
                        self.save(LogActor::Human);
                        return true;
                    }
                    b'r' | b'R' => {
                        self.refresh_active_feed(client, win, font, LogActor::Human);
                        return true;
                    }
                    b'n' | b'N' => {
                        self.state.show_add_bar = true;
                        self.state.input_focus = InputFocus::AddUrl;
                        self.state.status_msg =
                            String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset");
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_ADD_FEED,
                            "key.add_feed",
                            "Add Feed",
                            "open",
                        );
                        return true;
                    }
                    b'/' => {
                        self.state.input_focus = InputFocus::Search;
                        self.state.status_msg =
                            String::from("Search focused: type to filter articles, Esc to cancel");
                        self.state
                            .sem_log
                            .log_human(ts, NODE_INPUT_SEARCH, "key.search", "Search", "focus");
                        return true;
                    }
                    b'e' | b'E' => {
                        self.do_export_opml(LogActor::Human);
                        return true;
                    }
                    b'i' | b'I' => {
                        self.do_import_opml(LogActor::Human);
                        return true;
                    }
                    b'c' | b'C' => {
                        self.copy_selected_link(client, LogActor::Human);
                        return true;
                    }
                    b'[' => {
                        self.state.step_sidebar_feed(-1);
                        return true;
                    }
                    b']' => {
                        self.state.step_sidebar_feed(1);
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }

        fn copy_selected_link(&mut self, client: &mut GuiClient, actor: LogActor) {
            let ts = now_ms();
            if let Some(art) = self.state.selected_article() {
                let link = art.link.clone();
                if client.clipboard_set_text(&link).is_ok() {
                    self.state.status_msg = format!("Copied link: {}", link);
                    if actor == LogActor::Human {
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_READER_COPY,
                            "clipboard.copy",
                            "Article URL",
                            &link,
                        );
                    }
                } else {
                    self.state.status_msg = String::from("Could not access clipboard");
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_READER_COPY,
                        "clipboard.copy",
                        "Article URL",
                        "clipboard unavailable",
                    );
                }
            }
        }

        fn do_export_opml(&mut self, actor: LogActor) {
            let ts = now_ms();
            let xml = self.state.export_opml_xml();
            ensure_appdata_dir();
            match write_file_atomic(OPML_FILE, "/home/.appdata/rssreader/subscriptions.tmp", xml.as_bytes()) {
                Ok(()) => {
                    self.state.status_msg = format!(
                        "Exported {} feeds to {}",
                        self.state.feeds.len(),
                        OPML_FILE
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "opml.export",
                        OPML_FILE,
                        &format!("{} feeds {}B", self.state.feeds.len(), xml.len()),
                    );
                }
                Err(_) => {
                    self.state.status_msg =
                        String::from("Export failed: could not write OPML file");
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_EXPORT_OPML,
                        "opml.export",
                        OPML_FILE,
                        "write failed",
                    );
                }
            }
        }

        fn do_import_opml(&mut self, actor: LogActor) {
            let ts = now_ms();
            let raw = read_file_bounded(OPML_FILE, MAX_LOCAL_FILE)
                .or_else(|| read_file_bounded(OPML_FALLBACK, MAX_LOCAL_FILE));
            let Some(bytes) = raw else {
                self.state.status_msg = format!(
                    "No OPML file found at {} (export first or place one there)",
                    OPML_FILE
                );
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_IMPORT_OPML,
                    "opml.import",
                    OPML_FILE,
                    "file not found",
                );
                return;
            };
            let text = String::from_utf8_lossy(&bytes);
            let (added, found) = self.state.import_opml_xml(&text);
            if found == 0 {
                self.state.status_msg = String::from("OPML file contained no feed URLs");
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_IMPORT_OPML,
                    "opml.import",
                    OPML_FILE,
                    "no feed urls found",
                );
            } else {
                self.state.status_msg = format!(
                    "OPML import: {} new feed(s) added ({} total in file)",
                    added, found
                );
                self.state.sem_log.log_file(
                    ts,
                    actor,
                    "opml.import",
                    OPML_FILE,
                    &format!("+{} of {}", added, found),
                );
                self.save(actor);
            }
        }

        fn submit_add_feed(
            &mut self,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            let raw = self.state.add_url_input.clone();
            let (fid, is_new) = match self.state.add_or_get_subscription(&raw, None, None) {
                Ok(v) => v,
                Err(err) => {
                    self.state.status_msg = err.to_string();
                    self.state.sem_log.log_error(
                        now_ms(),
                        NODE_INPUT_ADD_URL,
                        "feed.add",
                        &raw,
                        err,
                    );
                    return;
                }
            };
            self.state.add_url_input.clear();
            self.state.show_add_bar = false;
            self.state.input_focus = InputFocus::None;
            self.state.select_view(SidebarView::Feed(fid));

            // Immediately attempt a bounded 5-second fetch because user explicitly clicked Subscribe
            self.fetch_and_merge_feed(fid, client, win, font);
            if !is_new && self.state.sync_badge == SyncBadge::Offline {
                self.state.status_msg =
                    String::from("Already subscribed • offline mode (using local cache)");
            }
            self.save(LogActor::Human);
        }

        fn refresh_active_feed(
            &mut self,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
            actor: LogActor,
        ) {
            let target_fid = match self.state.view {
                SidebarView::Feed(fid) => Some(fid),
                _ => self
                    .state
                    .selected_article()
                    .map(|a| a.feed_id)
                    .or_else(|| self.state.feeds.first().map(|f| f.id)),
            };
            let Some(fid) = target_fid else {
                self.state.status_msg = String::from("No subscribed feeds to refresh");
                return;
            };
            self.fetch_and_merge_feed(fid, client, win, font);
            self.save(actor);
        }

        fn fetch_and_merge_feed(
            &mut self,
            feed_id: u64,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            let ts = now_ms();
            let Some((url, title)) = self
                .state
                .feed_by_id(feed_id)
                .map(|f| (f.url.clone(), f.title.clone()))
            else {
                return;
            };

            self.state.sync_badge = SyncBadge::Syncing;
            self.state.status_msg = format!("Syncing {} (5s timeout)...", title);
            self.state
                .sem_log
                .log_net(ts, "feed.fetch", &title, &url);
            self.draw(client, win, font);

            match fetch_url_bounded(&url, NET_TIMEOUT_NS) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    match parse_feed_xml(&text, &url) {
                        Ok(parsed) => {
                            let fmt = parsed.format.label();
                            let added = self.state.merge_parsed_feed(feed_id, parsed);
                            self.state.ensure_valid_selection();
                            self.state.sync_badge = SyncBadge::Synced;
                            self.state.status_msg = format!(
                                "Synced {} ({}) • +{} new article{}",
                                title,
                                fmt,
                                added,
                                if added == 1 { "" } else { "s" }
                            );
                            self.state.sem_log.log_net(
                                now_ms(),
                                "feed.synced",
                                &title,
                                &format!("{} +{} items", fmt, added),
                            );
                        }
                        Err(e) => {
                            if let Some(f) = self.state.feed_by_id_mut(feed_id) {
                                f.last_sync_note = String::from("XML parse error");
                            }
                            self.state.sync_badge = SyncBadge::Offline;
                            self.state.status_msg = format!("Parse error for {}: {}", title, e);
                            self.state.sem_log.log_error(
                                now_ms(),
                                NODE_BTN_REFRESH,
                                "feed.parse",
                                &title,
                                e,
                            );
                        }
                    }
                }
                Err(err) => {
                    if let Some(f) = self.state.feed_by_id_mut(feed_id) {
                        f.last_sync_note = String::from("Offline cache");
                    }
                    self.state.sync_badge = SyncBadge::Offline;
                    self.state.status_msg =
                        format!("Offline ({}) • showing cached articles", err);
                    self.state.sem_log.log_error(
                        now_ms(),
                        NODE_BTN_REFRESH,
                        "feed.fetch",
                        &title,
                        err,
                    );
                }
            }
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let pal = PaletteColors::current();
            let lo = self.layout();
            let vis_ids = self.state.visible_article_ids();
            self.clamp_scrolls(&lo, vis_ids.len());

            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame_themed(
                &mut surf,
                font,
                "RSS Reader",
                win.active,
                true,
                desktop_theme(),
            );

            self.draw_toolbar(&mut surf, font, &lo, &pal);
            if lo.show_add_bar {
                self.draw_add_bar(&mut surf, font, &lo, &pal);
            }
            self.draw_sidebar(&mut surf, font, &lo, &pal);
            self.draw_article_list(&mut surf, font, &lo, &pal, &vis_ids);
            let reader_max = self.draw_reader_pane(&mut surf, font, &lo, &pal, &vis_ids);
            self.last_reader_max_scroll = reader_max;
            self.draw_status_bar(&mut surf, font, &lo, &pal);

            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn draw_toolbar(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
        ) {
            surf.fill_rect(lo.toolbar, pal.bar);
            surf.fill_rect(
                Rect::new(lo.toolbar.left, lo.toolbar.bottom - 1, lo.toolbar.right, lo.toolbar.bottom),
                pal.line,
            );

            // Warm RSS orange icon badge with geometric RSS signal arcs
            draw_rss_badge(surf, lo.brand_badge);

            draw_action_btn(
                surf,
                font,
                lo.btn_refresh,
                "Refresh",
                true,
                self.hover == Some(HitTarget::BtnRefresh),
                self.pressed == Some(HitTarget::BtnRefresh),
                pal,
            );
            draw_action_btn(
                surf,
                font,
                lo.btn_add_feed,
                "+ Add Feed",
                self.state.show_add_bar,
                self.hover == Some(HitTarget::BtnAddFeed),
                self.pressed == Some(HitTarget::BtnAddFeed),
                pal,
            );
            draw_action_btn(
                surf,
                font,
                lo.btn_mark_read,
                "Mark All Read",
                false,
                self.hover == Some(HitTarget::BtnMarkAllRead),
                self.pressed == Some(HitTarget::BtnMarkAllRead),
                pal,
            );
            draw_action_btn(
                surf,
                font,
                lo.btn_export_opml,
                "Export OPML",
                false,
                self.hover == Some(HitTarget::BtnExportOpml),
                self.pressed == Some(HitTarget::BtnExportOpml),
                pal,
            );
            draw_action_btn(
                surf,
                font,
                lo.btn_import_opml,
                "Import OPML",
                false,
                self.hover == Some(HitTarget::BtnImportOpml),
                self.pressed == Some(HitTarget::BtnImportOpml),
                pal,
            );

            // Search input box (2px focus outline + tail-scroll for long queries)
            let focused = self.state.input_focus == InputFocus::Search;
            surf.fill_rounded_rect(lo.search_input, 5, pal.inset);
            surf.draw_rounded_outline(
                lo.search_input,
                5,
                if focused { pal.accent } else { pal.line },
            );
            if focused {
                let inner_ring = Rect::new(
                    lo.search_input.left + 1,
                    lo.search_input.top + 1,
                    lo.search_input.right - 1,
                    lo.search_input.bottom - 1,
                );
                surf.draw_rounded_outline(inner_ring, 4, pal.accent);
            }
            let inner = Rect::new(
                lo.search_input.left + 8,
                lo.search_input.top + 2,
                lo.search_input.right - 8,
                lo.search_input.bottom - 2,
            );
            let ty = lo.search_input.top + (lo.search_input.height() - FONT_H) / 2;
            if self.state.search_query.is_empty() && !focused {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    inner.left,
                    ty,
                    "Filter articles (/ or Ctrl+F)...",
                    pal.muted,
                    inner,
                );
            } else {
                let visible_q = tail_for_width(&self.state.search_query, inner.width() - 6, |s| {
                    fonts::text_width(fonts::Weight::Regular, 14, s)
                });
                let end_x = fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    14,
                    inner.left,
                    ty,
                    visible_q,
                    pal.text,
                    inner,
                );
                if focused {
                    let cx = end_x.min(inner.right - 2);
                    surf.fill_rect(Rect::from_xywh(cx + 1, lo.search_input.top + 5, 2, 16), pal.accent);
                }
            }

            // Clear search button (dimmed when query is empty)
            draw_action_btn_opt(
                surf,
                font,
                lo.search_clear,
                "x",
                !self.state.search_query.is_empty(),
                !self.state.search_query.is_empty(),
                self.hover == Some(HitTarget::SearchClear),
                self.pressed == Some(HitTarget::SearchClear),
                pal,
            );
        }

        fn draw_add_bar(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
        ) {
            surf.fill_rect(lo.add_bar, pal.raised);
            surf.fill_rect(
                Rect::new(lo.add_bar.left, lo.add_bar.bottom - 1, lo.add_bar.right, lo.add_bar.bottom),
                pal.line,
            );

            let ty = lo.add_url_input.top + (lo.add_url_input.height() - FONT_H) / 2;
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                14,
                12,
                ty,
                "Feed URL:",
                pal.text,
                lo.add_bar,
            );

            let focused = self.state.input_focus == InputFocus::AddUrl;
            surf.fill_rounded_rect(lo.add_url_input, 5, pal.inset);
            surf.draw_rounded_outline(
                lo.add_url_input,
                5,
                if focused { AMBER_BRIGHT } else { pal.line },
            );
            if focused {
                let inner_ring = Rect::new(
                    lo.add_url_input.left + 1,
                    lo.add_url_input.top + 1,
                    lo.add_url_input.right - 1,
                    lo.add_url_input.bottom - 1,
                );
                surf.draw_rounded_outline(inner_ring, 4, AMBER_BRIGHT);
            }
            let inner = Rect::new(
                lo.add_url_input.left + 8,
                lo.add_url_input.top + 2,
                lo.add_url_input.right - 8,
                lo.add_url_input.bottom - 2,
            );
            if self.state.add_url_input.is_empty() && !focused {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    inner.left,
                    ty,
                    "https://example.org/feed.xml  (RSS 2.0 or Atom 1.0)",
                    pal.muted,
                    inner,
                );
            } else {
                let visible_u = tail_for_width(&self.state.add_url_input, inner.width() - 6, |s| {
                    fonts::text_width(fonts::Weight::Regular, 14, s)
                });
                let end_x = fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    14,
                    inner.left,
                    ty,
                    visible_u,
                    pal.text,
                    inner,
                );
                if focused {
                    let cx = end_x.min(inner.right - 2);
                    surf.fill_rect(Rect::from_xywh(cx + 1, lo.add_url_input.top + 5, 2, 16), AMBER_BRIGHT);
                }
            }

            draw_amber_btn(
                surf,
                font,
                lo.add_submit,
                "Subscribe",
                self.hover == Some(HitTarget::AddSubmit),
                self.pressed == Some(HitTarget::AddSubmit),
            );
            draw_action_btn(
                surf,
                font,
                lo.add_cancel,
                "Cancel",
                false,
                self.hover == Some(HitTarget::AddCancel),
                self.pressed == Some(HitTarget::AddCancel),
                pal,
            );

            // Presets row
            let py = lo.add_presets[0].top + 2;
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                12,
                py,
                "Quick presets:",
                pal.muted,
                lo.add_bar,
            );
            for (i, &(label, _)) in QUICK_PRESET_FEEDS.iter().enumerate() {
                let r = lo.add_presets[i];
                let hov = self.hover == Some(HitTarget::AddPreset(i));
                surf.fill_rounded_rect(r, 4, if hov { pal.selection } else { pal.surface });
                surf.draw_rounded_outline(r, 4, if hov { pal.accent } else { pal.line });
                let tw = fonts::text_width(fonts::Weight::Regular, 12, label);
                let tx = r.left + ((r.width() - tw) / 2).max(4);
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    tx,
                    r.top + 2,
                    label,
                    if hov { pal.on_selection } else { pal.text },
                    r,
                );
            }
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                412,
                py,
                "Ctrl+V paste | Enter subscribes & syncs (5s timeout)",
                pal.muted,
                lo.add_bar,
            );
        }

        fn draw_sidebar(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
        ) {
            surf.fill_rect(lo.sidebar, pal.bar);
            if self.state.input_focus == InputFocus::None
                && self.state.focus_pane == FocusPane::Sidebar
            {
                surf.fill_rect(
                    Rect::new(lo.sidebar.left, lo.sidebar.top, lo.sidebar.right, lo.sidebar.top + 2),
                    pal.accent,
                );
            }
            surf.fill_rect(
                Rect::new(lo.sidebar.right, lo.sidebar.top, lo.sidebar.right + 1, lo.sidebar.bottom),
                pal.line,
            );

            let smart_items = [
                ("All Articles", self.state.articles.len(), SidebarView::All, false),
                ("Unread", self.state.unread_total(), SidebarView::Unread, true),
                ("Starred", self.state.starred_total(), SidebarView::Starred, false),
            ];
            for (i, &(label, count, view_kind, highlight_amber)) in smart_items.iter().enumerate() {
                let r = lo.smart_rows[i];
                let selected = self.state.view == view_kind;
                let hovered = self.hover == Some(HitTarget::SmartView(i));
                if selected {
                    surf.fill_rounded_rect(r, 5, pal.selection);
                } else if hovered {
                    surf.fill_rounded_rect(r, 5, pal.raised);
                }

                let ink = if selected { pal.on_selection } else { pal.text };
                // Small icon on left
                let icx = r.left + 12;
                let icy = r.top + r.height() / 2;
                match i {
                    0 => {
                        surf.fill_rect(Rect::from_xywh(icx - 4, icy - 4, 9, 2), ink);
                        surf.fill_rect(Rect::from_xywh(icx - 4, icy - 1, 9, 2), ink);
                        surf.fill_rect(Rect::from_xywh(icx - 4, icy + 2, 6, 2), ink);
                    }
                    1 => {
                        surf.fill_circle(
                            icx,
                            icy,
                            4,
                            if selected { pal.on_selection } else { AMBER_BRIGHT },
                            r,
                        );
                    }
                    _ => {
                        draw_star_icon(
                            surf,
                            icx,
                            icy,
                            true,
                            if selected { pal.on_selection } else { GOLD_STAR },
                            r,
                        );
                    }
                }

                let ty = r.top + (r.height() - FONT_H) / 2;
                fonts::draw_text(
                    surf,
                    font,
                    if selected { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    14,
                    r.left + 24,
                    ty,
                    label,
                    ink,
                    Rect::new(r.left + 24, r.top, r.right - 36, r.bottom),
                );

                // Count pill on right
                let badge = format!("{}", count);
                draw_count_pill(
                    surf,
                    font,
                    r.right - 6,
                    r.top + 5,
                    &badge,
                    if selected {
                        pal.surface
                    } else if highlight_amber && count > 0 {
                        AMBER_DEEP
                    } else {
                        pal.raised
                    },
                    if selected {
                        pal.text
                    } else if highlight_amber && count > 0 {
                        WHITE
                    } else {
                        pal.muted
                    },
                    r,
                );
            }

            // Divider & section header
            let hdr_y = lo.feeds_viewport.top - 22;
            surf.fill_rect(
                Rect::new(lo.sidebar.left + 10, hdr_y - 2, lo.sidebar.right - 10, hdr_y - 1),
                pal.line,
            );
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                lo.sidebar.left + 12,
                hdr_y + 3,
                &format!("SUBSCRIPTIONS ({})", self.state.feeds.len()),
                pal.muted,
                lo.sidebar,
            );

            // Feeds list inside viewport
            let vp = lo.feeds_viewport;
            for (i, feed) in self.state.feeds.iter().enumerate() {
                let r = lo.feed_row_rect(i, self.state.sidebar_scroll);
                if r.bottom <= vp.top || r.top >= vp.bottom {
                    continue;
                }
                let clip = r.intersect(vp);
                let selected = self.state.view == SidebarView::Feed(feed.id);
                let hovered = self.hover == Some(HitTarget::FeedRow(i));

                if selected {
                    surf.fill_rounded_rect(clip, 5, pal.selection);
                } else if hovered {
                    surf.fill_rounded_rect(clip, 5, pal.raised);
                }

                // Feed accent dot
                let dot_color = Color::from_xrgb_u32(feed.accent_rgb);
                surf.fill_circle(r.left + 10, r.top + r.height() / 2, 4, dot_color, clip);

                let unread = self.state.unread_for_feed(feed.id);
                let label_right = if unread > 0 { r.right - 36 } else { r.right - 8 };
                let label_clip = Rect::new(r.left + 20, r.top, label_right, r.bottom).intersect(vp);
                let title_str = truncate_to_width(
                    &feed.title,
                    (label_right - (r.left + 22)).max(24),
                    |s| fonts::text_width(
                        if selected || unread > 0 {
                            fonts::Weight::Bold
                        } else {
                            fonts::Weight::Regular
                        },
                        12,
                        s,
                    ),
                );
                let ink = if selected {
                    pal.on_selection
                } else if unread > 0 {
                    pal.text
                } else {
                    pal.muted
                };
                fonts::draw_text(
                    surf,
                    font,
                    if selected || unread > 0 {
                        fonts::Weight::Bold
                    } else {
                        fonts::Weight::Regular
                    },
                    12,
                    r.left + 20,
                    r.top + (r.height() - FONT_H) / 2,
                    &title_str,
                    ink,
                    label_clip,
                );

                if unread > 0 {
                    let badge = format!("{}", unread);
                    draw_count_pill(
                        surf,
                        font,
                        r.right - 5,
                        r.top + 5,
                        &badge,
                        if selected { pal.surface } else { AMBER_DEEP },
                        if selected { pal.text } else { WHITE },
                        clip,
                    );
                }
            }

            // Sidebar feeds scrollbar (shown when subscriptions exceed viewport height)
            let feeds_total_h = (self.state.feeds.len() as i32) * FEED_ROW_STEP + 8;
            draw_scrollbar(
                surf,
                Rect::new(lo.sidebar.right - 7, vp.top + 2, lo.sidebar.right - 2, vp.bottom - 2),
                self.state.sidebar_scroll,
                vp.height(),
                feeds_total_h,
                pal,
            );

            // Sidebar footer button
            surf.fill_rect(
                Rect::new(
                    lo.sidebar_footer.left + 8,
                    lo.sidebar_footer.top,
                    lo.sidebar_footer.right - 8,
                    lo.sidebar_footer.top + 1,
                ),
                pal.line,
            );
            let has_feed = matches!(self.state.view, SidebarView::Feed(_));
            let btn = lo.sidebar_action_btn;
            let hov = self.hover == Some(HitTarget::SidebarRemoveFeed)
                || self.hover == Some(HitTarget::SidebarRestoreSamples);
            surf.fill_rounded_rect(btn, 4, if hov { pal.raised } else { pal.inset });
            surf.draw_rounded_outline(btn, 4, if has_feed && hov { pal.danger } else { pal.line });
            let label = if has_feed {
                "Unsubscribe Feed"
            } else {
                "Restore Sample Feeds"
            };
            let ink = if has_feed { pal.danger } else { pal.muted };
            let tw = fonts::text_width(fonts::Weight::Regular, 12, label);
            let tx = btn.left + ((btn.width() - tw) / 2).max(4);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                tx,
                btn.top + (btn.height() - FONT_H) / 2,
                label,
                ink,
                btn,
            );
        }

        fn draw_article_list(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
            vis_ids: &[u64],
        ) {
            surf.fill_rect(lo.list_pane, pal.inset);
            surf.fill_rect(
                Rect::new(lo.list_pane.right, lo.list_pane.top, lo.list_pane.right + 1, lo.list_pane.bottom),
                pal.line,
            );

            // Header background
            surf.fill_rect(lo.list_header, pal.surface);
            if self.state.input_focus == InputFocus::None
                && self.state.focus_pane == FocusPane::ArticleList
            {
                surf.fill_rect(
                    Rect::new(
                        lo.list_header.left,
                        lo.list_header.top,
                        lo.list_header.right,
                        lo.list_header.top + 2,
                    ),
                    pal.accent,
                );
            }
            surf.fill_rect(
                Rect::new(lo.list_header.left, lo.list_header.bottom, lo.list_header.right, lo.list_header.bottom + 1),
                pal.line,
            );

            let view_title = self.state.active_view_title();
            let count_txt = if vis_ids.len() == 1 {
                String::from("1 item")
            } else {
                format!("{} items", vis_ids.len())
            };
            let count_w = fonts::text_width(fonts::Weight::Regular, 12, &count_txt);
            let max_title_w = (lo.list_header.width() - count_w - 22).max(60);
            let short_title = truncate_to_width(&view_title, max_title_w, |s| {
                fonts::text_width(fonts::Weight::Bold, 14, s)
            });
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                14,
                lo.list_header.left + 10,
                lo.list_header.top + 6,
                &short_title,
                pal.text,
                lo.list_header,
            );
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                lo.list_header.right - count_w - 10,
                lo.list_header.top + 6,
                &count_txt,
                pal.muted,
                lo.list_header,
            );

            // Filter tabs: All / Unread / Starred
            let tabs = [
                ("All", FilterMode::All),
                ("Unread", FilterMode::Unread),
                ("Starred", FilterMode::Starred),
            ];
            for (i, &(label, mode)) in tabs.iter().enumerate() {
                let r = lo.filter_tabs[i];
                let active = self.state.filter == mode;
                let hovered = self.hover == Some(HitTarget::FilterTab(i));
                surf.fill_rounded_rect(
                    r,
                    5,
                    if active {
                        pal.selection
                    } else if hovered {
                        pal.raised
                    } else {
                        pal.inset
                    },
                );
                surf.draw_rounded_outline(r, 5, if active { pal.accent } else { pal.line });
                let tw = fonts::text_width(
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    label,
                );
                let tx = r.left + ((r.width() - tw) / 2).max(4);
                fonts::draw_text(
                    surf,
                    font,
                    if active { fonts::Weight::Bold } else { fonts::Weight::Regular },
                    12,
                    tx,
                    r.top + (r.height() - FONT_H) / 2,
                    label,
                    if active { pal.on_selection } else { pal.text },
                    r,
                );
            }

            // Article Cards
            let vp = lo.cards_viewport;
            if vis_ids.is_empty() {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    14,
                    vp.left + 20,
                    vp.top + 36,
                    "No matching articles",
                    pal.muted,
                    vp,
                );
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    vp.left + 20,
                    vp.top + 60,
                    "Try clearing search or filter tab.",
                    pal.muted,
                    vp,
                );
                return;
            }

            for (idx, &aid) in vis_ids.iter().enumerate() {
                let card = lo.article_card_rect(idx, self.state.list_scroll);
                if card.bottom <= vp.top || card.top >= vp.bottom {
                    continue;
                }
                let clip = card.intersect(vp);
                if clip.height() < 12 {
                    continue;
                }
                let Some(art) = self.state.articles.iter().find(|a| a.id == aid) else {
                    continue;
                };
                let selected = self.state.selected_article_id == Some(aid);
                let hovered = self.hover == Some(HitTarget::ArticleCard(idx))
                    || self.hover == Some(HitTarget::ArticleStar(idx));

                let bg = if selected {
                    pal.raised
                } else if hovered {
                    pal.surface
                } else {
                    pal.bar
                };
                surf.fill_rounded_rect(clip, 6, bg);
                surf.draw_rounded_outline(
                    clip,
                    6,
                    if selected { pal.accent } else { pal.line },
                );

                if selected {
                    let stripe = Rect::new(card.left + 1, card.top + 5, card.left + 4, card.bottom - 5)
                        .intersect(vp);
                    if !stripe.is_empty() {
                        surf.fill_rect(stripe, AMBER_BRIGHT);
                    }
                }

                // Unread dot
                if !art.read && card.top + 12 >= vp.top && card.top + 18 <= vp.bottom {
                    surf.fill_circle(card.left + 12, card.top + 15, 3, AMBER_BRIGHT, clip);
                }

                // Star icon on top-right
                let star_r = lo.article_star_rect(card);
                if star_r.top >= vp.top && star_r.bottom <= vp.bottom {
                    let star_color = if art.starred {
                        GOLD_STAR
                    } else if self.hover == Some(HitTarget::ArticleStar(idx)) {
                        pal.text
                    } else {
                        pal.line
                    };
                    draw_star_icon(
                        surf,
                        star_r.left + star_r.width() / 2,
                        star_r.top + star_r.height() / 2,
                        art.starred,
                        star_color,
                        clip,
                    );
                }

                // Title (up to 2 wrapped lines)
                let title_left = card.left + if art.read { 10 } else { 20 };
                let title_w = (card.right - 26 - title_left).max(40);
                let weight = if !art.read {
                    fonts::Weight::Bold
                } else {
                    fonts::Weight::Regular
                };
                let title_lines = wrap_single_paragraph(&art.title, title_w, &|s| {
                    fonts::text_width(weight, 12, s)
                });
                let title_ink = if !art.read || selected {
                    pal.text
                } else {
                    pal.muted
                };
                let line1 = title_lines.first().map(|s| s.as_str()).unwrap_or("");
                if card.top + 7 >= vp.top && card.top + 22 <= vp.bottom {
                    fonts::draw_text(
                        surf,
                        font,
                        weight,
                        12,
                        title_left,
                        card.top + 7,
                        line1,
                        title_ink,
                        clip,
                    );
                }
                if title_lines.len() > 1 && card.top + 23 >= vp.top && card.top + 38 <= vp.bottom {
                    let mut line2 = title_lines[1].clone();
                    if title_lines.len() > 2 {
                        line2 = truncate_to_width(&format!("{}...", line2), title_w, |s| {
                            fonts::text_width(weight, 12, s)
                        });
                    }
                    fonts::draw_text(
                        surf,
                        font,
                        weight,
                        12,
                        title_left,
                        card.top + 23,
                        &line2,
                        title_ink,
                        clip,
                    );
                }

                // Bottom metadata line: feed name (left, truncated) + date (right, always visible)
                if card.bottom - 19 >= vp.top && card.bottom - 4 <= vp.bottom {
                    let feed_name = self
                        .state
                        .feed_by_id(art.feed_id)
                        .map(|f| f.title.as_str())
                        .unwrap_or("Feed");
                    let date_w = fonts::text_width(fonts::Weight::Regular, 12, &art.published);
                    let feed_max_w = (card.width() - date_w - 26).max(40);
                    let feed_short = truncate_to_width(feed_name, feed_max_w, |s| {
                        fonts::text_width(fonts::Weight::Regular, 12, s)
                    });
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        card.left + 10,
                        card.bottom - 19,
                        &feed_short,
                        pal.muted,
                        clip,
                    );
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        card.right - date_w - 10,
                        card.bottom - 19,
                        &art.published,
                        pal.muted,
                        clip,
                    );
                }
            }

            // Scrollbar track & thumb
            let total_h = (vis_ids.len() as i32) * CARD_STEP + 12;
            draw_scrollbar(
                surf,
                Rect::new(lo.list_pane.right - 7, vp.top + 4, lo.list_pane.right - 2, vp.bottom - 4),
                self.state.list_scroll,
                vp.height(),
                total_h,
                pal,
            );
        }

        fn draw_reader_pane(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
            vis_ids: &[u64],
        ) -> i32 {
            surf.fill_rect(lo.reader_pane, pal.surface);

            let Some(art) = self.state.selected_article().cloned() else {
                if self.state.input_focus == InputFocus::None
                    && self.state.focus_pane == FocusPane::Reader
                {
                    surf.fill_rect(
                        Rect::new(
                            lo.reader_pane.left,
                            lo.reader_pane.top,
                            lo.reader_pane.right,
                            lo.reader_pane.top + 2,
                        ),
                        pal.accent,
                    );
                }
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    16,
                    lo.reader_pane.left + 24,
                    lo.reader_pane.top + 44,
                    "Select an article to read",
                    pal.muted,
                    lo.reader_pane,
                );
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    14,
                    lo.reader_pane.left + 24,
                    lo.reader_pane.top + 74,
                    "Use J/K or click any feed item on the left.",
                    pal.muted,
                    lo.reader_pane,
                );
                return 0;
            };

            let feed = self.state.feed_by_id(art.feed_id);
            let feed_title = feed.map(|f| f.title.as_str()).unwrap_or("Subscribed Feed");
            let feed_fmt = feed.map(|f| f.format.label()).unwrap_or("RSS 2.0");
            let feed_accent = feed
                .map(|f| Color::from_xrgb_u32(f.accent_rgb))
                .unwrap_or(AMBER_BRIGHT);

            // Reader Header card
            surf.fill_rect(lo.reader_header, pal.bar);
            if self.state.input_focus == InputFocus::None
                && self.state.focus_pane == FocusPane::Reader
            {
                surf.fill_rect(
                    Rect::new(
                        lo.reader_header.left,
                        lo.reader_header.top,
                        lo.reader_header.right,
                        lo.reader_header.top + 2,
                    ),
                    pal.accent,
                );
            }
            surf.fill_rect(
                Rect::new(
                    lo.reader_header.left,
                    lo.reader_header.bottom,
                    lo.reader_header.right,
                    lo.reader_header.bottom + 1,
                ),
                pal.line,
            );

            let hx = lo.reader_header.left + 14;
            let hy = lo.reader_header.top + 9;

            // Format pill (RSS 2.0 / Atom 1.0)
            let fmt_w = fonts::text_width(fonts::Weight::Bold, 12, feed_fmt) + 12;
            let fmt_rect = Rect::from_xywh(hx, hy, fmt_w, 18);
            surf.fill_rounded_rect(fmt_rect, 4, feed_accent);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                hx + 6,
                hy + 1,
                feed_fmt,
                Color::rgb(12, 18, 28),
                fmt_rect,
            );

            // Feed name + date
            let date_w = fonts::text_width(fonts::Weight::Regular, 12, &art.published);
            let feed_max_w = (lo.reader_header.right - date_w - (hx + fmt_w + 20)).max(50);
            let short_feed = truncate_to_width(feed_title, feed_max_w, |s| {
                fonts::text_width(fonts::Weight::Bold, 12, s)
            });
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                hx + fmt_w + 8,
                hy + 1,
                &short_feed,
                pal.text,
                lo.reader_header,
            );
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                lo.reader_header.right - date_w - 14,
                hy + 1,
                &art.published,
                pal.muted,
                lo.reader_header,
            );

            // Article Headline (up to 2 wrapped lines at 16px bold)
            let head_w = lo.reader_header.width() - 28;
            let head_lines = wrap_single_paragraph(&art.title, head_w, &|s| {
                fonts::text_width(fonts::Weight::Bold, 16, s)
            });
            let hl1 = head_lines.first().map(|s| s.as_str()).unwrap_or("");
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                16,
                hx,
                lo.reader_header.top + 32,
                hl1,
                pal.text,
                lo.reader_header,
            );
            if head_lines.len() > 1 {
                let mut hl2 = head_lines[1].clone();
                if head_lines.len() > 2 {
                    hl2 = truncate_to_width(&format!("{}...", hl2), head_w, |s| {
                        fonts::text_width(fonts::Weight::Bold, 16, s)
                    });
                }
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    16,
                    hx,
                    lo.reader_header.top + 52,
                    &hl2,
                    pal.text,
                    lo.reader_header,
                );
            }

            // Author & read badge
            let by_y = lo.reader_header.top + 72;
            let by_str = truncate_to_width(&format!("By {}", art.author), head_w - 70, |s| {
                fonts::text_width(fonts::Weight::Regular, 12, s)
            });
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                hx,
                by_y,
                &by_str,
                pal.muted,
                lo.reader_header,
            );
            let state_badge = if art.read { "READ" } else { "UNREAD" };
            let sb_w = fonts::text_width(fonts::Weight::Bold, 12, state_badge) + 10;
            let sb_r = Rect::from_xywh(lo.reader_header.right - sb_w - 14, by_y, sb_w, 16);
            surf.fill_rounded_rect(sb_r, 4, if art.read { pal.raised } else { AMBER_DEEP });
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                sb_r.left + 5,
                sb_r.top,
                state_badge,
                if art.read { pal.muted } else { WHITE },
                sb_r,
            );

            // Reader action buttons
            if art.starred {
                draw_star_action_btn(
                    surf,
                    font,
                    lo.reader_star_btn,
                    "Starred",
                    true,
                    self.hover == Some(HitTarget::ReaderStar),
                    self.pressed == Some(HitTarget::ReaderStar),
                    pal,
                );
            } else {
                draw_star_action_btn(
                    surf,
                    font,
                    lo.reader_star_btn,
                    "Star",
                    false,
                    self.hover == Some(HitTarget::ReaderStar),
                    self.pressed == Some(HitTarget::ReaderStar),
                    pal,
                );
            }
            draw_action_btn(
                surf,
                font,
                lo.reader_read_btn,
                if art.read { "Mark Unread" } else { "Mark Read" },
                false,
                self.hover == Some(HitTarget::ReaderToggleRead),
                self.pressed == Some(HitTarget::ReaderToggleRead),
                pal,
            );
            draw_action_btn(
                surf,
                font,
                lo.reader_copy_btn,
                "Copy Link",
                false,
                self.hover == Some(HitTarget::ReaderCopyLink),
                self.pressed == Some(HitTarget::ReaderCopyLink),
                pal,
            );
            let cur_pos = vis_ids.iter().position(|&id| id == art.id);
            let has_prev = cur_pos.map(|p| p > 0).unwrap_or(false);
            let has_next = cur_pos
                .map(|p| p + 1 < vis_ids.len())
                .unwrap_or(!vis_ids.is_empty());
            draw_action_btn_opt(
                surf,
                font,
                lo.reader_prev_btn,
                "<",
                false,
                has_prev,
                self.hover == Some(HitTarget::ReaderPrev),
                self.pressed == Some(HitTarget::ReaderPrev),
                pal,
            );
            draw_action_btn_opt(
                surf,
                font,
                lo.reader_next_btn,
                ">",
                false,
                has_next,
                self.hover == Some(HitTarget::ReaderNext),
                self.pressed == Some(HitTarget::ReaderNext),
                pal,
            );

            // Scrollable Article Body
            self.draw_article_body(surf, font, lo, pal, &art)
        }

        fn draw_article_body(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
            art: &Article,
        ) -> i32 {
            let vp = lo.reader_body;
            let text_left = vp.left + 16;
            let text_w = (vp.width() - 36).max(120);

            let lines = wrap_article_body(&art.content, text_w, |s| {
                fonts::text_width(fonts::Weight::Regular, 14, s)
            });

            let mut cur_y = vp.top + 10 - self.state.reader_scroll;
            let content_start_y = vp.top + 10;

            for line in &lines {
                let row_h = match line.kind {
                    StyledLineKind::Blank => 10,
                    _ => 21,
                };
                let row_rect = Rect::new(vp.left, cur_y, vp.right - 10, cur_y + row_h);
                if cur_y + 2 >= vp.top && cur_y + 18 <= vp.bottom {
                    let clip = row_rect.intersect(vp);
                    match line.kind {
                        StyledLineKind::Blank => {}
                        StyledLineKind::Normal => {
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Regular,
                                14,
                                text_left,
                                cur_y + 2,
                                &line.text,
                                pal.text,
                                clip,
                            );
                        }
                        StyledLineKind::Quote => {
                            let bar = Rect::from_xywh(text_left + 2, cur_y, 3, row_h)
                                .intersect(vp);
                            surf.fill_rect(bar, AMBER_BRIGHT);
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Regular,
                                14,
                                text_left + 14,
                                cur_y + 2,
                                &line.text,
                                pal.accent,
                                clip,
                            );
                        }
                        StyledLineKind::Bullet => {
                            surf.fill_circle(text_left + 5, cur_y + 10, 2, AMBER_BRIGHT, clip);
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Regular,
                                14,
                                text_left + 14,
                                cur_y + 2,
                                &line.text,
                                pal.text,
                                clip,
                            );
                        }
                        StyledLineKind::BulletCont => {
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Regular,
                                14,
                                text_left + 14,
                                cur_y + 2,
                                &line.text,
                                pal.text,
                                clip,
                            );
                        }
                    }
                }
                cur_y += row_h;
            }

            // Tags strip
            if !art.tags.is_empty() {
                cur_y += 10;
                let mut tx = text_left;
                for tag in &art.tags {
                    let label = format!("#{}", tag);
                    let tw = fonts::text_width(fonts::Weight::Regular, 12, &label) + 14;
                    if tx + tw > vp.right - 16 {
                        tx = text_left;
                        cur_y += 24;
                    }
                    let chip = Rect::from_xywh(tx, cur_y, tw, 20);
                    if chip.top >= vp.top && chip.bottom <= vp.bottom {
                        let clip = chip.intersect(vp);
                        surf.fill_rounded_rect(clip, 5, pal.raised);
                        surf.draw_rounded_outline(clip, 5, pal.line);
                        fonts::draw_text(
                            surf,
                            font,
                            fonts::Weight::Regular,
                            12,
                            tx + 7,
                            cur_y + 2,
                            &label,
                            pal.accent,
                            clip,
                        );
                    }
                    tx += tw + 6;
                }
                cur_y += 28;
            } else {
                cur_y += 12;
            }

            // Source Link box at bottom of article
            let link_box = Rect::from_xywh(text_left, cur_y, text_w, 44);
            if link_box.bottom > vp.top && link_box.top + 20 <= vp.bottom {
                let clip = link_box.intersect(vp);
                surf.fill_rounded_rect(clip, 6, pal.inset);
                surf.draw_rounded_outline(clip, 6, pal.line);
                if link_box.top + 5 >= vp.top && link_box.top + 20 <= vp.bottom {
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Bold,
                        12,
                        link_box.left + 10,
                        link_box.top + 5,
                        "ORIGINAL ARTICLE URL (press C to copy)",
                        pal.muted,
                        clip,
                    );
                }
                if link_box.top + 23 >= vp.top && link_box.top + 38 <= vp.bottom {
                    let link_str = truncate_to_width(&art.link, text_w - 20, |s| {
                        fonts::text_width(fonts::Weight::Regular, 12, s)
                    });
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        link_box.left + 10,
                        link_box.top + 23,
                        &link_str,
                        pal.accent,
                        clip,
                    );
                }
            }
            cur_y += 56;

            let total_h = (cur_y + self.state.reader_scroll) - content_start_y;
            let max_scroll = (total_h - vp.height()).max(0);
            draw_scrollbar(
                surf,
                Rect::new(vp.right - 7, vp.top + 4, vp.right - 2, vp.bottom - 4),
                self.state.reader_scroll,
                vp.height(),
                total_h,
                pal,
            );
            max_scroll
        }

        fn draw_status_bar(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            lo: &Layout,
            pal: &PaletteColors,
        ) {
            let sb = lo.status_bar;
            surf.fill_rect(sb, pal.bar);
            surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), pal.line);

            let dot_color = match self.state.sync_badge {
                SyncBadge::Cached => pal.accent,
                SyncBadge::Syncing => AMBER_BRIGHT,
                SyncBadge::Synced => EMERALD,
                SyncBadge::Offline => AMBER_DEEP,
            };
            surf.fill_circle(sb.left + 12, sb.top + sb.height() / 2, 4, dot_color, sb);

            let badge_text = self.state.sync_badge.label();
            let badge_w = fonts::text_width(fonts::Weight::Bold, 12, badge_text) + 12;
            let badge_rect = Rect::from_xywh(sb.right - badge_w - 8, sb.top + 4, badge_w, 19);
            let badge_bg = match self.state.sync_badge {
                SyncBadge::Synced => EMERALD,
                SyncBadge::Syncing => AMBER_BRIGHT,
                SyncBadge::Offline => AMBER_DEEP,
                SyncBadge::Cached => pal.raised,
            };
            let badge_ink = match self.state.sync_badge {
                SyncBadge::Synced | SyncBadge::Syncing => Color::rgb(10, 16, 26),
                SyncBadge::Offline => WHITE,
                SyncBadge::Cached => pal.text,
            };
            surf.fill_rounded_rect(badge_rect, 4, badge_bg);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                badge_rect.left + 6,
                sb.top + 6,
                badge_text,
                badge_ink,
                badge_rect,
            );

            let shortcuts = "J/K:Nav  M:Read  S:Star  R:Sync  /:Find";
            let sc_w = fonts::text_width(fonts::Weight::Regular, 12, shortcuts);
            let sc_x = badge_rect.left - sc_w - 12;
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                sc_x,
                sb.top + 6,
                shortcuts,
                pal.muted,
                sb,
            );

            let msg_max_w = (sc_x - (sb.left + 26)).max(80);
            let msg = truncate_to_width(&self.state.status_msg, msg_max_w, |s| {
                fonts::text_width(fonts::Weight::Regular, 12, s)
            });
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                sb.left + 22,
                sb.top + 6,
                &msg,
                pal.text,
                Rect::new(sb.left + 22, sb.top, sc_x - 6, sb.bottom),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_action_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        primary: bool,
        hovered: bool,
        pressed: bool,
        pal: &PaletteColors,
    ) {
        draw_action_btn_opt(surf, font, rect, label, primary, true, hovered, pressed, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_action_btn_opt(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        primary: bool,
        enabled: bool,
        hovered: bool,
        pressed: bool,
        pal: &PaletteColors,
    ) {
        let bg = if !enabled {
            pal.inset
        } else if pressed {
            pal.inset
        } else if primary {
            pal.selection
        } else if hovered {
            pal.raised
        } else if pal.is_light {
            pal.surface
        } else {
            pal.raised
        };
        let border = if !enabled {
            pal.line
        } else if primary || hovered {
            pal.accent
        } else {
            pal.line
        };
        let ink = if !enabled {
            pal.muted
        } else if primary && !pressed {
            pal.on_selection
        } else {
            pal.text
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let tw = fonts::text_width(fonts::Weight::Regular, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, fonts::Weight::Regular, 12, tx, ty, label, ink, rect);
    }

    /// Returns the suffix slice of `text` that fits inside `max_px` so long text inputs
    /// keep the typed tail and caret visible.
    fn tail_for_width<'a, F>(text: &'a str, max_px: i32, measure: F) -> &'a str
    where
        F: Fn(&str) -> i32,
    {
        if max_px <= 16 || measure(text) <= max_px {
            return text;
        }
        for (byte_idx, _) in text.char_indices() {
            let slice = &text[byte_idx..];
            if measure(slice) <= max_px {
                return slice;
            }
        }
        ""
    }

    fn draw_amber_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        hovered: bool,
        pressed: bool,
    ) {
        let bg = if pressed {
            Color::rgb(180, 83, 9)
        } else if hovered {
            AMBER_BRIGHT
        } else {
            AMBER_DEEP
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, GOLD_STAR);
        let tw = fonts::text_width(fonts::Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, tx, ty, label, WHITE, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_star_action_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        starred: bool,
        hovered: bool,
        pressed: bool,
        pal: &PaletteColors,
    ) {
        if starred {
            let bg = if pressed {
                Color::rgb(180, 83, 9)
            } else if hovered {
                AMBER_BRIGHT
            } else {
                AMBER_DEEP
            };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, GOLD_STAR);
        } else {
            let bg = if pressed {
                pal.inset
            } else if hovered || !pal.is_light {
                pal.raised
            } else {
                pal.surface
            };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, if hovered { pal.accent } else { pal.line });
        }
        let weight = if starred {
            fonts::Weight::Bold
        } else {
            fonts::Weight::Regular
        };
        let tw = fonts::text_width(weight, 12, label);
        let total_w = 12 + tw;
        let start_x = rect.left + ((rect.width() - total_w) / 2).max(4);
        let cy = rect.top + rect.height() / 2;
        let star_color = if starred { WHITE } else { GOLD_STAR };
        draw_star_icon(surf, start_x + 4, cy, starred, star_color, rect);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            weight,
            12,
            start_x + 13,
            ty,
            label,
            if starred { WHITE } else { pal.text },
            rect,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_count_pill(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        right_edge: i32,
        top: i32,
        text: &str,
        bg: Color,
        ink: Color,
        clip: Rect,
    ) {
        let tw = fonts::text_width(fonts::Weight::Bold, 12, text);
        let pw = (tw + 10).max(20);
        let pill = Rect::from_xywh(right_edge - pw, top, pw, 18);
        let vis = pill.intersect(clip);
        if vis.is_empty() {
            return;
        }
        surf.fill_rounded_rect(vis, 9, bg);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            pill.left + (pw - tw) / 2,
            pill.top + 1,
            text,
            ink,
            vis,
        );
    }

    fn draw_rss_badge(surf: &mut SurfaceMut<'_>, r: Rect) {
        surf.fill_rounded_vgrad(r, 6, AMBER_BRIGHT, AMBER_DEEP);
        surf.draw_rounded_outline(r, 6, GOLD_STAR);
        // Bottom-left signal origin dot
        let ox = r.left + 6;
        let oy = r.bottom - 7;
        surf.fill_circle(ox, oy, 2, WHITE, r);
        // Two crisp quarter-circle RSS signal waves (integer distance check)
        for dy in -12..=0 {
            for dx in 0..=12 {
                let d2 = dx * dx + dy * dy;
                if (30..=50).contains(&d2) || (105..=142).contains(&d2) {
                    let px = ox + dx;
                    let py = oy + dy;
                    if r.contains_point(px, py) {
                        surf.put_rgb(px, py, WHITE);
                    }
                }
            }
        }
    }

    fn draw_star_icon(
        surf: &mut SurfaceMut<'_>,
        cx: i32,
        cy: i32,
        filled: bool,
        color: Color,
        clip: Rect,
    ) {
        // Crisp 9x9 symmetric 5-point star glyph
        const FILLED: [&[u8; 9]; 9] = [
            b"....#....",
            b"...###...",
            b"#########",
            b".#######.",
            b"..#####..",
            b"..#####..",
            b".###.###.",
            b".##...##.",
            b".........",
        ];
        const OUTLINE: [&[u8; 9]; 9] = [
            b"....#....",
            b"...#.#...",
            b"####.####",
            b".#.....#.",
            b"..#...#..",
            b"..#.#.#..",
            b".##...##.",
            b".#.....#.",
            b".........",
        ];
        let pat = if filled { &FILLED } else { &OUTLINE };
        for (ry, row) in pat.iter().enumerate() {
            for (rx, &b) in row.iter().enumerate() {
                if b == b'#' {
                    let px = cx - 4 + rx as i32;
                    let py = cy - 4 + ry as i32;
                    if clip.contains_point(px, py) {
                        surf.put_rgb(px, py, color);
                    }
                }
            }
        }
    }

    fn draw_scrollbar(
        surf: &mut SurfaceMut<'_>,
        track: Rect,
        scroll: i32,
        viewport_h: i32,
        content_h: i32,
        pal: &PaletteColors,
    ) {
        if content_h <= viewport_h || track.height() <= 12 {
            return;
        }
        surf.fill_rounded_rect(track, 2, pal.bar);
        let th = ((track.height() as i64 * viewport_h as i64) / content_h.max(1) as i64)
            .clamp(22, track.height() as i64) as i32;
        let max_scroll = (content_h - viewport_h).max(1);
        let travel = (track.height() - th).max(0);
        let ty = track.top
            + ((scroll.clamp(0, max_scroll) as i64 * travel as i64) / max_scroll as i64) as i32;
        let thumb = Rect::from_xywh(track.left, ty, track.width(), th);
        surf.fill_rounded_rect(thumb, 2, pal.muted);
    }

    // --- Persistence helpers (/home/.appdata/rssreader/) ----------------------------------------

    fn ensure_appdata_dir() {
        for dir in [APPDATA_ROOT, APPDATA_DIR] {
            match syscall::mkdir(dir.as_bytes()) {
                Ok(()) | Err(Errno::EEXIST) => {}
                Err(_) => {}
            }
        }
    }

    fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    out.extend_from_slice(&buf[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(out)
    }

    fn write_file_atomic(dst: &str, tmp: &str, data: &[u8]) -> Result<(), Errno> {
        ensure_appdata_dir();
        if let Ok(fd) = syscall::open(tmp.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) {
            let w = io::write_all(fd, data);
            let _ = syscall::close(fd);
            if w.is_ok() && syscall::rename(tmp.as_bytes(), dst.as_bytes()).is_ok() {
                return Ok(());
            }
            let _ = syscall::unlink(tmp.as_bytes());
        }
        let fd = syscall::open(dst.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
        let w = io::write_all(fd, data);
        let c = syscall::close(fd);
        w.and(c)
    }

    fn load_persisted_state() -> Option<ReaderState> {
        let raw = read_file_bounded(STATE_FILE, MAX_LOCAL_FILE)?;
        let text = core::str::from_utf8(&raw).ok()?;
        ReaderState::deserialize_state(text)
    }

    // --- Bounded HTTP/HTTPS feed fetch (5-second deadline, ONLY on explicit user action) --------

    fn write_u16_ascii(mut v: u16, out: &mut Vec<u8>) {
        if v == 0 {
            out.push(b'0');
            return;
        }
        let mut tmp = [0u8; 6];
        let mut n = 0usize;
        while v > 0 {
            tmp[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
        }
        for i in (0..n).rev() {
            out.push(tmp[i]);
        }
    }

    fn fetch_url_bounded(raw_url: &str, timeout_ns: u64) -> Result<Vec<u8>, &'static str> {
        let deadline = syscall::clock_ns().saturating_add(timeout_ns);
        let mut url = parse_url(raw_url.as_bytes()).ok_or("invalid URL")?;
        let mut cli = NetClient::connect_until(deadline)?;

        for _redir in 0..5 {
            if syscall::clock_ns() >= deadline {
                return Err("request timed out");
            }
            let ip = cli.resolve(&url.host)?;
            let sock = if url.https {
                cli.tls_connect(ip, url.port, &url.host, false)?
            } else {
                cli.tcp_connect(ip, url.port)?
            };

            let mut req = Vec::with_capacity(256 + url.path.len() + url.host.len());
            req.extend_from_slice(b"GET ");
            req.extend_from_slice(&url.path);
            req.extend_from_slice(b" HTTP/1.1\r\nHost: ");
            req.extend_from_slice(&url.host);
            let def_port = if url.https { 443 } else { 80 };
            if url.port != def_port {
                req.push(b':');
                write_u16_ascii(url.port, &mut req);
            }
            req.extend_from_slice(
                b"\r\nUser-Agent: FreeModOS-RSSReader/0.2\r\nAccept: application/rss+xml, application/atom+xml, application/xml, text/xml;q=0.9, */*;q=0.1\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            );

            if let Err(e) = cli.send_all(sock, &req) {
                cli.close_sock(sock);
                return Err(e);
            }

            let mut hdr_acc = Vec::new();
            let head = loop {
                if syscall::clock_ns() >= deadline {
                    cli.close_sock(sock);
                    return Err("request timed out");
                }
                match cli.recv_chunk(sock, 65536) {
                    Ok(0) => {
                        cli.close_sock(sock);
                        return Err("empty HTTP response");
                    }
                    Ok(n) => {
                        hdr_acc.extend_from_slice(cli.shm_slice(n));
                        if let Some(h) = parse_response_head(&hdr_acc) {
                            break h;
                        }
                        if hdr_acc.len() > 32 * 1024 {
                            cli.close_sock(sock);
                            return Err("HTTP headers too large");
                        }
                    }
                    Err(e) => {
                        cli.close_sock(sock);
                        return Err(e);
                    }
                }
            };

            if matches!(head.status, 301 | 302 | 303 | 307 | 308) {
                cli.close_sock(sock);
                let loc = head.location.ok_or("redirect missing Location")?;
                let next = resolve_redirect(&url, &loc).ok_or("bad redirect URL")?;
                url = next;
                continue;
            }

            if head.status < 200 || head.status >= 300 {
                cli.close_sock(sock);
                return Err("HTTP error status");
            }

            let mut body = Vec::new();
            let mut chunked_dec = ChunkedDecoder::new();
            fn push_body_slice(
                slice: &[u8],
                chunked: bool,
                content_length: Option<u64>,
                body: &mut Vec<u8>,
                chunked_dec: &mut ChunkedDecoder,
            ) -> Result<(), &'static str> {
                if slice.is_empty() {
                    return Ok(());
                }
                if chunked {
                    chunked_dec.feed(slice, |part| {
                        let rem = MAX_FEED_BYTES.saturating_sub(body.len());
                        body.extend_from_slice(&part[..part.len().min(rem)]);
                        Ok(())
                    })
                } else {
                    let max_rem = match content_length {
                        Some(cl) => (cl as usize).saturating_sub(body.len()),
                        None => usize::MAX,
                    };
                    let cap_rem = MAX_FEED_BYTES.saturating_sub(body.len());
                    let take = slice.len().min(max_rem).min(cap_rem);
                    body.extend_from_slice(&slice[..take]);
                    Ok(())
                }
            }

            if head.header_end < hdr_acc.len() {
                if let Err(e) = push_body_slice(
                    &hdr_acc[head.header_end..],
                    head.chunked,
                    head.content_length,
                    &mut body,
                    &mut chunked_dec,
                ) {
                    cli.close_sock(sock);
                    return Err(e);
                }
            }
            drop(hdr_acc);

            loop {
                if body.len() >= MAX_FEED_BYTES {
                    break;
                }
                if head.chunked {
                    if chunked_dec.is_done() {
                        break;
                    }
                } else if let Some(cl) = head.content_length {
                    if (body.len() as u64) >= cl {
                        break;
                    }
                }
                if syscall::clock_ns() >= deadline {
                    cli.close_sock(sock);
                    return Err("feed download timed out");
                }
                match cli.recv_chunk(sock, 65536) {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = cli.shm_slice(n).to_vec();
                        if let Err(e) = push_body_slice(
                            &chunk,
                            head.chunked,
                            head.content_length,
                            &mut body,
                            &mut chunked_dec,
                        ) {
                            cli.close_sock(sock);
                            return Err(e);
                        }
                    }
                    Err(e) => {
                        cli.close_sock(sock);
                        return Err(e);
                    }
                }
            }

            cli.close_sock(sock);
            return Ok(body);
        }

        Err("too many redirects")
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };

        // Load offline cache & parse starter feeds, then allow the compositor to settle
        // initial session/theme events (~1.2s) before mapping the main window.
        let font = Font8x16::embedded();
        let mut app = RssApp::new();
        let ready_at = syscall::clock_ns().saturating_add(1_800_000_000);
        while syscall::clock_ns() < ready_at {
            for ev in client.drain_events() {
                if matches!(ev, UiEvent::Disconnected) {
                    return 0;
                }
            }
            client.maybe_send_idle_ack(false);
            let rem = ready_at.saturating_sub(syscall::clock_ns());
            if rem == 0 {
                break;
            }
            if client.is_disconnected() || client.wait_next(&[], rem).is_err() {
                return 0;
            }
        }

        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIDTH, HEIGHT, WS_VISIBLE, 0, "RSS Reader")
        else {
            return 2;
        };
        app.draw(&mut client, &mut win, &font);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.save(LogActor::Human);
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&app.state);
                        let mut effect = SemanticEffect::None;
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("rssreader"),
                        );
                        let handled = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = apply_semantic_act(&mut app.state, nid, action);
                                effect = eff;
                                outcome
                            },
                        );
                        let domain_log = core::mem::replace(&mut app.state.sem_log, log);
                        merge_semantic_log(&mut app.state.sem_log, &domain_log);
                        if handled {
                            app.execute_semantic_effect(effect, &mut client, &mut win, &font);
                            redraw = true;
                        }
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.pressed = None;
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            app.save(LogActor::Human);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, &mut client, &mut win, &font);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            app.last_mouse = (p.x, p.y);
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.save(LogActor::Human);
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = app.hit(p.x, p.y);
                            app.hover = hit;
                            app.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            } else if hit.is_none() {
                                app.state.input_focus = InputFocus::None;
                                if let Some(pane) = app.layout().pane_at(p.x, p.y) {
                                    app.state.focus_pane = match pane {
                                        Pane::Sidebar => FocusPane::Sidebar,
                                        Pane::ArticleList => FocusPane::ArticleList,
                                        Pane::Reader => FocusPane::Reader,
                                    };
                                }
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            app.last_mouse = (p.x, p.y);
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hit = app.hit(p.x, p.y);
                                if app.hover != hit {
                                    app.hover = hit;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.last_mouse = (p.x, p.y);
                            if let Some(target) = app.pressed.take() {
                                let hit = app.hit(p.x, p.y);
                                app.hover = hit;
                                if hit == Some(target) {
                                    redraw |=
                                        app.handle_click(target, &mut client, &mut win, &font);
                                } else {
                                    redraw = true;
                                }
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let (mx, my) = if p.x != 0 || p.y != 0 {
                                (p.x, p.y)
                            } else {
                                app.last_mouse
                            };
                            redraw |= app.handle_wheel(mx, my, p.wheel);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                app.publish_semantic(&mut client, &win);
                last_win_pos = (win.x, win.y);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::ReaderState::with_samples();
        println!("{}", semantic::schema_json(&state));
    }
}
