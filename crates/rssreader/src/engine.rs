//! Core RSS Reader state engine: feed subscriptions, articles, filters, search,
//! OPML export/import, offline state serialization, and proportional text wrapping.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use app_semantic::SemanticLogger;

use crate::samples::SAMPLE_FEEDS;
use crate::xml::{
    export_opml, host_from_url, parse_feed_xml, parse_opml, FeedFormat, OpmlFeed, ParsedFeed,
};

const FEED_ACCENTS: [u32; 6] = [
    0x38BDF8, // sky
    0xF59E0B, // amber
    0x34D399, // emerald
    0xA78BFA, // violet
    0xFB7185, // rose
    0x2DD4BF, // teal
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub id: u64,
    pub feed_id: u64,
    pub guid: String,
    pub title: String,
    pub link: String,
    pub author: String,
    pub published: String,
    pub summary: String,
    pub content: String,
    pub tags: Vec<String>,
    pub read: bool,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub site_url: String,
    pub description: String,
    pub category: String,
    pub format: FeedFormat,
    pub accent_rgb: u32,
    pub last_sync_note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarView {
    All,
    Unread,
    Starred,
    Feed(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    All,
    Unread,
    Starred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFocus {
    None,
    Search,
    AddUrl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    Sidebar,
    ArticleList,
    Reader,
}

impl FocusPane {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sidebar => "Sidebar",
            Self::ArticleList => "Article List",
            Self::Reader => "Reader",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncBadge {
    Cached,
    Syncing,
    Synced,
    Offline,
}

impl SyncBadge {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cached => "OFFLINE CACHE",
            Self::Syncing => "SYNCING...",
            Self::Synced => "SYNCED",
            Self::Offline => "OFFLINE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyledLineKind {
    Normal,
    Quote,
    Bullet,
    BulletCont,
    Blank,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrappedLine {
    pub kind: StyledLineKind,
    pub text: String,
}

pub struct ReaderState {
    pub feeds: Vec<Feed>,
    pub articles: Vec<Article>,
    pub next_feed_id: u64,
    pub next_article_id: u64,

    pub view: SidebarView,
    pub filter: FilterMode,
    pub search_query: String,
    pub selected_article_id: Option<u64>,

    pub show_add_bar: bool,
    pub add_url_input: String,
    pub input_focus: InputFocus,
    pub focus_pane: FocusPane,

    pub sidebar_scroll: i32,
    pub list_scroll: i32,
    pub reader_scroll: i32,

    pub status_msg: String,
    pub sync_badge: SyncBadge,
    pub sem_log: SemanticLogger,
}

impl ReaderState {
    pub fn with_samples() -> Self {
        let mut state = Self {
            feeds: Vec::new(),
            articles: Vec::new(),
            next_feed_id: 1,
            next_article_id: 1,
            view: SidebarView::All,
            filter: FilterMode::All,
            search_query: String::new(),
            selected_article_id: None,
            show_add_bar: false,
            add_url_input: String::new(),
            input_focus: InputFocus::None,
            focus_pane: FocusPane::ArticleList,
            sidebar_scroll: 0,
            list_scroll: 0,
            reader_scroll: 0,
            status_msg: String::new(),
            sync_badge: SyncBadge::Cached,
            sem_log: SemanticLogger::new("rssreader"),
        };
        state.load_built_in_samples();
        state.update_default_status();
        state
    }

    pub fn load_built_in_samples(&mut self) {
        for spec in SAMPLE_FEEDS.iter() {
            if self.feeds.iter().any(|f| f.url == spec.url) {
                continue;
            }
            if let Ok(parsed) = parse_feed_xml(spec.xml, spec.url) {
                let fid = self.next_feed_id;
                self.next_feed_id += 1;
                self.feeds.push(Feed {
                    id: fid,
                    title: parsed.title,
                    url: spec.url.to_string(),
                    site_url: parsed.site_url,
                    description: parsed.description,
                    category: spec.category.to_string(),
                    format: parsed.format,
                    accent_rgb: spec.accent_rgb,
                    last_sync_note: String::from("Cached sample"),
                });
                for (item_idx, item) in parsed.items.into_iter().enumerate() {
                    let aid = self.next_article_id;
                    self.next_article_id += 1;
                    // Mark oldest item per feed read and star two highlights for rich initial state
                    let read = item_idx >= 2;
                    let starred = (fid == 1 && item_idx == 0) || (fid == 4 && item_idx == 0);
                    self.articles.push(Article {
                        id: aid,
                        feed_id: fid,
                        guid: item.guid,
                        title: item.title,
                        link: item.link,
                        author: item.author,
                        published: item.published,
                        summary: item.summary,
                        content: item.content,
                        tags: item.tags,
                        read,
                        starred,
                    });
                }
            }
        }
        // Keep the first article selected so the reading pane opens immediately with rich content
        if self.selected_article_id.is_none() {
            self.selected_article_id = self.articles.first().map(|a| a.id);
        }
    }

    pub fn update_default_status(&mut self) {
        let total_feeds = self.feeds.len();
        let total_articles = self.articles.len();
        let unread = self.unread_total();
        self.status_msg = format!(
            "{} feeds • {} articles ({} unread) • Offline cache ready",
            total_feeds, total_articles, unread
        );
    }

    pub fn unread_total(&self) -> usize {
        self.articles.iter().filter(|a| !a.read).count()
    }

    pub fn starred_total(&self) -> usize {
        self.articles.iter().filter(|a| a.starred).count()
    }

    pub fn unread_for_feed(&self, feed_id: u64) -> usize {
        self.articles
            .iter()
            .filter(|a| a.feed_id == feed_id && !a.read)
            .count()
    }

    pub fn feed_by_id(&self, feed_id: u64) -> Option<&Feed> {
        self.feeds.iter().find(|f| f.id == feed_id)
    }

    pub fn feed_by_id_mut(&mut self, feed_id: u64) -> Option<&mut Feed> {
        self.feeds.iter_mut().find(|f| f.id == feed_id)
    }

    pub fn active_view_title(&self) -> String {
        match self.view {
            SidebarView::All => String::from("All Articles"),
            SidebarView::Unread => String::from("Unread"),
            SidebarView::Starred => String::from("Starred"),
            SidebarView::Feed(fid) => self
                .feed_by_id(fid)
                .map(|f| f.title.clone())
                .unwrap_or_else(|| String::from("Feed")),
        }
    }

    /// Returns IDs of articles matching current sidebar view, filter tab, and search query.
    pub fn visible_article_ids(&self) -> Vec<u64> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for a in &self.articles {
            let matches_view = match self.view {
                SidebarView::All => true,
                SidebarView::Unread => !a.read,
                SidebarView::Starred => a.starred,
                SidebarView::Feed(fid) => a.feed_id == fid,
            };
            if !matches_view {
                continue;
            }
            let matches_filter = match self.filter {
                FilterMode::All => true,
                FilterMode::Unread => !a.read,
                FilterMode::Starred => a.starred,
            };
            if !matches_filter {
                continue;
            }
            if !q.is_empty() {
                let feed_title = self
                    .feed_by_id(a.feed_id)
                    .map(|f| f.title.as_str())
                    .unwrap_or("");
                let hit = contains_ci(&a.title, &q)
                    || contains_ci(&a.summary, &q)
                    || contains_ci(&a.author, &q)
                    || contains_ci(feed_title, &q)
                    || a.tags.iter().any(|t| contains_ci(t, &q));
                if !hit {
                    continue;
                }
            }
            out.push(a.id);
        }
        out
    }

    pub fn selected_article(&self) -> Option<&Article> {
        let id = self.selected_article_id?;
        self.articles.iter().find(|a| a.id == id)
    }

    pub fn ensure_valid_selection(&mut self) {
        let vis = self.visible_article_ids();
        if let Some(cur) = self.selected_article_id {
            if vis.contains(&cur) {
                return;
            }
        }
        self.selected_article_id = vis.first().copied();
        self.reader_scroll = 0;
    }

    pub fn select_view(&mut self, view: SidebarView) {
        self.view = view;
        // Keep filter sensible when switching smart views
        self.filter = match view {
            SidebarView::Unread => FilterMode::Unread,
            SidebarView::Starred => FilterMode::Starred,
            _ => FilterMode::All,
        };
        self.list_scroll = 0;
        self.reader_scroll = 0;
        self.ensure_valid_selection();
        let vis_count = self.visible_article_ids().len();
        self.status_msg = format!(
            "Viewing {} ({} item{})",
            self.active_view_title(),
            vis_count,
            if vis_count == 1 { "" } else { "s" }
        );
    }

    pub fn select_filter(&mut self, filter: FilterMode) {
        self.filter = filter;
        self.list_scroll = 0;
        self.ensure_valid_selection();
        let label = match filter {
            FilterMode::All => "All",
            FilterMode::Unread => "Unread",
            FilterMode::Starred => "Starred",
        };
        let vis_count = self.visible_article_ids().len();
        self.status_msg = format!(
            "Filter: {} ({} item{})",
            label,
            vis_count,
            if vis_count == 1 { "" } else { "s" }
        );
    }

    pub fn set_search_query(&mut self, query: &str) {
        let clean: String = query
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        self.search_query = clean;
        self.list_scroll = 0;
        self.ensure_valid_selection();
        if self.search_query.trim().is_empty() {
            self.status_msg = String::from("Cleared search filter");
        } else {
            let count = self.visible_article_ids().len();
            self.status_msg = format!(
                "Search '{}': {} matching article{}",
                self.search_query.trim(),
                count,
                if count == 1 { "" } else { "s" }
            );
        }
    }

    pub fn set_add_url_input(&mut self, url: &str) {
        let clean: String = url
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        self.add_url_input = clean;
        if self.add_url_input.trim().is_empty() {
            self.status_msg = String::from("Enter RSS 2.0 or Atom feed URL, or pick a quick preset");
        } else {
            self.status_msg = format!("Feed URL ready: {} (press Enter or Subscribe)", self.add_url_input.trim());
        }
    }

    /// Cycles keyboard focus cleanly across toolbar search, optional add-URL input,
    /// sidebar, article list, and reader pane (`Tab` / `Shift+Tab`).
    pub fn cycle_focus(&mut self, reverse: bool) {
        if !reverse {
            match (self.input_focus, self.focus_pane) {
                (InputFocus::Search, _) => {
                    if self.show_add_bar {
                        self.input_focus = InputFocus::AddUrl;
                        self.status_msg = String::from("Focus: Feed URL input");
                    } else {
                        self.input_focus = InputFocus::None;
                        self.focus_pane = FocusPane::Sidebar;
                        self.status_msg = String::from("Focus: Sidebar (Up/Down switches feeds, Enter enters list)");
                    }
                }
                (InputFocus::AddUrl, _) => {
                    self.input_focus = InputFocus::None;
                    self.focus_pane = FocusPane::Sidebar;
                    self.status_msg = String::from("Focus: Sidebar (Up/Down switches feeds, Enter enters list)");
                }
                (InputFocus::None, FocusPane::Sidebar) => {
                    self.focus_pane = FocusPane::ArticleList;
                    self.status_msg = String::from("Focus: Article List (Up/Down selects, Enter reads)");
                }
                (InputFocus::None, FocusPane::ArticleList) => {
                    self.focus_pane = FocusPane::Reader;
                    self.status_msg = String::from("Focus: Reader (Up/Down or Space scrolls article)");
                }
                (InputFocus::None, FocusPane::Reader) => {
                    self.input_focus = InputFocus::Search;
                    self.status_msg = String::from("Focus: Search filter (type to filter, Esc to exit)");
                }
            }
        } else {
            match (self.input_focus, self.focus_pane) {
                (InputFocus::Search, _) => {
                    self.input_focus = InputFocus::None;
                    self.focus_pane = FocusPane::Reader;
                    self.status_msg = String::from("Focus: Reader (Up/Down or Space scrolls article)");
                }
                (InputFocus::AddUrl, _) => {
                    self.input_focus = InputFocus::Search;
                    self.status_msg = String::from("Focus: Search filter (type to filter, Esc to exit)");
                }
                (InputFocus::None, FocusPane::Sidebar) => {
                    if self.show_add_bar {
                        self.input_focus = InputFocus::AddUrl;
                        self.status_msg = String::from("Focus: Feed URL input");
                    } else {
                        self.input_focus = InputFocus::Search;
                        self.status_msg = String::from("Focus: Search filter (type to filter, Esc to exit)");
                    }
                }
                (InputFocus::None, FocusPane::ArticleList) => {
                    self.focus_pane = FocusPane::Sidebar;
                    self.status_msg = String::from("Focus: Sidebar (Up/Down switches feeds, Enter enters list)");
                }
                (InputFocus::None, FocusPane::Reader) => {
                    self.focus_pane = FocusPane::ArticleList;
                    self.status_msg = String::from("Focus: Article List (Up/Down selects, Enter reads)");
                }
            }
        }
    }

    pub fn select_article(&mut self, article_id: u64, mark_read: bool) -> bool {
        if let Some(art) = self.articles.iter_mut().find(|a| a.id == article_id) {
            if mark_read {
                art.read = true;
            }
            let title = art.title.clone();
            self.selected_article_id = Some(article_id);
            self.reader_scroll = 0;
            self.status_msg = format!("Reading: {}", title);
            true
        } else {
            false
        }
    }

    pub fn select_article_by_visible_index(&mut self, vis_idx: usize, mark_read: bool) -> bool {
        let vis = self.visible_article_ids();
        let Some(&aid) = vis.get(vis_idx) else {
            return false;
        };
        let changed = self.selected_article_id != Some(aid);
        self.select_article(aid, mark_read);
        let card_top = (vis_idx as i32) * crate::layout::CARD_STEP;
        let view_h = crate::layout::Layout::compute(self.show_add_bar)
            .cards_viewport
            .height()
            .max(crate::layout::CARD_H);
        if card_top < self.list_scroll {
            self.list_scroll = card_top;
        } else if card_top + crate::layout::CARD_H + 8 > self.list_scroll + view_h {
            self.list_scroll = (card_top + crate::layout::CARD_H + 8 - view_h).max(0);
        }
        changed
    }

    pub fn step_article(&mut self, delta: isize) -> bool {
        let vis = self.visible_article_ids();
        if vis.is_empty() {
            self.status_msg = String::from("No articles in current view");
            return false;
        }
        let next_idx = match self
            .selected_article_id
            .and_then(|id| vis.iter().position(|&v| v == id))
        {
            Some(cur) => (cur as isize + delta).clamp(0, (vis.len() - 1) as isize) as usize,
            None => 0,
        };
        let changed = self.select_article_by_visible_index(next_idx, true);
        if !changed {
            self.status_msg = if delta < 0 {
                String::from("Already at first article")
            } else {
                String::from("Already at last article")
            };
        }
        changed
    }

    pub fn step_sidebar_feed(&mut self, delta: isize) {
        // Cycle: All -> Unread -> Starred -> Feed[0..N]
        let total = 3 + self.feeds.len();
        let cur = match self.view {
            SidebarView::All => 0usize,
            SidebarView::Unread => 1usize,
            SidebarView::Starred => 2usize,
            SidebarView::Feed(fid) => self
                .feeds
                .iter()
                .position(|f| f.id == fid)
                .map(|i| 3 + i)
                .unwrap_or(0),
        };
        let next = (cur as isize + delta).rem_euclid(total as isize) as usize;
        let next_view = match next {
            0 => SidebarView::All,
            1 => SidebarView::Unread,
            2 => SidebarView::Starred,
            i => {
                let feed_idx = i - 3;
                let row_top = (feed_idx as i32) * crate::layout::FEED_ROW_STEP;
                let vp_h = crate::layout::Layout::compute(self.show_add_bar)
                    .feeds_viewport
                    .height()
                    .max(crate::layout::FEED_ROW_H);
                if row_top < self.sidebar_scroll {
                    self.sidebar_scroll = row_top;
                } else if row_top + crate::layout::FEED_ROW_H > self.sidebar_scroll + vp_h {
                    self.sidebar_scroll = (row_top + crate::layout::FEED_ROW_H - vp_h).max(0);
                }
                SidebarView::Feed(self.feeds[feed_idx].id)
            }
        };
        self.select_view(next_view);
    }

    pub fn toggle_star_selected(&mut self) -> Option<bool> {
        let id = self.selected_article_id?;
        self.toggle_star(id)
    }

    pub fn toggle_star(&mut self, article_id: u64) -> Option<bool> {
        let art = self.articles.iter_mut().find(|a| a.id == article_id)?;
        art.starred = !art.starred;
        let starred = art.starred;
        self.status_msg = if starred {
            String::from("Article starred")
        } else {
            String::from("Removed star")
        };
        Some(starred)
    }

    pub fn toggle_read_selected(&mut self) -> Option<bool> {
        let id = self.selected_article_id?;
        let art = self.articles.iter_mut().find(|a| a.id == id)?;
        art.read = !art.read;
        let is_read = art.read;
        self.status_msg = if is_read {
            String::from("Marked article as read")
        } else {
            String::from("Marked article as unread")
        };
        Some(is_read)
    }

    pub fn mark_current_view_read(&mut self) -> usize {
        let ids = self.visible_article_ids();
        let mut count = 0usize;
        for a in &mut self.articles {
            if !a.read && ids.contains(&a.id) {
                a.read = true;
                count += 1;
            }
        }
        self.status_msg = if count > 0 {
            format!("Marked {} article{} as read", count, if count == 1 { "" } else { "s" })
        } else {
            String::from("All visible articles are already read")
        };
        count
    }

    /// Adds a subscription URL (or returns existing feed ID if already subscribed).
    pub fn add_or_get_subscription(&mut self, raw_url: &str, title_opt: Option<&str>, cat_opt: Option<&str>) -> Result<(u64, bool), &'static str> {
        let normalized = normalize_feed_url(raw_url)?;
        if let Some(existing) = self.feeds.iter().find(|f| f.url.eq_ignore_ascii_case(&normalized)) {
            return Ok((existing.id, false));
        }
        let fid = self.next_feed_id;
        self.next_feed_id += 1;
        let title = title_opt
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .map(|t| t.to_string())
            .unwrap_or_else(|| host_from_url(&normalized));
        let category = cat_opt
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .map(|c| c.to_string())
            .unwrap_or_else(|| String::from("Subscriptions"));
        let accent_rgb = FEED_ACCENTS[(fid as usize) % FEED_ACCENTS.len()];
        self.feeds.push(Feed {
            id: fid,
            title,
            url: normalized.clone(),
            site_url: normalized,
            description: String::new(),
            category,
            format: FeedFormat::Rss2,
            accent_rgb,
            last_sync_note: String::from("Not synced yet"),
        });
        Ok((fid, true))
    }

    /// Merges parsed XML feed data into an existing subscribed feed, deduplicating by guid/link
    /// while preserving existing read & starred states. Returns number of new articles added.
    pub fn merge_parsed_feed(&mut self, feed_id: u64, parsed: ParsedFeed) -> usize {
        if let Some(f) = self.feed_by_id_mut(feed_id) {
            if !parsed.title.is_empty() {
                f.title = parsed.title;
            }
            if !parsed.site_url.is_empty() {
                f.site_url = parsed.site_url;
            }
            if !parsed.description.is_empty() {
                f.description = parsed.description;
            }
            f.format = parsed.format;
            f.last_sync_note = String::from("Synced");
        } else {
            return 0;
        }

        let mut added = 0usize;
        let mut new_articles = Vec::new();
        for item in parsed.items {
            let duplicate = self.articles.iter().any(|existing| {
                existing.feed_id == feed_id
                    && ((!item.guid.is_empty() && existing.guid == item.guid)
                        || (!item.link.is_empty() && existing.link == item.link)
                        || existing.title == item.title)
            });
            if duplicate {
                continue;
            }
            let aid = self.next_article_id;
            self.next_article_id += 1;
            new_articles.push(Article {
                id: aid,
                feed_id,
                guid: item.guid,
                title: item.title,
                link: item.link,
                author: item.author,
                published: item.published,
                summary: item.summary,
                content: item.content,
                tags: item.tags,
                read: false,
                starred: false,
            });
            added += 1;
        }

        if !new_articles.is_empty() {
            // Prepend fresh items so newest articles appear at top
            let old = core::mem::take(&mut self.articles);
            self.articles = new_articles;
            self.articles.extend(old);
            if self.selected_article_id.is_none() {
                self.ensure_valid_selection();
            }
        }
        added
    }

    pub fn remove_selected_feed(&mut self) -> Option<String> {
        let SidebarView::Feed(fid) = self.view else {
            return None;
        };
        let pos = self.feeds.iter().position(|f| f.id == fid)?;
        let removed = self.feeds.remove(pos);
        self.articles.retain(|a| a.feed_id != fid);
        self.view = SidebarView::All;
        self.filter = FilterMode::All;
        self.list_scroll = 0;
        self.ensure_valid_selection();
        self.status_msg = format!("Unsubscribed from {}", removed.title);
        Some(removed.title)
    }

    pub fn export_opml_xml(&self) -> String {
        let entries: Vec<OpmlFeed> = self
            .feeds
            .iter()
            .map(|f| OpmlFeed {
                title: f.title.clone(),
                xml_url: f.url.clone(),
                html_url: f.site_url.clone(),
                category: f.category.clone(),
            })
            .collect();
        export_opml(&entries)
    }

    /// Imports subscriptions from OPML XML, skipping duplicates. Returns `(added, total_found)`.
    pub fn import_opml_xml(&mut self, xml: &str) -> (usize, usize) {
        let entries = parse_opml(xml);
        let total = entries.len();
        let mut added = 0usize;
        for entry in entries {
            if let Ok((_, is_new)) = self.add_or_get_subscription(
                &entry.xml_url,
                Some(&entry.title),
                Some(&entry.category),
            ) {
                if is_new {
                    added += 1;
                }
            }
        }
        (added, total)
    }

    /// Serializes feeds, cached articles, and flags into a compact line-oriented plain-text format.
    pub fn serialize_state(&self) -> String {
        let mut out = String::new();
        out.push_str("FMRSS_V1\n");
        for f in &self.feeds {
            out.push_str(&format!(
                "F\t{}\t{}\t{}\t{}\t{}\t{}\t{:06x}\t{}\t{}\n",
                f.id,
                esc_field(&f.title),
                esc_field(&f.url),
                esc_field(&f.site_url),
                esc_field(&f.description),
                esc_field(&f.category),
                f.accent_rgb,
                f.format.code(),
                esc_field(&f.last_sync_note),
            ));
        }
        for a in &self.articles {
            let tags_joined = a.tags.join(",");
            out.push_str(&format!(
                "A\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                a.id,
                a.feed_id,
                if a.read { 1 } else { 0 },
                if a.starred { 1 } else { 0 },
                esc_field(&a.guid),
                esc_field(&a.title),
                esc_field(&a.link),
                esc_field(&a.author),
                esc_field(&a.published),
                esc_field(&a.summary),
                esc_field(&a.content),
                esc_field(&tags_joined),
            ));
        }
        out
    }

    /// Deserializes previously saved state. Returns `None` if input is empty or corrupt.
    pub fn deserialize_state(raw: &str) -> Option<Self> {
        let mut lines = raw.lines();
        if lines.next()?.trim() != "FMRSS_V1" {
            return None;
        }
        let mut feeds = Vec::new();
        let mut articles = Vec::new();
        let mut max_fid = 0u64;
        let mut max_aid = 0u64;

        for line in lines {
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.first().copied() {
                Some("F") if parts.len() >= 10 => {
                    let id = parts[1].parse::<u64>().ok()?;
                    max_fid = max_fid.max(id);
                    let accent_rgb = u32::from_str_radix(parts[7], 16).unwrap_or(0x38BDF8);
                    feeds.push(Feed {
                        id,
                        title: unesc_field(parts[2]),
                        url: unesc_field(parts[3]),
                        site_url: unesc_field(parts[4]),
                        description: unesc_field(parts[5]),
                        category: unesc_field(parts[6]),
                        accent_rgb,
                        format: FeedFormat::from_code(parts[8]),
                        last_sync_note: unesc_field(parts[9]),
                    });
                }
                Some("A") if parts.len() >= 13 => {
                    let id = parts[1].parse::<u64>().ok()?;
                    let feed_id = parts[2].parse::<u64>().ok()?;
                    max_aid = max_aid.max(id);
                    let tags_str = unesc_field(parts[12]);
                    let tags = if tags_str.is_empty() {
                        Vec::new()
                    } else {
                        tags_str
                            .split(',')
                            .map(|t| t.trim().to_string())
                            .filter(|t| !t.is_empty())
                            .collect()
                    };
                    articles.push(Article {
                        id,
                        feed_id,
                        read: parts[3] == "1",
                        starred: parts[4] == "1",
                        guid: unesc_field(parts[5]),
                        title: unesc_field(parts[6]),
                        link: unesc_field(parts[7]),
                        author: unesc_field(parts[8]),
                        published: unesc_field(parts[9]),
                        summary: unesc_field(parts[10]),
                        content: unesc_field(parts[11]),
                        tags,
                    });
                }
                _ => {}
            }
        }

        if feeds.is_empty() {
            return None;
        }
        let first_aid = articles.first().map(|a| a.id);
        let mut st = Self {
            feeds,
            articles,
            next_feed_id: max_fid + 1,
            next_article_id: max_aid + 1,
            view: SidebarView::All,
            filter: FilterMode::All,
            search_query: String::new(),
            selected_article_id: first_aid,
            show_add_bar: false,
            add_url_input: String::new(),
            input_focus: InputFocus::None,
            focus_pane: FocusPane::ArticleList,
            sidebar_scroll: 0,
            list_scroll: 0,
            reader_scroll: 0,
            status_msg: String::new(),
            sync_badge: SyncBadge::Cached,
            sem_log: SemanticLogger::new("rssreader"),
        };
        st.update_default_status();
        Some(st)
    }

    pub fn max_sidebar_scroll(&self, lo: &crate::layout::Layout) -> i32 {
        ((self.feeds.len() as i32) * crate::layout::FEED_ROW_STEP
            - lo.feeds_viewport.height()
            + 8)
        .max(0)
    }

    pub fn max_list_scroll(&self, lo: &crate::layout::Layout, visible_articles: usize) -> i32 {
        ((visible_articles as i32) * crate::layout::CARD_STEP
            - lo.cards_viewport.height()
            + 12)
        .max(0)
    }

    /// Resolve a feed by 0-based index, feed ID, or case-insensitive title/URL substring.
    pub fn resolve_feed_id(&self, arg: &str) -> Option<u64> {
        let s = arg.trim();
        if s.is_empty() {
            return None;
        }
        if let Ok(n) = s.parse::<usize>() {
            if let Some(f) = self.feeds.get(n) {
                return Some(f.id);
            }
            if let Some(f) = self.feeds.iter().find(|f| f.id == n as u64) {
                return Some(f.id);
            }
        }
        let low = s.to_ascii_lowercase();
        self.feeds
            .iter()
            .find(|f| {
                f.title.to_ascii_lowercase().contains(&low)
                    || f.url.to_ascii_lowercase().contains(&low)
            })
            .map(|f| f.id)
    }
}

pub fn normalize_feed_url(raw: &str) -> Result<String, &'static str> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("Enter a feed URL (https://...)");
    }
    if s.contains(' ') || s.contains('\t') || s.contains('\n') {
        return Err("Feed URL cannot contain whitespace");
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        let rest = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
            .unwrap_or("");
        if rest.is_empty() || !rest.contains('.') && !rest.starts_with("localhost") && !rest.starts_with("127.") && !rest.starts_with("10.") {
            return Err("Invalid host in feed URL");
        }
        Ok(s.to_string())
    } else if s.contains('.') {
        Ok(format!("https://{}", s))
    } else {
        Err("URL must start with http:// or https://")
    }
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    haystack.to_ascii_lowercase().contains(needle_lower)
}

fn esc_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unesc_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Wraps structured plain-text article content into styled visual lines using an arbitrary
/// text width measurement closure (proportional FreeModOS Sans on bare metal, fixed width in tests).
pub fn wrap_article_body<F>(content: &str, max_px: i32, measure: F) -> Vec<WrappedLine>
where
    F: Fn(&str) -> i32,
{
    let mut out = Vec::new();
    let max_px = max_px.max(48);

    for raw_line in content.split('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out.push(WrappedLine {
                kind: StyledLineKind::Blank,
                text: String::new(),
            });
            continue;
        }
        let (kind, body, width_budget) = if let Some(q) = trimmed.strip_prefix("> ") {
            (StyledLineKind::Quote, q.trim(), (max_px - 18).max(40))
        } else if let Some(b) = trimmed.strip_prefix("- ") {
            (StyledLineKind::Bullet, b.trim(), (max_px - 16).max(40))
        } else {
            (StyledLineKind::Normal, trimmed, max_px)
        };

        let wrapped = wrap_single_paragraph(body, width_budget, &measure);
        for (idx, line) in wrapped.into_iter().enumerate() {
            let line_kind = if kind == StyledLineKind::Bullet && idx > 0 {
                StyledLineKind::BulletCont
            } else {
                kind.clone()
            };
            out.push(WrappedLine {
                kind: line_kind,
                text: line,
            });
        }
    }
    out
}

