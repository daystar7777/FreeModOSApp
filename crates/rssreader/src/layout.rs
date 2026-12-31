//! Deterministic 3-pane desktop layout geometry and hit-testing (`no_std`, zero-float).

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 556;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_H: i32 = 38;
pub const ADD_BAR_H: i32 = 60;
pub const STATUS_H: i32 = 27;

pub const SIDEBAR_W: i32 = 204;
pub const LIST_W: i32 = 250;

pub const SMART_ROW_H: i32 = 28;
pub const SMART_ROW_STEP: i32 = 30;
pub const FEED_ROW_H: i32 = 28;
pub const FEED_ROW_STEP: i32 = 31;

pub const CARD_H: i32 = 64;
pub const CARD_STEP: i32 = 68;
pub const LIST_HEADER_H: i32 = 56;
pub const READER_HEADER_H: i32 = 124;

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Sidebar,
    ArticleList,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    BtnRefresh,
    BtnAddFeed,
    BtnMarkAllRead,
    BtnExportOpml,
    BtnImportOpml,
    SearchInput,
    SearchClear,
    AddUrlInput,
    AddSubmit,
    AddCancel,
    AddPreset(usize),
    SmartView(usize), // 0 = All, 1 = Unread, 2 = Starred
    FeedRow(usize),
    SidebarRemoveFeed,
    SidebarRestoreSamples,
    FilterTab(usize), // 0 = All, 1 = Unread, 2 = Starred
    ArticleCard(usize),
    ArticleStar(usize),
    ReaderStar,
    ReaderToggleRead,
    ReaderCopyLink,
    ReaderPrev,
    ReaderNext,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub toolbar: Rect,
    pub brand_badge: Rect,
    pub btn_refresh: Rect,
    pub btn_add_feed: Rect,
    pub btn_mark_read: Rect,
    pub btn_export_opml: Rect,
    pub btn_import_opml: Rect,
    pub search_input: Rect,
    pub search_clear: Rect,

    pub show_add_bar: bool,
    pub add_bar: Rect,
    pub add_url_input: Rect,
    pub add_submit: Rect,
    pub add_cancel: Rect,
    pub add_presets: [Rect; 3],

    pub sidebar: Rect,
    pub smart_rows: [Rect; 3],
    pub sidebar_feeds_header: Rect,
    pub feeds_viewport: Rect,
    pub sidebar_footer: Rect,
    pub sidebar_action_btn: Rect,

    pub list_pane: Rect,
    pub list_header: Rect,
    pub filter_tabs: [Rect; 3],
    pub cards_viewport: Rect,

    pub reader_pane: Rect,
    pub reader_header: Rect,
    pub reader_title_area: Rect,
    pub reader_meta_area: Rect,
    pub reader_star_btn: Rect,
    pub reader_read_btn: Rect,
    pub reader_copy_btn: Rect,
    pub reader_prev_btn: Rect,
    pub reader_next_btn: Rect,
    pub reader_body: Rect,

    pub status_bar: Rect,
    pub status_msg_area: Rect,
    pub status_badge_area: Rect,
}

