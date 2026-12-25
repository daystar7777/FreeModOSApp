//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` router for MediaPlay Studio.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`target_os = "none"`),
//! ensuring zero-coordinate LLM accessibility and deterministic layout/action verification.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::String;
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;

use crate::engine::{
    format_clock_ms, format_short_clock_ms, format_srt_ts, parse_srt_ts, AbLoop, EditFocus,
    LoopMode, PlayerState,
};
use crate::layout::{
    InspectorTab, Layout, CHAPTER_VISIBLE_ROWS, PLAYLIST_VISIBLE_ROWS, SUBTITLE_VISIBLE_ROWS,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs
// ---------------------------------------------------------------------------

// 10..19: Inspector Tabs
pub const NODE_TAB_PLAYLIST: u32 = 10;
pub const NODE_TAB_SUBTITLES: u32 = 11;
pub const NODE_TAB_CHAPTERS: u32 = 12;

// 20..29: Top Toolbar Controls
pub const NODE_BTN_SCAN: u32 = 20;
pub const NODE_BTN_OSD: u32 = 21;
pub const NODE_CHK_CAPTIONS: u32 = 22;
pub const NODE_BTN_SAVE: u32 = 23;

// 30..49: Transport Row 1 & Row 2 Controls
pub const NODE_BTN_PREV_TRACK: u32 = 30;
pub const NODE_BTN_SEEK_BACK: u32 = 31;
pub const NODE_BTN_PLAY_PAUSE: u32 = 32;
pub const NODE_BTN_SEEK_FWD: u32 = 33;
pub const NODE_BTN_NEXT_TRACK: u32 = 34;
pub const NODE_BTN_PREV_CH: u32 = 35;
pub const NODE_BTN_NEXT_CH: u32 = 36;
pub const NODE_BTN_SPEED: u32 = 37;
pub const NODE_BTN_LOOP: u32 = 38;
pub const NODE_BTN_AB: u32 = 39;

pub const NODE_CHK_MUTE: u32 = 40;
pub const NODE_BTN_FRAME_BACK: u32 = 42;
pub const NODE_BTN_FRAME_FWD: u32 = 43;
pub const NODE_BTN_SUB_DELAY_MINUS: u32 = 44;
pub const NODE_BTN_SUB_DELAY_PLUS: u32 = 45;
pub const NODE_CHK_SUB_SMALL: u32 = 46;

// 50..59 & 64..74: Context Inspector Action Buttons
pub const NODE_BTN_PL_ADD: u32 = 50;
pub const NODE_BTN_PL_UP: u32 = 51;
pub const NODE_BTN_PL_DOWN: u32 = 52;
pub const NODE_BTN_PL_DEL: u32 = 53;
pub const NODE_CHK_PL_SHUFFLE: u32 = 54;

pub const NODE_BTN_SUB_ADD: u32 = 55;
pub const NODE_BTN_SUB_DEL: u32 = 56;
pub const NODE_BTN_SUB_SHIFT_BACK: u32 = 57;
pub const NODE_BTN_SUB_SHIFT_FWD: u32 = 58;
pub const NODE_BTN_SUB_EXPORT: u32 = 59;

// 60..63: Sliders & Inline Textboxes (accept SetValue / Focus)
pub const NODE_SCRUBBER: u32 = 60;
pub const NODE_VOLUME_BAR: u32 = 61;
pub const NODE_SUB_TEXT_INPUT: u32 = 62;
pub const NODE_CH_NAME_INPUT: u32 = 63;

pub const NODE_BTN_SUB_S_MINUS: u32 = 64;
pub const NODE_BTN_SUB_S_PLUS: u32 = 65;
pub const NODE_BTN_SUB_E_MINUS: u32 = 66;
pub const NODE_BTN_SUB_E_PLUS: u32 = 67;
pub const NODE_BTN_SUB_SYNC: u32 = 68;

pub const NODE_BTN_CH_ADD: u32 = 70;
pub const NODE_BTN_CH_DEL: u32 = 71;
pub const NODE_BTN_CH_APPLY: u32 = 72;

// 80..119: Visible Inspector List Items
pub const NODE_PL_ROW_BASE: u32 = 80; // 80..88 (PLAYLIST_VISIBLE_ROWS = 9)
pub const NODE_SUB_ROW_BASE: u32 = 90; // 90..95 (SUBTITLE_VISIBLE_ROWS = 6)
pub const NODE_CH_ROW_BASE: u32 = 100; // 100..106 (CHAPTER_VISIBLE_ROWS = 7)

// 120..139: Readable State / Diagnostics / Output Readouts
pub const NODE_VIEWPORT: u32 = 120;
pub const NODE_NOW_PLAYING: u32 = 121;
pub const NODE_PLAYBACK_STATE: u32 = 122;
pub const NODE_VOLUME_READOUT: u32 = 123;
pub const NODE_SUB_DELAY_READOUT: u32 = 124;
pub const NODE_ACTIVE_SUBTITLE: u32 = 125;
pub const NODE_ACTIVE_LIST: u32 = 126;
pub const NODE_INSPECTOR_META: u32 = 127;
pub const NODE_STATUS: u32 = 128;

/// OS-side effect requested by a semantic action (executed by `app::main` on FreeModOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    ScanHome,
    SaveSession,
    ExportSrt,
    ResetPlayClock,
}

