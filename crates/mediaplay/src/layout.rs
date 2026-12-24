//! Deterministic window layout geometry and hit-testing for MediaPlay Studio.
//! Compiles on both host (`cargo test`) and FreeModOS (`target_os = "none"`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const PLAYLIST_VISIBLE_ROWS: usize = 9;
pub const SUBTITLE_VISIBLE_ROWS: usize = 6;
pub const CHAPTER_VISIBLE_ROWS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Playlist,
    Subtitles,
    Chapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top toolbar
    BtnScanHome,
    BtnOsd,
    BtnSave,
    BtnSubToggle,

    // Left media pane
    Viewport,
    Scrubber,
    BtnPrevTrack,
    BtnSeekBack,
    BtnPlayPause,
    BtnSeekFwd,
    BtnNextTrack,
    BtnPrevChapter,
    BtnNextChapter,
    BtnSpeed,
    BtnLoopMode,
    BtnAbLoop,

    // Secondary transport row
    BtnMute,
    VolumeBar,
    BtnFrameBack,
    BtnFrameFwd,
    BtnSubDelayMinus,
    BtnSubDelayPlus,
    BtnSubToggleSmall,

    // Right inspector tabs
    TabPlaylist,
    TabSubtitles,
    TabChapters,

    // Playlist actions & rows
    BtnPlAddDemo,
    BtnPlUp,
    BtnPlDown,
    BtnPlRemove,
    BtnPlShuffle,
    PlaylistRow(usize),

    // Subtitle inspector actions, rows & inline editor
    BtnSubAddCue,
    BtnSubDelCue,
    BtnSubShiftBack,
    BtnSubShiftFwd,
    BtnSubExport,
    SubtitleRow(usize),
    BtnSubStartMinus,
    BtnSubStartPlus,
    BtnSubEndMinus,
    BtnSubEndPlus,
    BtnSubSyncNow,
    SubTextInput,

    // Chapter inspector actions, rows & inline rename
    BtnChAddHere,
    BtnChDel,
    ChapterRow(usize),
    ChNameInput,
    BtnChApplyName,
}