impl Layout {
    pub fn compute(show_add_bar: bool) -> Self {
        let w = WIDTH as i32;
        let h = HEIGHT as i32;
        let toolbar = Rect::new(1, TITLEBAR_H, w - 1, TITLEBAR_H + TOOLBAR_H);
        let ty = TITLEBAR_H + 6;
        let bh = 26;

        let brand_badge = Rect::from_xywh(10, TITLEBAR_H + 7, 24, 24);
        let btn_refresh = Rect::from_xywh(40, ty, 68, bh);
        let btn_add_feed = Rect::from_xywh(114, ty, 90, bh);
        let btn_mark_read = Rect::from_xywh(210, ty, 102, bh);
        let btn_export_opml = Rect::from_xywh(318, ty, 96, bh);
        let btn_import_opml = Rect::from_xywh(420, ty, 96, bh);
        let search_input = Rect::from_xywh(524, ty, 260, bh);
        let search_clear = Rect::from_xywh(788, ty, 24, bh);

        let add_top = toolbar.bottom;
        let add_bar = if show_add_bar {
            Rect::new(1, add_top, w - 1, add_top + ADD_BAR_H)
        } else {
            Rect::EMPTY
        };
        let add_url_input = Rect::from_xywh(84, add_top + 6, 510, 26);
        let add_submit = Rect::from_xywh(600, add_top + 6, 108, 26);
        let add_cancel = Rect::from_xywh(714, add_top + 6, 94, 26);
        let add_presets = [
            Rect::from_xywh(110, add_top + 36, 90, 20),
            Rect::from_xywh(206, add_top + 36, 108, 20),
            Rect::from_xywh(320, add_top + 36, 82, 20),
        ];

        let ws_top = if show_add_bar {
            add_bar.bottom
        } else {
            toolbar.bottom
        };
        let ws_bottom = h - STATUS_H - 1;

        let sidebar = Rect::new(1, ws_top, 1 + SIDEBAR_W, ws_bottom);
        let smart_rows = [
            Rect::from_xywh(8, ws_top + 8, SIDEBAR_W - 16, SMART_ROW_H),
            Rect::from_xywh(8, ws_top + 8 + SMART_ROW_STEP, SIDEBAR_W - 16, SMART_ROW_H),
            Rect::from_xywh(8, ws_top + 8 + SMART_ROW_STEP * 2, SIDEBAR_W - 16, SMART_ROW_H),
        ];
        let feeds_top = ws_top + 8 + SMART_ROW_STEP * 3 + 24;
        let sidebar_feeds_header =
            Rect::new(sidebar.left + 10, feeds_top - 20, sidebar.right - 10, feeds_top - 2);
        let sidebar_footer = Rect::new(sidebar.left, ws_bottom - 32, sidebar.right, ws_bottom);
        let sidebar_action_btn = Rect::from_xywh(8, ws_bottom - 28, SIDEBAR_W - 16, 22);
        let feeds_viewport = Rect::new(sidebar.left, feeds_top, sidebar.right, sidebar_footer.top - 2);

        let list_left = sidebar.right + 1;
        let list_pane = Rect::new(list_left, ws_top, list_left + LIST_W, ws_bottom);
        let list_header = Rect::new(list_pane.left, ws_top, list_pane.right, ws_top + LIST_HEADER_H);
        let ft_y = ws_top + 27;
        let filter_tabs = [
            Rect::from_xywh(list_pane.left + 8, ft_y, 72, 23),
            Rect::from_xywh(list_pane.left + 86, ft_y, 76, 23),
            Rect::from_xywh(list_pane.left + 168, ft_y, 74, 23),
        ];
        let cards_viewport = Rect::new(list_pane.left, list_header.bottom + 2, list_pane.right, ws_bottom - 8);

        let reader_left = list_pane.right + 1;
        let reader_pane = Rect::new(reader_left, ws_top, w - 1, ws_bottom);
        let reader_header = Rect::new(reader_pane.left, ws_top, reader_pane.right, ws_top + READER_HEADER_H);
        let reader_title_area =
            Rect::from_xywh(reader_pane.left + 14, ws_top + 8, reader_pane.width() - 28, 60);
        let reader_meta_area =
            Rect::from_xywh(reader_pane.left + 14, ws_top + 70, reader_pane.width() - 28, 18);
        let act_y = ws_top + 94;
        let reader_star_btn = Rect::from_xywh(reader_pane.left + 14, act_y, 78, 24);
        let reader_read_btn = Rect::from_xywh(reader_pane.left + 98, act_y, 92, 24);
        let reader_copy_btn = Rect::from_xywh(reader_pane.left + 196, act_y, 84, 24);
        let reader_prev_btn = Rect::from_xywh(reader_pane.right - 68, act_y, 26, 24);
        let reader_next_btn = Rect::from_xywh(reader_pane.right - 36, act_y, 26, 24);
        let reader_body = Rect::new(reader_pane.left, reader_header.bottom + 4, reader_pane.right, ws_bottom - 8);

        let status_bar = Rect::new(1, ws_bottom + 1, w - 1, h - 1);
        let status_msg_area =
            Rect::new(status_bar.left + 4, status_bar.top + 2, status_bar.left + 540, status_bar.bottom - 2);
        let status_badge_area =
            Rect::new(status_bar.right - 124, status_bar.top + 2, status_bar.right - 4, status_bar.bottom - 2);

        Self {
            toolbar,
            brand_badge,
            btn_refresh,
            btn_add_feed,
            btn_mark_read,
            btn_export_opml,
            btn_import_opml,
            search_input,
            search_clear,
            show_add_bar,
            add_bar,
            add_url_input,
            add_submit,
            add_cancel,
            add_presets,
            sidebar,
            smart_rows,
            sidebar_feeds_header,
            feeds_viewport,
            sidebar_footer,
            sidebar_action_btn,
            list_pane,
            list_header,
            filter_tabs,
            cards_viewport,
            reader_pane,
            reader_header,
            reader_title_area,
            reader_meta_area,
            reader_star_btn,
            reader_read_btn,
            reader_copy_btn,
            reader_prev_btn,
            reader_next_btn,
            reader_body,
            status_bar,
            status_msg_area,
            status_badge_area,
        }
    }