fn push_btn_val(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, value);
}

/// Build the complete deterministic OS-native Semantic UI tree for the current state.
pub fn build_semantic_tree(lo: &Layout, st: &PlayerState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    let cur = st.current();
    let dur_ms = cur.map(|c| c.duration_ms.max(1)).unwrap_or(1);
    let pct = ((st.position_ms.min(dur_ms) as u128 * 100) / dur_ms as u128) as u32;
    // Use 1-second granularity while playing so continuous playback stays <= 1 Hz semantic churn,
    // and tenth-of-second precision while paused for exact seek/frame-step verification.
    let time_str = if st.playing {
        format_short_clock_ms(st.position_ms)
    } else {
        format_clock_ms(st.position_ms)
    };

    // --- Top Toolbar Info & Controls ---
    let now_playing_rect = Rect::new(12, lo.toolbar.top + 4, lo.btn_scan.left - 8, lo.toolbar.bottom - 4);
    let now_playing_val = if let Some(c) = cur {
        format!("[{}] {} ({} · {})", c.kind.badge(), c.title, c.codec, c.resolution)
    } else {
        String::from("No media loaded")
    };
    tree.label_val(NODE_NOW_PLAYING, now_playing_rect, "Now Playing", &now_playing_val);

    tree.button(NODE_BTN_SCAN, lo.btn_scan, "Scan Home Media", true, false);
    let osd_val = match st.osd_level {
        0 => "Off",
        1 => "Compact",
        _ => "Stats",
    };
    push_btn_val(
        &mut tree,
        NODE_BTN_OSD,
        lo.btn_osd,
        "Cycle OSD Overlay",
        osd_val,
        true,
        st.osd_level > 0,
    );
    tree.checkbox(
        NODE_CHK_CAPTIONS,
        lo.btn_sub_top,
        "Captions (CC)",
        st.subtitles_enabled,
        true,
    );
    tree.button(NODE_BTN_SAVE, lo.btn_save, "Save Session", true, st.dirty);

    // --- Left Media Viewport & Timeline Readouts ---
    let (ch_idx, ch_total, ch_title) = if let Some(c) = cur {
        let ci = c.active_chapter_index(st.position_ms).unwrap_or(0);
        let name = c.chapters.get(ci).map(|ch| ch.title.as_str()).unwrap_or("Main");
        (ci, c.chapters.len().max(1), name)
    } else {
        (0, 0, "None")
    };

    let vp_val = if let Some(c) = cur {
        format!(
            "{} | {} | {} {}fps | Ch {}/{}: {}",
            if st.playing { "PLAY" } else { "PAUSE" },
            c.title,
            c.resolution,
            c.fps,
            ch_idx + 1,
            ch_total,
            ch_title
        )
    } else {
        String::from("Idle")
    };
    tree.panel(NODE_VIEWPORT, lo.viewport, "Media Viewport", &vp_val);

    let ab_short = match st.ab_loop {
        AbLoop::Off => String::from("Off"),
        AbLoop::StartOnly(a) => format!("A={}", format_short_clock_ms(a)),
        AbLoop::Range { a_ms, b_ms } => {
            format!("{}..{}", format_short_clock_ms(a_ms), format_short_clock_ms(b_ms))
        }
    };
    let playback_val = format!(
        "{} {}/{} [{}] {} Ch {}/{}: {}",
        if st.playing { "PLAY" } else { "PAUSE" },
        time_str,
        format_short_clock_ms(dur_ms),
        st.speed_label(),
        st.loop_mode.label(),
        ch_idx + 1,
        ch_total,
        ch_title
    );
    tree.label_val(NODE_PLAYBACK_STATE, lo.timeline_info, "Playback State", &playback_val);

    let scrub_val = format!("{} / {} ({}%)", time_str, format_short_clock_ms(dur_ms), pct);
    push_btn_val(
        &mut tree,
        NODE_SCRUBBER,
        lo.scrubber,
        "Timeline Scrubber",
        &scrub_val,
        cur.is_some(),
        false,
    );

    // --- Transport Row 1 ---
    tree.button(NODE_BTN_PREV_TRACK, lo.btn_prev_track, "Previous Track", !st.items.is_empty(), false);
    tree.button(NODE_BTN_SEEK_BACK, lo.btn_seek_back, "Seek Back 10s", cur.is_some(), false);
    push_btn_val(
        &mut tree,
        NODE_BTN_PLAY_PAUSE,
        lo.btn_play_pause,
        "Play / Pause",
        if st.playing { "Playing" } else { "Paused" },
        !st.items.is_empty(),
        st.playing,
    );
    tree.button(NODE_BTN_SEEK_FWD, lo.btn_seek_fwd, "Seek Forward 10s", cur.is_some(), false);
    tree.button(NODE_BTN_NEXT_TRACK, lo.btn_next_track, "Next Track", !st.items.is_empty(), false);
    tree.button(NODE_BTN_PREV_CH, lo.btn_prev_ch, "Previous Chapter", ch_total > 0, false);
    tree.button(NODE_BTN_NEXT_CH, lo.btn_next_ch, "Next Chapter", ch_total > 0, false);
    push_btn_val(
        &mut tree,
        NODE_BTN_SPEED,
        lo.btn_speed,
        "Playback Speed",
        st.speed_label(),
        true,
        st.speed_pct() != 100,
    );
    push_btn_val(
        &mut tree,
        NODE_BTN_LOOP,
        lo.btn_loop,
        "Loop Mode",
        st.loop_mode.label(),
        true,
        st.loop_mode != LoopMode::Off,
    );
    push_btn_val(
        &mut tree,
        NODE_BTN_AB,
        lo.btn_ab,
        "A-B Loop",
        &ab_short,
        cur.is_some(),
        !matches!(st.ab_loop, AbLoop::Off),
    );

    // --- Transport Row 2 ---
    tree.checkbox(NODE_CHK_MUTE, lo.btn_mute, "Mute Audio", st.muted, true);
    let vol_val = if st.muted {
        format!("Muted ({}%)", st.volume)
    } else {
        format!("{}%", st.volume)
    };
    push_btn_val(
        &mut tree,
        NODE_VOLUME_BAR,
        lo.volume_bar,
        "Volume Slider",
        &vol_val,
        true,
        false,
    );
    tree.label_val(NODE_VOLUME_READOUT, lo.volume_label, "Volume", &vol_val);
    tree.button(NODE_BTN_FRAME_BACK, lo.btn_frame_back, "Previous Frame", cur.is_some(), false);
    tree.button(NODE_BTN_FRAME_FWD, lo.btn_frame_fwd, "Next Frame", cur.is_some(), false);
    tree.button(NODE_BTN_SUB_DELAY_MINUS, lo.btn_sub_delay_minus, "Subtitle Delay -100ms", true, false);
    let delay_val = format!("{:+}ms", st.sub_delay_ms);
    tree.label_val(NODE_SUB_DELAY_READOUT, lo.sub_delay_label, "Subtitle Delay", &delay_val);
    tree.button(NODE_BTN_SUB_DELAY_PLUS, lo.btn_sub_delay_plus, "Subtitle Delay +100ms", true, false);
    tree.checkbox(
        NODE_CHK_SUB_SMALL,
        lo.btn_sub_small,
        "SRT Overlay Toggle",
        st.subtitles_enabled,
        true,
    );

    // --- Active Subtitle Ticker Readout ---
    let sub_ticker_val = if let Some(c) = cur {
        if let Some(ci) = c.active_cue_index(st.position_ms, st.sub_delay_ms) {
            let cue = &c.subtitles[ci];
            let prefix = if st.subtitles_enabled { "" } else { "[Hidden] " };
            format!(
                "{}SRT#{} [{}->{}] {}",
                prefix,
                ci + 1,
                format_short_clock_ms(cue.start_ms),
                format_short_clock_ms(cue.end_ms),
                cue.text.replace('\n', " / ")
            )
        } else if let Some((ni, nc)) = c
            .subtitles
            .iter()
            .enumerate()
            .find(|(_, cue)| cue.start_ms > st.position_ms)
        {
            format!(
                "Next SRT#{} @{}: {}",
                ni + 1,
                format_short_clock_ms(nc.start_ms),
                nc.text.replace('\n', " / ")
            )
        } else {
            format!("{} ({} ch, {} srt)", c.path, c.chapters.len(), c.subtitles.len())
        }
    } else {
        String::from("No media loaded")
    };
    tree.label_val(NODE_ACTIVE_SUBTITLE, lo.ticker_bar, "Active Subtitle", &sub_ticker_val);

    // --- Right Inspector Tabs ---
    let tab_focused = st.edit_focus == EditFocus::None;
    tree.tab(
        NODE_TAB_PLAYLIST,
        lo.tab_playlist,
        "Playlist Tab",
        st.tab == InspectorTab::Playlist,
        tab_focused && st.tab == InspectorTab::Playlist,
    );
    tree.tab(
        NODE_TAB_SUBTITLES,
        lo.tab_subtitles,
        "Subtitles Tab",
        st.tab == InspectorTab::Subtitles,
        tab_focused && st.tab == InspectorTab::Subtitles,
    );
    tree.tab(
        NODE_TAB_CHAPTERS,
        lo.tab_chapters,
        "Chapters Tab",
        st.tab == InspectorTab::Chapters,
        tab_focused && st.tab == InspectorTab::Chapters,
    );

    // --- Active Inspector Tab Body ---
    match st.tab {
        InspectorTab::Playlist => {
            tree.button(NODE_BTN_PL_ADD, lo.btn_pl_add, "Add Studio Clip", true, false);
            tree.button(NODE_BTN_PL_UP, lo.btn_pl_up, "Move Track Up", st.active_idx > 0, false);
            tree.button(
                NODE_BTN_PL_DOWN,
                lo.btn_pl_down,
                "Move Track Down",
                st.active_idx + 1 < st.items.len(),
                false,
            );
            tree.button(
                NODE_BTN_PL_DEL,
                lo.btn_pl_del,
                "Remove Track",
                st.items.len() > 1,
                false,
            );
            tree.checkbox(
                NODE_CHK_PL_SHUFFLE,
                lo.btn_pl_shuffle,
                "Shuffle Playlist",
                st.shuffle,
                true,
            );

            let vis_end = (st.pl_scroll + PLAYLIST_VISIBLE_ROWS).min(st.items.len());
            let list_summary = if st.items.is_empty() {
                String::from("0 tracks")
            } else {
                format!(
                    "{} tracks (showing {}-{}, active #{})",
                    st.items.len(),
                    st.pl_scroll + 1,
                    vis_end,
                    st.active_idx + 1
                )
            };
            tree.list(NODE_ACTIVE_LIST, lo.pl_list, "Playlist Items", &list_summary);

            for vis in 0..PLAYLIST_VISIBLE_ROWS {
                let idx = st.pl_scroll + vis;
                if idx >= st.items.len() {
                    break;
                }
                let item = &st.items[idx];
                let lbl = format!("Track {}: {}", idx + 1, item.title);
                let val = format!(
                    "{} | {} | {} | {}ch {}srt",
                    item.kind.badge(),
                    format_short_clock_ms(item.duration_ms),
                    item.codec,
                    item.chapters.len(),
                    item.subtitles.len()
                );
                tree.list_item(
                    NODE_PL_ROW_BASE + vis as u32,
                    lo.playlist_row_rect(vis),
                    &lbl,
                    &val,
                    idx == st.active_idx,
                );
            }

            let meta_val = if let Some(c) = cur {
                format!(
                    "{} | Track {}/{} | {} {}fps",
                    c.path,
                    st.active_idx + 1,
                    st.items.len(),
                    c.resolution,
                    c.fps
                )
            } else {
                String::from("No track selected")
            };
            tree.label_val(NODE_INSPECTOR_META, lo.pl_meta, "Track Metadata", &meta_val);
        }
        InspectorTab::Subtitles => {
            let sub_len = cur.map(|c| c.subtitles.len()).unwrap_or(0);
            let has_sel = cur
                .and_then(|c| c.subtitles.get(st.selected_cue))
                .is_some();

            tree.button(NODE_BTN_SUB_ADD, lo.btn_sub_add, "Add SRT Cue", cur.is_some(), false);
            tree.button(NODE_BTN_SUB_DEL, lo.btn_sub_del, "Delete SRT Cue", has_sel, false);
            tree.button(
                NODE_BTN_SUB_SHIFT_BACK,
                lo.btn_sub_shift_back,
                "Shift All Cues -0.5s",
                sub_len > 0,
                false,
            );
            tree.button(
                NODE_BTN_SUB_SHIFT_FWD,
                lo.btn_sub_shift_fwd,
                "Shift All Cues +0.5s",
                sub_len > 0,
                false,
            );
            tree.button(
                NODE_BTN_SUB_EXPORT,
                lo.btn_sub_export,
                "Export SRT File",
                cur.is_some(),
                false,
            );

            let vis_end = (st.sub_scroll + SUBTITLE_VISIBLE_ROWS).min(sub_len);
            let list_summary = if sub_len == 0 {
                String::from("0 cues")
            } else {
                format!(
                    "{sub_len} cues (showing {}-{}, selected #{})",
                    st.sub_scroll + 1,
                    vis_end,
                    st.selected_cue + 1
                )
            };
            tree.list(NODE_ACTIVE_LIST, lo.sub_list, "SRT Subtitle Cues", &list_summary);

            if let Some(c) = cur {
                for vis in 0..SUBTITLE_VISIBLE_ROWS {
                    let idx = st.sub_scroll + vis;
                    if idx >= c.subtitles.len() {
                        break;
                    }
                    let cue = &c.subtitles[idx];
                    let lbl = format!(
                        "SRT Cue #{} ({}-{})",
                        idx + 1,
                        format_short_clock_ms(cue.start_ms),
                        format_short_clock_ms(cue.end_ms)
                    );
                    let val = cue.text.replace('\n', " / ");
                    tree.list_item(
                        NODE_SUB_ROW_BASE + vis as u32,
                        lo.subtitle_row_rect(vis),
                        &lbl,
                        &val,
                        idx == st.selected_cue,
                    );
                }
            }

            tree.button(NODE_BTN_SUB_S_MINUS, lo.btn_sub_s_minus, "Cue Start -0.5s", has_sel, false);
            tree.button(NODE_BTN_SUB_S_PLUS, lo.btn_sub_s_plus, "Cue Start +0.5s", has_sel, false);
            tree.button(NODE_BTN_SUB_E_MINUS, lo.btn_sub_e_minus, "Cue End -0.5s", has_sel, false);
            tree.button(NODE_BTN_SUB_E_PLUS, lo.btn_sub_e_plus, "Cue End +0.5s", has_sel, false);
            tree.button(NODE_BTN_SUB_SYNC, lo.btn_sub_sync, "Sync Cue to Playhead", has_sel, false);

            let cue_meta_rect = Rect::from_xywh(
                lo.sub_editor_box.left + 8,
                lo.btn_sub_s_minus.bottom + 4,
                lo.sub_editor_box.width() - 16,
                20,
            );
            let cue_meta_val = if let Some(cue) = cur.and_then(|c| c.subtitles.get(st.selected_cue)) {
                format!(
                    "Cue #{}: {} --> {}",
                    st.selected_cue + 1,
                    format_srt_ts(cue.start_ms),
                    format_srt_ts(cue.end_ms)
                )
            } else {
                String::from("No cue selected")
            };
            tree.label_val(NODE_INSPECTOR_META, cue_meta_rect, "Selected Cue Timing", &cue_meta_val);

            tree.textbox(
                NODE_SUB_TEXT_INPUT,
                lo.sub_text_input,
                "SRT Cue Text Editor",
                &st.edit_buf,
                st.edit_focus == EditFocus::SubtitleText,
            );
        }
        InspectorTab::Chapters => {
            let ch_len = cur.map(|c| c.chapters.len()).unwrap_or(0);
            let has_sel = cur
                .and_then(|c| c.chapters.get(st.selected_chapter))
                .is_some();

            tree.button(
                NODE_BTN_CH_ADD,
                lo.btn_ch_add,
                "Add Chapter at Playhead",
                cur.is_some(),
                false,
            );
            tree.button(
                NODE_BTN_CH_DEL,
                lo.btn_ch_del,
                "Delete Chapter Marker",
                ch_len > 1,
                false,
            );

            let vis_end = (st.ch_scroll + CHAPTER_VISIBLE_ROWS).min(ch_len);
            let list_summary = if ch_len == 0 {
                String::from("0 chapters")
            } else {
                format!(
                    "{ch_len} chapters (showing {}-{}, selected #{})",
                    st.ch_scroll + 1,
                    vis_end,
                    st.selected_chapter + 1
                )
            };
            tree.list(NODE_ACTIVE_LIST, lo.ch_list, "Chapter Markers", &list_summary);

            if let Some(c) = cur {
                for vis in 0..CHAPTER_VISIBLE_ROWS {
                    let idx = st.ch_scroll + vis;
                    if idx >= c.chapters.len() {
                        break;
                    }
                    let ch = &c.chapters[idx];
                    let span = c.chapter_end_ms(idx).saturating_sub(ch.start_ms);
                    let lbl = format!("Chapter {}: {}", idx + 1, ch.title);
                    let val = format!(
                        "{} (len {})",
                        format_short_clock_ms(ch.start_ms),
                        format_short_clock_ms(span)
                    );
                    tree.list_item(
                        NODE_CH_ROW_BASE + vis as u32,
                        lo.chapter_row_rect(vis),
                        &lbl,
                        &val,
                        idx == st.selected_chapter,
                    );
                }
            }

            let ch_meta_rect = Rect::from_xywh(
                lo.ch_editor_box.left + 8,
                lo.ch_editor_box.top + 6,
                lo.ch_editor_box.width() - 16,
                22,
            );
            let ch_meta_val = if let Some(ch) = cur.and_then(|c| c.chapters.get(st.selected_chapter))
            {
                format!(
                    "Ch #{}: {} @ {}",
                    st.selected_chapter + 1,
                    ch.title,
                    format_short_clock_ms(ch.start_ms)
                )
            } else {
                String::from("No chapter selected")
            };
            tree.label_val(NODE_INSPECTOR_META, ch_meta_rect, "Selected Chapter", &ch_meta_val);

            tree.textbox(
                NODE_CH_NAME_INPUT,
                lo.ch_name_input,
                "Chapter Title Editor",
                &st.edit_buf,
                st.edit_focus == EditFocus::ChapterTitle,
            );
            tree.button(
                NODE_BTN_CH_APPLY,
                lo.btn_ch_apply,
                "Apply Chapter Rename",
                has_sel,
                st.edit_focus == EditFocus::ChapterTitle,
            );
        }
    }

    // --- Footer Status Bar Readout ---
    tree.label_val(NODE_STATUS, lo.footer, "Status", &st.status_msg);

    tree
}