#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub toolbar: Rect,
    pub footer: Rect,

    // Toolbar buttons
    pub btn_scan: Rect,
    pub btn_osd: Rect,
    pub btn_sub_top: Rect,
    pub btn_save: Rect,

    // Left column
    pub viewport: Rect,
    pub timeline_info: Rect,
    pub scrubber: Rect,
    pub btn_prev_track: Rect,
    pub btn_seek_back: Rect,
    pub btn_play_pause: Rect,
    pub btn_seek_fwd: Rect,
    pub btn_next_track: Rect,
    pub btn_prev_ch: Rect,
    pub btn_next_ch: Rect,
    pub btn_speed: Rect,
    pub btn_loop: Rect,
    pub btn_ab: Rect,

    pub btn_mute: Rect,
    pub volume_bar: Rect,
    pub volume_label: Rect,
    pub btn_frame_back: Rect,
    pub btn_frame_fwd: Rect,
    pub btn_sub_delay_minus: Rect,
    pub sub_delay_label: Rect,
    pub btn_sub_delay_plus: Rect,
    pub btn_sub_small: Rect,

    pub ticker_bar: Rect,

    // Right column
    pub tab_playlist: Rect,
    pub tab_subtitles: Rect,
    pub tab_chapters: Rect,
    pub panel_body: Rect,

    // Playlist sub-layout
    pub btn_pl_add: Rect,
    pub btn_pl_up: Rect,
    pub btn_pl_down: Rect,
    pub btn_pl_del: Rect,
    pub btn_pl_shuffle: Rect,
    pub pl_list: Rect,
    pub pl_meta: Rect,

    // Subtitle sub-layout
    pub btn_sub_add: Rect,
    pub btn_sub_del: Rect,
    pub btn_sub_shift_back: Rect,
    pub btn_sub_shift_fwd: Rect,
    pub btn_sub_export: Rect,
    pub sub_list: Rect,
    pub sub_editor_box: Rect,
    pub btn_sub_s_minus: Rect,
    pub btn_sub_s_plus: Rect,
    pub btn_sub_e_minus: Rect,
    pub btn_sub_e_plus: Rect,
    pub btn_sub_sync: Rect,
    pub sub_text_input: Rect,

    // Chapter sub-layout
    pub btn_ch_add: Rect,
    pub btn_ch_del: Rect,
    pub ch_list: Rect,
    pub ch_editor_box: Rect,
    pub ch_name_input: Rect,
    pub btn_ch_apply: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        let w = WIN_W as i32;
        let h = WIN_H as i32;
        let toolbar = Rect::from_xywh(1, TITLEBAR_H, w - 2, 36);
        let footer = Rect::from_xywh(1, h - 32, w - 2, 31);

        // Top-right toolbar buttons (y = 38, h = 24)
        let ty = TITLEBAR_H + 6;
        let btn_save = Rect::from_xywh(w - 68, ty, 58, 24);
        let btn_sub_top = Rect::from_xywh(btn_save.left - 58, ty, 52, 24);
        let btn_osd = Rect::from_xywh(btn_sub_top.left - 76, ty, 70, 24);
        let btn_scan = Rect::from_xywh(btn_osd.left - 96, ty, 90, 24);

        // Left column: x = 10..506 (w = 496)
        let lx = 10;
        let lw = 496;
        let viewport = Rect::from_xywh(lx, 76, lw, 288);
        let timeline_info = Rect::from_xywh(lx, 370, lw, 18);
        let scrubber = Rect::from_xywh(lx, 390, lw, 24);

        // Transport row 1: y = 420, h = 30
        let r1y = 420;
        let btn_prev_track = Rect::from_xywh(lx, r1y, 34, 30);
        let btn_seek_back = Rect::from_xywh(lx + 38, r1y, 40, 30);
        let btn_play_pause = Rect::from_xywh(lx + 82, r1y, 76, 30);
        let btn_seek_fwd = Rect::from_xywh(lx + 162, r1y, 40, 30);
        let btn_next_track = Rect::from_xywh(lx + 206, r1y, 34, 30);

        let btn_prev_ch = Rect::from_xywh(lx + 248, r1y, 38, 30);
        let btn_next_ch = Rect::from_xywh(lx + 290, r1y, 38, 30);

        let btn_speed = Rect::from_xywh(lx + 336, r1y, 52, 30);
        let btn_loop = Rect::from_xywh(lx + 392, r1y, 60, 30);
        let btn_ab = Rect::from_xywh(lx + 456, r1y, 40, 30);

        // Transport row 2: y = 456, h = 28
        let r2y = 456;
        let btn_mute = Rect::from_xywh(lx, r2y, 54, 28);
        let volume_bar = Rect::from_xywh(lx + 60, r2y + 4, 88, 20);
        let volume_label = Rect::from_xywh(lx + 152, r2y, 38, 28);

        let btn_frame_back = Rect::from_xywh(lx + 196, r2y, 34, 28);
        let btn_frame_fwd = Rect::from_xywh(lx + 234, r2y, 34, 28);

        let btn_sub_delay_minus = Rect::from_xywh(lx + 276, r2y, 56, 28);
        let sub_delay_label = Rect::from_xywh(lx + 334, r2y, 54, 28);
        let btn_sub_delay_plus = Rect::from_xywh(lx + 390, r2y, 50, 28);
        let btn_sub_small = Rect::from_xywh(lx + 446, r2y, 50, 28);

        let ticker_bar = Rect::from_xywh(lx, 490, lw, 30);

        // Right column: x = 516..810 (w = 294)
        let rx = 516;
        let rw = 294;
        let tab_w = rw / 3; // 98 each
        let tab_playlist = Rect::from_xywh(rx, 76, tab_w, 30);
        let tab_subtitles = Rect::from_xywh(rx + tab_w, 76, tab_w, 30);
        let tab_chapters = Rect::from_xywh(rx + tab_w * 2, 76, rw - tab_w * 2, 30);
        let panel_body = Rect::from_xywh(rx, 106, rw, 414);

        // Inside panel body: padded by 8px -> x = 524..802 (w = 278)
        let px = rx + 8;
        let pw = rw - 16;
        let py = 114;

        // Playlist panel
        let btn_pl_add = Rect::from_xywh(px, py, 64, 26);
        let btn_pl_up = Rect::from_xywh(px + 68, py, 34, 26);
        let btn_pl_down = Rect::from_xywh(px + 106, py, 34, 26);
        let btn_pl_del = Rect::from_xywh(px + 144, py, 44, 26);
        let btn_pl_shuffle = Rect::from_xywh(px + 192, py, 86, 26);
        let pl_list = Rect::from_xywh(px, py + 32, pw, 315); // 9 rows * 35px
        let pl_meta = Rect::from_xywh(px, py + 353, pw, 47);

        // Subtitles panel
        let btn_sub_add = Rect::from_xywh(px, py, 50, 26);
        let btn_sub_del = Rect::from_xywh(px + 54, py, 38, 26);
        let btn_sub_shift_back = Rect::from_xywh(px + 96, py, 50, 26);
        let btn_sub_shift_fwd = Rect::from_xywh(px + 150, py, 50, 26);
        let btn_sub_export = Rect::from_xywh(px + 204, py, 74, 26);
        let sub_list = Rect::from_xywh(px, py + 32, pw, 228); // 6 rows * 38px
        let sub_editor_box = Rect::from_xywh(px, py + 266, pw, 134);
        let sy = py + 292;
        let btn_sub_s_minus = Rect::from_xywh(px + 8, sy, 42, 24);
        let btn_sub_s_plus = Rect::from_xywh(px + 54, sy, 42, 24);
        let btn_sub_e_minus = Rect::from_xywh(px + 102, sy, 42, 24);
        let btn_sub_e_plus = Rect::from_xywh(px + 148, sy, 42, 24);
        let btn_sub_sync = Rect::from_xywh(px + 196, sy, 74, 24);
        let sub_text_input = Rect::from_xywh(px + 8, sy + 52, pw - 16, 30);

        // Chapters panel
        let btn_ch_add = Rect::from_xywh(px, py, 140, 26);
        let btn_ch_del = Rect::from_xywh(px + 146, py, 132, 26);
        let ch_list = Rect::from_xywh(px, py + 32, pw, 280); // 7 rows * 40px
        let ch_editor_box = Rect::from_xywh(px, py + 318, pw, 82);
        let ch_name_input = Rect::from_xywh(px + 8, py + 356, pw - 74, 28);
        let btn_ch_apply = Rect::from_xywh(px + pw - 62, py + 356, 54, 28);

        Self {
            toolbar,
            footer,
            btn_scan,
            btn_osd,
            btn_sub_top,
            btn_save,
            viewport,
            timeline_info,
            scrubber,
            btn_prev_track,
            btn_seek_back,
            btn_play_pause,
            btn_seek_fwd,
            btn_next_track,
            btn_prev_ch,
            btn_next_ch,
            btn_speed,
            btn_loop,
            btn_ab,
            btn_mute,
            volume_bar,
            volume_label,
            btn_frame_back,
            btn_frame_fwd,
            btn_sub_delay_minus,
            sub_delay_label,
            btn_sub_delay_plus,
            btn_sub_small,
            ticker_bar,
            tab_playlist,
            tab_subtitles,
            tab_chapters,
            panel_body,
            btn_pl_add,
            btn_pl_up,
            btn_pl_down,
            btn_pl_del,
            btn_pl_shuffle,
            pl_list,
            pl_meta,
            btn_sub_add,
            btn_sub_del,
            btn_sub_shift_back,
            btn_sub_shift_fwd,
            btn_sub_export,
            sub_list,
            sub_editor_box,
            btn_sub_s_minus,
            btn_sub_s_plus,
            btn_sub_e_minus,
            btn_sub_e_plus,
            btn_sub_sync,
            sub_text_input,
            btn_ch_add,
            btn_ch_del,
            ch_list,
            ch_editor_box,
            ch_name_input,
            btn_ch_apply,
        }
    }

    pub fn playlist_row_rect(&self, visible_idx: usize) -> Rect {
        let row_h = 35;
        Rect::from_xywh(
            self.pl_list.left,
            self.pl_list.top + (visible_idx as i32) * row_h,
            self.pl_list.width(),
            row_h - 3,
        )
    }

    pub fn subtitle_row_rect(&self, visible_idx: usize) -> Rect {
        let row_h = 38;
        Rect::from_xywh(
            self.sub_list.left,
            self.sub_list.top + (visible_idx as i32) * row_h,
            self.sub_list.width(),
            row_h - 3,
        )
    }

    pub fn chapter_row_rect(&self, visible_idx: usize) -> Rect {
        let row_h = 40;
        Rect::from_xywh(
            self.ch_list.left,
            self.ch_list.top + (visible_idx as i32) * row_h,
            self.ch_list.width(),
            row_h - 4,
        )
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        tab: InspectorTab,
        pl_count: usize,
        pl_scroll: usize,
        sub_count: usize,
        sub_scroll: usize,
        ch_count: usize,
        ch_scroll: usize,
    ) -> Option<HitTarget> {
        let checks: &[(Rect, HitTarget)] = &[
            (self.btn_scan, HitTarget::BtnScanHome),
            (self.btn_osd, HitTarget::BtnOsd),
            (self.btn_sub_top, HitTarget::BtnSubToggle),
            (self.btn_save, HitTarget::BtnSave),
            (self.viewport, HitTarget::Viewport),
            (self.scrubber, HitTarget::Scrubber),
            (self.btn_prev_track, HitTarget::BtnPrevTrack),
            (self.btn_seek_back, HitTarget::BtnSeekBack),
            (self.btn_play_pause, HitTarget::BtnPlayPause),
            (self.btn_seek_fwd, HitTarget::BtnSeekFwd),
            (self.btn_next_track, HitTarget::BtnNextTrack),
            (self.btn_prev_ch, HitTarget::BtnPrevChapter),
            (self.btn_next_ch, HitTarget::BtnNextChapter),
            (self.btn_speed, HitTarget::BtnSpeed),
            (self.btn_loop, HitTarget::BtnLoopMode),
            (self.btn_ab, HitTarget::BtnAbLoop),
            (self.btn_mute, HitTarget::BtnMute),
            (self.volume_bar, HitTarget::VolumeBar),
            (self.btn_frame_back, HitTarget::BtnFrameBack),
            (self.btn_frame_fwd, HitTarget::BtnFrameFwd),
            (self.btn_sub_delay_minus, HitTarget::BtnSubDelayMinus),
            (self.btn_sub_delay_plus, HitTarget::BtnSubDelayPlus),
            (self.btn_sub_small, HitTarget::BtnSubToggleSmall),
            (self.tab_playlist, HitTarget::TabPlaylist),
            (self.tab_subtitles, HitTarget::TabSubtitles),
            (self.tab_chapters, HitTarget::TabChapters),
        ];
        for &(r, t) in checks {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }

        match tab {
            InspectorTab::Playlist => {
                for &(r, t) in &[
                    (self.btn_pl_add, HitTarget::BtnPlAddDemo),
                    (self.btn_pl_up, HitTarget::BtnPlUp),
                    (self.btn_pl_down, HitTarget::BtnPlDown),
                    (self.btn_pl_del, HitTarget::BtnPlRemove),
                    (self.btn_pl_shuffle, HitTarget::BtnPlShuffle),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
                for vis in 0..PLAYLIST_VISIBLE_ROWS {
                    let idx = pl_scroll + vis;
                    if idx >= pl_count {
                        break;
                    }
                    if self.playlist_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::PlaylistRow(idx));
                    }
                }
            }
            InspectorTab::Subtitles => {
                for &(r, t) in &[
                    (self.btn_sub_add, HitTarget::BtnSubAddCue),
                    (self.btn_sub_del, HitTarget::BtnSubDelCue),
                    (self.btn_sub_shift_back, HitTarget::BtnSubShiftBack),
                    (self.btn_sub_shift_fwd, HitTarget::BtnSubShiftFwd),
                    (self.btn_sub_export, HitTarget::BtnSubExport),
                    (self.btn_sub_s_minus, HitTarget::BtnSubStartMinus),
                    (self.btn_sub_s_plus, HitTarget::BtnSubStartPlus),
                    (self.btn_sub_e_minus, HitTarget::BtnSubEndMinus),
                    (self.btn_sub_e_plus, HitTarget::BtnSubEndPlus),
                    (self.btn_sub_sync, HitTarget::BtnSubSyncNow),
                    (self.sub_text_input, HitTarget::SubTextInput),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
                for vis in 0..SUBTITLE_VISIBLE_ROWS {
                    let idx = sub_scroll + vis;
                    if idx >= sub_count {
                        break;
                    }
                    if self.subtitle_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::SubtitleRow(idx));
                    }
                }
            }
            InspectorTab::Chapters => {
                for &(r, t) in &[
                    (self.btn_ch_add, HitTarget::BtnChAddHere),
                    (self.btn_ch_del, HitTarget::BtnChDel),
                    (self.ch_name_input, HitTarget::ChNameInput),
                    (self.btn_ch_apply, HitTarget::BtnChApplyName),
                ] {
                    if r.contains_point(x, y) {
                        return Some(t);
                    }
                }
                for vis in 0..CHAPTER_VISIBLE_ROWS {
                    let idx = ch_scroll + vis;
                    if idx >= ch_count {
                        break;
                    }
                    if self.chapter_row_rect(vis).contains_point(x, y) {
                        return Some(HitTarget::ChapterRow(idx));
                    }
                }
            }
        }
        None
    }

    pub fn scrub_ratio_milli(&self, x: i32) -> u32 {
        let w = self.scrubber.width().max(1);
        let rel = (x - self.scrubber.left).clamp(0, w);
        ((rel as u64 * 1000) / w as u64) as u32
    }

    pub fn volume_from_x(&self, x: i32) -> u8 {
        let w = self.volume_bar.width().max(1);
        let rel = (x - self.volume_bar.left).clamp(0, w);
        ((rel as u32 * 100) / w as u32).min(100) as u8
    }
}