    pub fn feed_row_rect(&self, index: usize, scroll_px: i32) -> Rect {
        let y = self.feeds_viewport.top + (index as i32) * FEED_ROW_STEP - scroll_px;
        Rect::from_xywh(self.sidebar.left + 8, y, SIDEBAR_W - 18, FEED_ROW_H)
    }

    pub fn article_card_rect(&self, visible_idx: usize, scroll_px: i32) -> Rect {
        let y = self.cards_viewport.top + 4 + (visible_idx as i32) * CARD_STEP - scroll_px;
        Rect::from_xywh(self.list_pane.left + 6, y, LIST_W - 18, CARD_H)
    }

    pub fn article_star_rect(&self, card: Rect) -> Rect {
        Rect::from_xywh(card.right - 22, card.top + 4, 18, 18)
    }

    pub fn pane_at(&self, x: i32, y: i32) -> Option<Pane> {
        if self.sidebar.contains_point(x, y) {
            Some(Pane::Sidebar)
        } else if self.list_pane.contains_point(x, y) {
            Some(Pane::ArticleList)
        } else if self.reader_pane.contains_point(x, y) {
            Some(Pane::Reader)
        } else {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        feed_count: usize,
        sidebar_scroll: i32,
        visible_articles: usize,
        list_scroll: i32,
        has_selected_feed: bool,
        has_selected_article: bool,
    ) -> Option<HitTarget> {
        if self.btn_refresh.contains_point(x, y) {
            return Some(HitTarget::BtnRefresh);
        }
        if self.btn_add_feed.contains_point(x, y) {
            return Some(HitTarget::BtnAddFeed);
        }
        if self.btn_mark_read.contains_point(x, y) {
            return Some(HitTarget::BtnMarkAllRead);
        }
        if self.btn_export_opml.contains_point(x, y) {
            return Some(HitTarget::BtnExportOpml);
        }
        if self.btn_import_opml.contains_point(x, y) {
            return Some(HitTarget::BtnImportOpml);
        }
        if self.search_clear.contains_point(x, y) {
            return Some(HitTarget::SearchClear);
        }
        if self.search_input.contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }

        if self.show_add_bar && self.add_bar.contains_point(x, y) {
            if self.add_url_input.contains_point(x, y) {
                return Some(HitTarget::AddUrlInput);
            }
            if self.add_submit.contains_point(x, y) {
                return Some(HitTarget::AddSubmit);
            }
            if self.add_cancel.contains_point(x, y) {
                return Some(HitTarget::AddCancel);
            }
            for (i, r) in self.add_presets.iter().enumerate() {
                if r.contains_point(x, y) {
                    return Some(HitTarget::AddPreset(i));
                }
            }
            return None;
        }

        if self.sidebar.contains_point(x, y) {
            for (i, r) in self.smart_rows.iter().enumerate() {
                if r.contains_point(x, y) {
                    return Some(HitTarget::SmartView(i));
                }
            }
            if self.sidebar_action_btn.contains_point(x, y) {
                if has_selected_feed {
                    return Some(HitTarget::SidebarRemoveFeed);
                } else {
                    return Some(HitTarget::SidebarRestoreSamples);
                }
            }
            if self.feeds_viewport.contains_point(x, y) {
                for i in 0..feed_count {
                    let r = self.feed_row_rect(i, sidebar_scroll);
                    if r.intersect(self.feeds_viewport).contains_point(x, y) {
                        return Some(HitTarget::FeedRow(i));
                    }
                }
            }
            return None;
        }

        if self.list_pane.contains_point(x, y) {
            for (i, r) in self.filter_tabs.iter().enumerate() {
                if r.contains_point(x, y) {
                    return Some(HitTarget::FilterTab(i));
                }
            }
            if self.cards_viewport.contains_point(x, y) {
                for i in 0..visible_articles {
                    let card = self.article_card_rect(i, list_scroll);
                    let vis = card.intersect(self.cards_viewport);
                    if vis.contains_point(x, y) {
                        if self.article_star_rect(card).contains_point(x, y) {
                            return Some(HitTarget::ArticleStar(i));
                        }
                        return Some(HitTarget::ArticleCard(i));
                    }
                }
            }
            return None;
        }

        if self.reader_pane.contains_point(x, y) && has_selected_article {
            if self.reader_star_btn.contains_point(x, y) {
                return Some(HitTarget::ReaderStar);
            }
            if self.reader_read_btn.contains_point(x, y) {
                return Some(HitTarget::ReaderToggleRead);
            }
            if self.reader_copy_btn.contains_point(x, y) {
                return Some(HitTarget::ReaderCopyLink);
            }
            if self.reader_prev_btn.contains_point(x, y) {
                return Some(HitTarget::ReaderPrev);
            }
            if self.reader_next_btn.contains_point(x, y) {
                return Some(HitTarget::ReaderNext);
            }
        }

        None
    }
}