/// Parse user/LLM seek text: `"50%"`, `"01:18"`, `"01:18.5"`, `"00:01:18,500"`, `"45s"`, or ms.
pub fn parse_seek_value(raw: &str, duration_ms: u64) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(pct_s) = s.strip_suffix('%') {
        let pct: u64 = pct_s.trim().parse().ok()?;
        let clamped = pct.min(100);
        return Some(((duration_ms as u128 * clamped as u128) / 100) as u64);
    }
    if let Some(ms) = parse_srt_ts(s) {
        return Some(ms.min(duration_ms));
    }
    if s.contains(':') {
        let (hms, frac_ms) = if let Some((l, r)) = s.split_once('.').or_else(|| s.split_once(',')) {
            let clean = r.trim();
            if clean.is_empty() || clean.len() > 3 {
                return None;
            }
            let mut f: u64 = clean.parse().ok()?;
            if clean.len() == 1 {
                f *= 100;
            } else if clean.len() == 2 {
                f *= 10;
            }
            (l, f)
        } else {
            (s, 0)
        };
        let mut it = hms.split(':');
        let a: u64 = it.next()?.trim().parse().ok()?;
        let b: u64 = it.next()?.trim().parse().ok()?;
        let total_sec = if let Some(c_s) = it.next() {
            if it.next().is_some() {
                return None;
            }
            let c: u64 = c_s.trim().parse().ok()?;
            if b >= 60 || c >= 60 {
                return None;
            }
            a.checked_mul(3600)?.checked_add(b * 60)?.checked_add(c)?
        } else {
            if b >= 60 {
                return None;
            }
            a.checked_mul(60)?.checked_add(b)?
        };
        let ms = total_sec.checked_mul(1000)?.checked_add(frac_ms)?;
        return Some(ms.min(duration_ms));
    }
    if let Some(sec_s) = s.strip_suffix('s').or_else(|| s.strip_suffix('S')) {
        let secs: u64 = sec_s.trim().parse().ok()?;
        return Some(secs.saturating_mul(1000).min(duration_ms));
    }
    let ms: u64 = s.parse().ok()?;
    Some(ms.min(duration_ms))
}