/// Wraps a single paragraph into lines that fit within `max_px`, cleanly splitting overlong tokens.
pub fn wrap_single_paragraph<F>(text: &str, max_px: i32, measure: &F) -> Vec<String>
where
    F: Fn(&str) -> i32,
{
    let mut lines = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        if current.is_empty() {
            if measure(word) <= max_px {
                current.push_str(word);
            } else {
                split_long_word(word, max_px, measure, &mut lines, &mut current);
            }
        } else {
            let mut candidate = current.clone();
            candidate.push(' ');
            candidate.push_str(word);
            if measure(&candidate) <= max_px {
                current = candidate;
            } else {
                lines.push(core::mem::take(&mut current));
                if measure(word) <= max_px {
                    current.push_str(word);
                } else {
                    split_long_word(word, max_px, measure, &mut lines, &mut current);
                }
            }
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn split_long_word<F>(
    word: &str,
    max_px: i32,
    measure: &F,
    lines: &mut Vec<String>,
    current: &mut String,
) where
    F: Fn(&str) -> i32,
{
    for ch in word.chars() {
        let mut next = current.clone();
        next.push(ch);
        if !current.is_empty() && measure(&next) > max_px {
            lines.push(core::mem::take(current));
        }
        current.push(ch);
    }
}

/// Truncates text with `"..."` to fit inside `max_px`.
pub fn truncate_to_width<F>(text: &str, max_px: i32, measure: F) -> String
where
    F: Fn(&str) -> i32,
{
    if measure(text) <= max_px {
        return text.to_string();
    }
    let ell_w = measure("...");
    if max_px <= ell_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut next = out.clone();
        next.push(ch);
        if measure(&next) + ell_w > max_px {
            break;
        }
        out = next;
    }
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{HitTarget, Layout, WIDTH, WIN_X, WIN_Y};
    use crate::xml::{decode_entities, format_short_date, html_to_readable_text, parse_feed_xml};

    #[test]
    fn parses_rss2_with_cdata_entities_and_categories() {
        let xml = r#"<?xml version="1.0"?>
        <rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/">
          <channel>
            <title>Kernel &amp; Rust</title>
            <link>https://example.org</link>
            <description>Systems notes</description>
            <item>
              <title>Fast &lt;IPC&gt; Channels &#x2014; Part 1</title>
              <link>https://example.org/ipc-1</link>
              <guid>guid-ipc-1</guid>
              <pubDate>Thu, 24 Dec 2026 09:15:00 GMT</pubDate>
              <dc:creator>Ada Lovelace</dc:creator>
              <category>Kernel</category>
              <category>Rust</category>
              <description>Short summary.</description>
              <content:encoded><![CDATA[<p>Hello <b>world</b>!</p><script>alert(1)</script><blockquote>Zero copy wins.</blockquote><ul><li>One</li><li>Two</li></ul>]]></content:encoded>
            </item>
          </channel>
        </rss>"#;

        let feed = parse_feed_xml(xml, "https://example.org/rss.xml").expect("rss parse");
        assert_eq!(feed.format, FeedFormat::Rss2);
        assert_eq!(feed.title, "Kernel & Rust");
        assert_eq!(feed.items.len(), 1);
        let item = &feed.items[0];
        assert_eq!(item.title, "Fast <IPC> Channels — Part 1");
        assert_eq!(item.author, "Ada Lovelace");
        assert_eq!(item.published, "Dec 24, 2026");
        assert_eq!(item.tags, alloc::vec!["Kernel", "Rust"]);
        assert!(!item.content.contains("alert(1)"));
        assert!(item.content.contains("Hello world!"));
        assert!(item.content.contains("> Zero copy wins."));
        assert!(item.content.contains("- One"));
    }

    #[test]
    fn parses_atom1_entries_links_and_dates() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Atom Weekly</title>
          <subtitle>Clean syndication</subtitle>
          <link href="https://atom.example/feed.xml" rel="self"/>
          <link href="https://atom.example/" rel="alternate"/>
          <entry>
            <id>tag:atom.example,2026:1</id>
            <title>RFC 4287 Still Shines</title>
            <link rel="enclosure" href="https://atom.example/audio.mp3"/>
            <link rel="alternate" href="https://atom.example/rfc4287"/>
            <published>2026-12-05T12:00:00Z</published>
            <author><name>Grace Hopper</name></author>
            <category term="standards" label="Open Standards"/>
            <summary>Atom summary text.</summary>
            <content type="html">&lt;p&gt;Full &amp;amp; clean Atom body.&lt;/p&gt;</content>
          </entry>
        </feed>"#;

        let feed = parse_feed_xml(xml, "https://atom.example/feed.xml").expect("atom parse");
        assert_eq!(feed.format, FeedFormat::Atom1);
        assert_eq!(feed.title, "Atom Weekly");
        assert_eq!(feed.site_url, "https://atom.example/");
        assert_eq!(feed.items.len(), 1);
        let item = &feed.items[0];
        assert_eq!(item.link, "https://atom.example/rfc4287");
        assert_eq!(item.author, "Grace Hopper");
        assert_eq!(item.published, "Dec 5, 2026");
        assert_eq!(item.tags, alloc::vec!["Open Standards"]);
        assert!(item.content.contains("Full & clean Atom body."));
    }

    #[test]
    fn handles_malformed_and_empty_xml_without_panicking() {
        assert!(parse_feed_xml("", "https://bad.example").is_err());
        assert!(parse_feed_xml("<html><body>not a feed</body></html>", "https://bad.example").is_err());
        // Unclosed tags and truncated CDATA must never panic
        let partial = "<rss><channel><title>Cut<![CDATA[unclosed";
        let res = parse_feed_xml(partial, "https://partial.example");
        assert!(res.is_ok());
        assert_eq!(decode_entities("a &unknown; &#999999999; &#65; &amp;"), "a &unknown; &#999999999; A &");
        assert_eq!(format_short_date(""), "Recent");
        assert_eq!(html_to_readable_text("<style>body{color:red}</style><p>Safe</p>"), "Safe");
    }

    #[test]
    fn opml_export_and_import_round_trip_with_nested_folders() {
        let mut st = ReaderState::with_samples();
        let initial_count = st.feeds.len();
        assert_eq!(initial_count, 5);

        let exported = st.export_opml_xml();
        assert!(exported.contains("<opml version=\"2.0\">"));
        assert!(exported.contains("xmlUrl=\"https://freemodos.org/blog/atom.xml\""));

        // Re-importing same OPML adds 0 duplicates
        let (added_dup, found_dup) = st.import_opml_xml(&exported);
        assert_eq!(found_dup, 5);
        assert_eq!(added_dup, 0);

        // Importing nested folder OPML adds new unique feeds with category preserved
        let nested_opml = r#"<?xml version="1.0"?>
        <opml version="2.0">
          <body>
            <outline text="Tech News">
              <outline type="rss" text="LWN" xmlUrl="https://lwn.net/headlines/rss" htmlUrl="https://lwn.net"/>
              <outline type="rss" text="Existing" xmlUrl="https://freemodos.org/blog/atom.xml"/>
            </outline>
          </body>
        </opml>"#;
        let (added, found) = st.import_opml_xml(nested_opml);
        assert_eq!(found, 2);
        assert_eq!(added, 1);
        let lwn = st.feeds.iter().find(|f| f.url == "https://lwn.net/headlines/rss").unwrap();
        assert_eq!(lwn.category, "Tech News");
        assert_eq!(lwn.title, "LWN");
    }

    #[test]
    fn built_in_samples_load_and_support_filtering_search_read_star() {
        let mut st = ReaderState::with_samples();
        assert_eq!(st.feeds.len(), 5);
        assert_eq!(st.articles.len(), 15);
        assert_eq!(st.unread_total(), 10);
        assert_eq!(st.starred_total(), 2);

        // Search query filters across title/tags/author
        st.search_query = String::from("ml-dsa");
        let hits = st.visible_article_ids();
        assert!(!hits.is_empty());
        assert!(hits.len() < 15);

        st.search_query.clear();
        st.select_view(SidebarView::Starred);
        assert_eq!(st.visible_article_ids().len(), 2);

        // Toggle star removes one starred item
        let first_star_id = st.visible_article_ids()[0];
        st.toggle_star(first_star_id);
        assert_eq!(st.starred_total(), 1);

        // Switch back to All and mark everything read
        st.select_view(SidebarView::All);
        let marked = st.mark_current_view_read();
        assert_eq!(marked, 10);
        assert_eq!(st.unread_total(), 0);
    }

    #[test]
    fn merge_deduplicates_and_preserves_read_and_star_flags() {
        let mut st = ReaderState::with_samples();
        let fid = st.feeds[0].id;
        let first_art_id = st.articles.iter().find(|a| a.feed_id == fid).unwrap().id;
        st.select_article(first_art_id, true);
        let was_starred = st.articles.iter().find(|a| a.id == first_art_id).unwrap().starred;

        let refreshed_xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>FreeModOS Engineering</title>
          <entry>
            <id>urn:freemodos:post:2026-12-24-uitk-apps</id>
            <title>Building Zero-Float Native Desktop Apps with uitk and Shared Memory Surfaces</title>
            <link href="https://freemodos.org/blog/native-uitk-apps"/>
            <content>Existing item</content>
          </entry>
          <entry>
            <id>urn:freemodos:post:2026-12-25-new-release</id>
            <title>RSS Reader 0.1.0 Ships on FreeModOS</title>
            <link href="https://freemodos.org/blog/rssreader-010"/>
            <published>2026-12-25T01:00:00Z</published>
            <content>Fresh holiday release.</content>
          </entry>
        </feed>"#;
        let parsed = parse_feed_xml(refreshed_xml, "https://freemodos.org/blog/atom.xml").unwrap();
        let added = st.merge_parsed_feed(fid, parsed);
        assert_eq!(added, 1);
        assert_eq!(st.articles[0].title, "RSS Reader 0.1.0 Ships on FreeModOS");
        assert!(!st.articles[0].read);

        let orig = st.articles.iter().find(|a| a.id == first_art_id).unwrap();
        assert!(orig.read);
        assert_eq!(orig.starred, was_starred);
    }

    #[test]
    fn state_serialization_round_trips_cleanly() {
        let mut st = ReaderState::with_samples();
        st.toggle_read_selected();
        let (fid, added) = st
            .add_or_get_subscription("blog.rust-lang.org/feed.xml", Some("Rust Blog"), Some("Rust"))
            .unwrap();
        assert!(added);
        assert_eq!(st.feed_by_id(fid).unwrap().url, "https://blog.rust-lang.org/feed.xml");

        let saved = st.serialize_state();
        let loaded = ReaderState::deserialize_state(&saved).expect("deserialize");
        assert_eq!(loaded.feeds.len(), st.feeds.len());
        assert_eq!(loaded.articles.len(), st.articles.len());
        assert_eq!(loaded.unread_total(), st.unread_total());
        assert_eq!(loaded.starred_total(), st.starred_total());
        assert!(ReaderState::deserialize_state("GARBAGE").is_none());
    }

    #[test]
    fn layout_hit_testing_and_word_wrapping_are_consistent() {
        let lo = Layout::compute(false);
        assert!(lo.reader_pane.right <= WIDTH as i32);
        assert!(lo.toolbar.bottom == lo.sidebar.top);

        // Verify exact click coordinate of 2nd article card (for QEMU live click check!)
        let card1 = lo.article_card_rect(1, 0);
        let cx = (card1.left + card1.right) / 2;
        let cy = (card1.top + card1.bottom) / 2;
        assert_eq!(
            lo.hit_test(cx, cy, 5, 0, 15, 0, false, true),
            Some(HitTarget::ArticleCard(1))
        );
        // Verify screen coordinate stays well inside 1024x768
        assert!(WIN_X + cx < 1024 && WIN_Y + cy < 768);

        // Verify star button inside card 1 hits ArticleStar(1)
        let star1 = lo.article_star_rect(card1);
        assert_eq!(
            lo.hit_test(star1.left + 4, star1.top + 4, 5, 0, 15, 0, false, true),
            Some(HitTarget::ArticleStar(1))
        );

        // Verify add-bar drawer hit targets
        let lo_add = Layout::compute(true);
        assert_eq!(
            lo_add.hit_test(
                lo_add.add_presets[0].left + 5,
                lo_add.add_presets[0].top + 5,
                5, 0, 15, 0, false, true
            ),
            Some(HitTarget::AddPreset(0))
        );

        // Verify word wrap respects pixel width and preserves quote/bullet kinds
        let wrapped = wrap_article_body(
            "Hello world this is a test paragraph\n\n> Quoted line here\n- Bullet item one that wraps onto a second line",
            120,
            |s| (s.chars().count() as i32) * 8,
        );
        assert!(wrapped.iter().any(|l| l.kind == StyledLineKind::Quote));
        assert!(wrapped.iter().any(|l| l.kind == StyledLineKind::Bullet));
        assert!(wrapped.iter().any(|l| l.kind == StyledLineKind::BulletCont));
        assert!(wrapped.iter().any(|l| l.kind == StyledLineKind::Blank));
        for line in &wrapped {
            assert!((line.text.chars().count() as i32) * 8 <= 120);
        }
    }

    #[test]
    fn navigation_unsubscribe_and_truncation_work_cleanly() {
        let mut st = ReaderState::with_samples();
        let first_id = st.selected_article_id.unwrap();
        assert!(st.step_article(1));
        assert_ne!(st.selected_article_id.unwrap(), first_id);

        // Step across sidebar views and unsubscribe from first feed
        st.step_sidebar_feed(3); // All -> Unread -> Starred -> Feed[0]
        assert!(matches!(st.view, SidebarView::Feed(_)));
        let removed_name = st.remove_selected_feed().expect("removed feed");
        assert!(!removed_name.is_empty());
        assert_eq!(st.feeds.len(), 4);
        assert_eq!(st.view, SidebarView::All);

        // Truncate respects pixel limit
        let trunc = truncate_to_width("A very long feed title that must truncate cleanly", 80, |s| {
            (s.chars().count() as i32) * 8
        });
        assert!(trunc.ends_with("..."));
        assert!((trunc.chars().count() as i32) * 8 <= 80);
    }
}