fn parse_volume_value(raw: &str) -> Option<u8> {
    let s = raw.trim().trim_end_matches('%').trim();
    let v: i32 = s.parse().ok()?;
    if !(0..=100).contains(&v) {
        return None;
    }
    Some(v as u8)
}

/// Pure host-testable direct semantic action handler returning `(outcome, os_effect)`.
pub fn handle_semantic_act_with_effect(
    st: &mut PlayerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    match node_id {
        // --- Tabs ---
        NODE_TAB_PLAYLIST => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                st.switch_tab(InspectorTab::Playlist);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_TAB_SUBTITLES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                st.switch_tab(InspectorTab::Subtitles);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_TAB_CHAPTERS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                st.switch_tab(InspectorTab::Chapters);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Top Toolbar ---
        NODE_BTN_SCAN => match action {
            SemanticAction::Invoke => {
                st.status_msg = String::from("Scanning /home media folders...");
                (SemanticOutcome::Ok, SemanticEffect::ScanHome)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_OSD => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                st.cycle_osd();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CHK_CAPTIONS | NODE_CHK_SUB_SMALL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                st.toggle_subtitles();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                st.dirty = false;
                st.status_msg = String::from("Saved MediaPlay Studio session");
                (SemanticOutcome::Ok, SemanticEffect::SaveSession)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Viewport & Transport Row 1 ---
        NODE_VIEWPORT | NODE_BTN_PLAY_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                st.edit_focus = EditFocus::None;
                st.toggle_play();
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_PREV_TRACK => match action {
            SemanticAction::Invoke => {
                st.prev_track();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SEEK_BACK => match action {
            SemanticAction::Invoke => {
                st.seek_rel(-10_000);
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SEEK_FWD => match action {
            SemanticAction::Invoke => {
                st.seek_rel(10_000);
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_NEXT_TRACK => match action {
            SemanticAction::Invoke => {
                st.next_track();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_PREV_CH => match action {
            SemanticAction::Invoke => {
                st.prev_chapter();
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_NEXT_CH => match action {
            SemanticAction::Invoke => {
                st.next_chapter();
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SPEED => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                st.cycle_speed();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_LOOP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                st.cycle_loop_mode();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_AB => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                st.cycle_ab_loop();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Scrubber & Transport Row 2 ---
        NODE_SCRUBBER => match action {
            SemanticAction::SetValue(val) => {
                let Some(dur) = st.current().map(|c| c.duration_ms) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                let Some(target) = parse_seek_value(val, dur) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                st.seek_to(target);
                st.status_msg = format!("Seek -> {}", format_clock_ms(st.position_ms));
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            SemanticAction::Invoke => {
                st.seek_rel(10_000);
                (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
            }
            SemanticAction::Focus => {
                st.edit_focus = EditFocus::None;
                st.status_msg = format!(
                    "Timeline at {} — use Left/Right or SetValue (MM:SS / %)",
                    format_clock_ms(st.position_ms)
                );
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CHK_MUTE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                st.toggle_mute();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_VOLUME_BAR => match action {
            SemanticAction::SetValue(val) => {
                let Some(v) = parse_volume_value(val) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                st.set_volume(v);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                let next = if st.volume >= 100 {
                    25
                } else {
                    (st.volume + 10).min(100)
                };
                st.set_volume(next);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                st.edit_focus = EditFocus::None;
                st.status_msg = format!("Volume {}% — use +/- or SetValue (0-100)", st.volume);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_FRAME_BACK => match action {
            SemanticAction::Invoke => {
                st.frame_step(false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_FRAME_FWD => match action {
            SemanticAction::Invoke => {
                st.frame_step(true);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_DELAY_MINUS => match action {
            SemanticAction::Invoke => {
                st.adjust_sub_delay(-100);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_DELAY_PLUS => match action {
            SemanticAction::Invoke => {
                st.adjust_sub_delay(100);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // --- Playlist Tab Controls & Rows ---
        NODE_BTN_PL_ADD if st.tab == InspectorTab::Playlist => match action {
            SemanticAction::Invoke => {
                st.add_sample_item();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_PL_UP if st.tab == InspectorTab::Playlist => match action {
            SemanticAction::Invoke => {
                st.move_active_track(true);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_PL_DOWN if st.tab == InspectorTab::Playlist => match action {
            SemanticAction::Invoke => {
                st.move_active_track(false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_PL_DEL if st.tab == InspectorTab::Playlist => match action {
            SemanticAction::Invoke => {
                st.remove_active_track();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CHK_PL_SHUFFLE if st.tab == InspectorTab::Playlist => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                st.toggle_shuffle();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        id if st.tab == InspectorTab::Playlist
            && id >= NODE_PL_ROW_BASE
            && id < NODE_PL_ROW_BASE + PLAYLIST_VISIBLE_ROWS as u32 =>
        {
            let idx = st.pl_scroll + (id - NODE_PL_ROW_BASE) as usize;
            if idx >= st.items.len() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    st.select_track(idx);
                    (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // --- Subtitles Tab Controls, Editor & Rows ---
        NODE_BTN_SUB_ADD if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.add_cue_at_playhead();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_DEL if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.delete_selected_cue();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_SHIFT_BACK if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.shift_all_cues(-500);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_SHIFT_FWD if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.shift_all_cues(500);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_EXPORT if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.status_msg = String::from("Exporting active SRT subtitle track...");
                (SemanticOutcome::Ok, SemanticEffect::ExportSrt)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_S_MINUS if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.nudge_selected_cue(-500, 0);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_S_PLUS if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.nudge_selected_cue(500, 0);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_E_MINUS if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.nudge_selected_cue(0, -500);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_E_PLUS if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.nudge_selected_cue(0, 500);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SUB_SYNC if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::Invoke => {
                st.sync_selected_cue_to_playhead();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_SUB_TEXT_INPUT if st.tab == InspectorTab::Subtitles => match action {
            SemanticAction::SetValue(txt) => {
                if st.set_subtitle_text_direct(txt) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                st.focus_edit(EditFocus::SubtitleText);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        id if st.tab == InspectorTab::Subtitles
            && id >= NODE_SUB_ROW_BASE
            && id < NODE_SUB_ROW_BASE + SUBTITLE_VISIBLE_ROWS as u32 =>
        {
            let idx = st.sub_scroll + (id - NODE_SUB_ROW_BASE) as usize;
            let len = st.current().map(|c| c.subtitles.len()).unwrap_or(0);
            if idx >= len {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    st.select_cue(idx);
                    (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // --- Chapters Tab Controls, Editor & Rows ---
        NODE_BTN_CH_ADD if st.tab == InspectorTab::Chapters => match action {
            SemanticAction::Invoke => {
                st.add_chapter_at_playhead();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_CH_DEL if st.tab == InspectorTab::Chapters => match action {
            SemanticAction::Invoke => {
                st.delete_selected_chapter();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CH_NAME_INPUT if st.tab == InspectorTab::Chapters => match action {
            SemanticAction::SetValue(txt) => {
                if st.set_chapter_title_direct(txt) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                st.focus_edit(EditFocus::ChapterTitle);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_CH_APPLY if st.tab == InspectorTab::Chapters => match action {
            SemanticAction::Invoke => {
                st.apply_chapter_rename();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        id if st.tab == InspectorTab::Chapters
            && id >= NODE_CH_ROW_BASE
            && id < NODE_CH_ROW_BASE + CHAPTER_VISIBLE_ROWS as u32 =>
        {
            let idx = st.ch_scroll + (id - NODE_CH_ROW_BASE) as usize;
            let len = st.current().map(|c| c.chapters.len()).unwrap_or(0);
            if idx >= len {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    st.jump_to_chapter(idx);
                    (SemanticOutcome::Ok, SemanticEffect::ResetPlayClock)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Convenience wrapper for pure state testing and callers that don't need OS side effects.
#[allow(dead_code)]
pub fn handle_semantic_act(
    st: &mut PlayerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(st, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_states() {
        let lo = Layout::compute();
        let mut st = PlayerState::new();

        // 1. Default Playlist tab (paused)
        let t_pl = build_semantic_tree(&lo, &st);
        t_pl.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_pl.len() <= app_semantic::MAX_NODES);
        assert!(t_pl.find(NODE_NOW_PLAYING).unwrap().value.contains("Neon Skyline"));
        assert!(t_pl.find(NODE_PLAYBACK_STATE).unwrap().value.contains("PAUSE"));
        assert!(t_pl.find(NODE_ACTIVE_SUBTITLE).unwrap().value.contains("SRT#3"));
        assert!(t_pl.find(NODE_STATUS).unwrap().value.contains("5 studio tracks"));
        assert_ne!(t_pl.find(NODE_TAB_PLAYLIST).unwrap().states & ST_SELECTED, 0);
        assert_ne!(t_pl.find(NODE_CHK_CAPTIONS).unwrap().states & ST_CHECKED, 0);

        // Verify unique non-empty labels on all interactive nodes in all 3 tabs
        let check_unique_labels = |tree: &SemanticTree| {
            let mut seen_labels = alloc::vec::Vec::new();
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen_labels.contains(&n.label),
                        "duplicate interactive label: {}",
                        n.label
                    );
                    seen_labels.push(n.label.clone());
                }
            }
        };
        check_unique_labels(&t_pl);

        // 2. Subtitles tab with focused live cue editor & playing state
        st.switch_tab(InspectorTab::Subtitles);
        st.focus_edit(EditFocus::SubtitleText);
        st.playing = true;
        st.cycle_ab_loop();
        let t_sub = build_semantic_tree(&lo, &st);
        t_sub.assert_valid(WIN_W as i32, WIN_H as i32);
        check_unique_labels(&t_sub);
        assert_ne!(t_sub.find(NODE_TAB_SUBTITLES).unwrap().states & ST_SELECTED, 0);
        assert_ne!(t_sub.find(NODE_SUB_TEXT_INPUT).unwrap().states & ST_FOCUSED, 0);
        assert!(t_sub.find(NODE_PLAYBACK_STATE).unwrap().value.contains("PLAY"));
        assert!(t_sub.find(NODE_INSPECTOR_META).unwrap().value.contains("Cue #3"));

        // 3. Chapters tab with focused rename editor & muted state
        st.switch_tab(InspectorTab::Chapters);
        st.focus_edit(EditFocus::ChapterTitle);
        st.toggle_mute();
        let t_ch = build_semantic_tree(&lo, &st);
        t_ch.assert_valid(WIN_W as i32, WIN_H as i32);
        check_unique_labels(&t_ch);
        assert_ne!(t_ch.find(NODE_TAB_CHAPTERS).unwrap().states & ST_SELECTED, 0);
        assert_ne!(t_ch.find(NODE_CH_NAME_INPUT).unwrap().states & ST_FOCUSED, 0);
        assert_ne!(t_ch.find(NODE_CHK_MUTE).unwrap().states & ST_CHECKED, 0);
        assert!(t_ch.find(NODE_VOLUME_READOUT).unwrap().value.contains("Muted"));
    }

    #[test]
    fn semantic_act_supports_invoke_toggle_select_set_value_focus_and_not_found() {
        let lo = Layout::compute();
        let mut st = PlayerState::new();

        // Unknown ID must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Inactive tab node must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SUB_ADD, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Invoke Play / Pause
        assert!(!st.playing);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_PLAY_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.playing);

        // Toggle Captions (CC) checkbox
        assert!(st.subtitles_enabled);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHK_CAPTIONS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.subtitles_enabled);

        // SetValue on Scrubber and Volume
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SCRUBBER, SemanticAction::SetValue("01:18")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.position_ms, 78_000);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SCRUBBER, SemanticAction::SetValue("50%")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.position_ms, 126_000);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_VOLUME_BAR, SemanticAction::SetValue("60%")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.volume, 60);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_VOLUME_BAR, SemanticAction::SetValue("bad")),
            SemanticOutcome::Unsupported
        );

        // Select playlist track #2
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PL_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_idx, 1);
        assert!(st.current_title().contains("Alpine Horizon"));

        // Switch to Subtitles tab via Select, Focus & SetValue on SRT Cue Text Editor
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_SUBTITLES, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, InspectorTab::Subtitles);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SUB_TEXT_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.edit_focus, EditFocus::SubtitleText);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_SUB_TEXT_INPUT,
                SemanticAction::SetValue("Line one / Line two")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.current().unwrap().subtitles[0].text, "Line one\nLine two");

        // Switch to Chapters tab via Invoke, SetValue renames selected chapter immediately
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_CHAPTERS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_CH_NAME_INPUT,
                SemanticAction::SetValue("Sunrise Summit")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.current().unwrap().chapters[0].title, "Sunrise Summit");

        // Tree remains 100% valid after all mutations
        let after = build_semantic_tree(&lo, &st);
        after.assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn cue_sync_and_keyboard_navigation_keep_selection_consistent() {
        let mut st = PlayerState::new();
        st.switch_tab(InspectorTab::Subtitles);
        // Cue #3 is at 16s..23.5s. Seek playhead to 02:00 and sync cue #3 to playhead!
        st.seek_to(120_000);
        st.selected_cue = 2;
        let orig_text = st.current().unwrap().subtitles[2].text.clone();
        st.sync_selected_cue_to_playhead();
        // After sorting, the cue should have moved later in the list and selected_cue must follow it!
        assert_eq!(st.current().unwrap().subtitles[st.selected_cue].start_ms, 120_000);
        assert_eq!(st.current().unwrap().subtitles[st.selected_cue].text, orig_text);

        // Keyboard Tab cycle traverses tabs and inline editors smoothly
        st.switch_tab(InspectorTab::Playlist);
        st.cycle_tab_focus(false);
        assert_eq!(st.tab, InspectorTab::Subtitles);
        assert_eq!(st.edit_focus, EditFocus::None);
        st.cycle_tab_focus(false);
        assert_eq!(st.edit_focus, EditFocus::SubtitleText);
        st.cycle_tab_focus(false);
        assert_eq!(st.tab, InspectorTab::Chapters);
        assert_eq!(st.edit_focus, EditFocus::None);

        // List arrow stepping works in Chapters tab
        let before_ch = st.selected_chapter;
        st.step_active_list(1);
        assert_eq!(st.selected_chapter, before_ch + 1);
    }

    #[test]
    fn parse_seek_value_and_fingerprint_dedup_behave_deterministically() {
        assert_eq!(parse_seek_value("0%", 200_000), Some(0));
        assert_eq!(parse_seek_value("50%", 200_000), Some(100_000));
        assert_eq!(parse_seek_value("150%", 200_000), Some(200_000));
        assert_eq!(parse_seek_value("01:18", 200_000), Some(78_000));
        assert_eq!(parse_seek_value("01:18.5", 200_000), Some(78_500));
        assert_eq!(parse_seek_value("00:01:02,250", 200_000), Some(62_250));
        assert_eq!(parse_seek_value("45s", 200_000), Some(45_000));
        assert_eq!(parse_seek_value("12345", 200_000), Some(12_345));
        assert_eq!(parse_seek_value("", 200_000), None);
        assert_eq!(parse_seek_value("01:99", 200_000), None);
        assert_eq!(parse_seek_value("nonsense", 200_000), None);

        let lo = Layout::compute();
        let mut st = PlayerState::new();
        let fp1 = build_semantic_tree(&lo, &st).fingerprint();
        let fp2 = build_semantic_tree(&lo, &st).fingerprint();
        assert_eq!(fp1, fp2);

        st.cycle_speed();
        let fp3 = build_semantic_tree(&lo, &st).fingerprint();
        assert_ne!(fp1, fp3);
    }
}
