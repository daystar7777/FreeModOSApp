//! SubCraft — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Exposes 55+ labeled interactive controls (`<= 96` max nodes) with unique IDs,
//! strictly in-bounds `Rect`s, and direct zero-coordinate state mutation.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{SubDocument, MAX_TIMELINE_ZOOM, MAX_VISIBLE_CUE_ROWS, MIN_TIMELINE_ZOOM};
use crate::layout::{self, STAGE_VIEWPORT_RECT, STATUS_RECT};
use crate::model::{
    format_short_time, format_srt_time, format_tenths, parse_timestamp_ms, AlignMode, AspectMode,
    FocusField, StylePreset,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_SRT: u32 = 13;
pub const NID_EXPORT_ASS: u32 = 14;
pub const NID_EXPORT_VTT: u32 = 15;
pub const NID_EXPORT_FFMPEG: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SHIFT_MINUS: u32 = 19;
pub const NID_SHIFT_PLUS: u32 = 20;
pub const NID_ASPECT_16_9: u32 = 21;
pub const NID_ASPECT_9_16: u32 = 22;
pub const NID_TOGGLE_BOX: u32 = 23;
pub const NID_TOGGLE_KARAOKE: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_SEARCH_INPUT: u32 = 30;
pub const NID_CLEAR_SEARCH: u32 = 31;
pub const NID_RELOAD_DEMO: u32 = 32;
pub const NID_ADD_CUE: u32 = 33;
pub const NID_DUP_CUE: u32 = 34;
pub const NID_DEL_CUE: u32 = 35;
pub const NID_SPLIT_CUE: u32 = 36;
pub const NID_MERGE_CUE: u32 = 37;
pub const NID_SCROLL_UP: u32 = 38;
pub const NID_SCROLL_DOWN: u32 = 39;
pub const NID_CUE_ROW_BASE: u32 = 40; // 40..=47 (up to 8 visible rows)

pub const NID_ALIGN_BASE: u32 = 50; // 50=Top, 51=Center, 52=Bottom
pub const NID_STAGE_PREVIEW: u32 = 54;
pub const NID_PRESET_BASE: u32 = 55; // 55..=58 (4 style presets)
pub const NID_START_MINUS: u32 = 60;
pub const NID_START_PLUS: u32 = 61;
pub const NID_END_MINUS: u32 = 62;
pub const NID_END_PLUS: u32 = 63;
pub const NID_CPS_BADGE: u32 = 64;
pub const NID_CUE_TEXT_INPUT: u32 = 65;
pub const NID_PATH_INPUT: u32 = 66;

pub const NID_SEEK_START: u32 = 70;
pub const NID_PREV_CUE: u32 = 71;
pub const NID_NEXT_CUE: u32 = 72;
pub const NID_SEEK_END: u32 = 73;
pub const NID_ZOOM_OUT: u32 = 74;
pub const NID_ZOOM_IN: u32 = 75;
pub const NID_TIMELINE: u32 = 76;

pub const NID_STATUS: u32 = 90;

/// Build the bounded (`<= 96` nodes, 35-80 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &SubDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Subtitle Project", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.sub.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Subtitle/Project File", true, false);
    tree.button(NID_EXPORT_SRT, layout::export_srt_rect(), "Export SubRip (.srt)", true, false);
    tree.button(NID_EXPORT_ASS, layout::export_ass_rect(), "Export Advanced SubStation Alpha (.ass)", true, false);
    tree.button(NID_EXPORT_VTT, layout::export_vtt_rect(), "Export WebVTT (.vtt)", true, false);
    tree.button(NID_EXPORT_FFMPEG, layout::export_ffmpeg_rect(), "Export FFmpeg Burn-in Script", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SHIFT_MINUS, layout::shift_minus_rect(), "Shift All Cues -500ms", !doc.cues.is_empty(), false);
    tree.button(NID_SHIFT_PLUS, layout::shift_plus_rect(), "Shift All Cues +500ms", !doc.cues.is_empty(), false);
    tree.button(
        NID_ASPECT_16_9,
        layout::aspect_16_9_rect(),
        "Stage Aspect 16:9 Widescreen",
        true,
        doc.aspect == AspectMode::Wide16x9,
    );
    tree.button(
        NID_ASPECT_9_16,
        layout::aspect_9_16_rect(),
        "Stage Aspect 9:16 Shorts",
        true,
        doc.aspect == AspectMode::Shorts9x16,
    );
    tree.checkbox(
        NID_TOGGLE_BOX,
        layout::toggle_box_rect(),
        "Subtitle Backdrop Box",
        doc.show_box,
        true,
    );
    tree.checkbox(
        NID_TOGGLE_KARAOKE,
        layout::toggle_karaoke_rect(),
        "Karaoke Active-Word Highlight",
        doc.karaoke_active,
        true,
    );
    let play_lbl = if doc.playing { "Pause Preview (Space)" } else { "Play Preview (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Cue List & Search Panel (10 + up to 8 = 18 interactive controls)
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search Cues",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::clear_search_rect(),
        "Clear Search Filter",
        !doc.search_query.is_empty(),
        false,
    );
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Bilingual Showcase", true, false);

    tree.button(NID_ADD_CUE, layout::add_cue_rect(), "Add New Cue", true, false);
    tree.button(NID_DUP_CUE, layout::dup_cue_rect(), "Duplicate Cue", doc.active_cue().is_some(), false);
    tree.button(NID_DEL_CUE, layout::del_cue_rect(), "Delete Cue", doc.cues.len() > 1, false);
    let can_split = doc.active_cue().map(|c| c.duration_ms() >= 400).unwrap_or(false);
    tree.button(NID_SPLIT_CUE, layout::split_cue_rect(), "Split Cue at Midpoint", can_split, false);
    tree.button(
        NID_MERGE_CUE,
        layout::merge_cue_rect(),
        "Merge Cue with Next",
        doc.selected_cue + 1 < doc.cues.len(),
        false,
    );

    let filtered = doc.filtered_indices();
    let max_scroll = filtered.len().saturating_sub(MAX_VISIBLE_CUE_ROWS);
    tree.button(NID_SCROLL_UP, layout::scroll_up_rect(), "Scroll Cue List Up", doc.list_scroll > 0, false);
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Cue List Down",
        doc.list_scroll < max_scroll,
        false,
    );

    let visible = doc.visible_filtered_slice();
    for (vis_row, &cue_idx) in visible.iter().enumerate() {
        let cue = &doc.cues[cue_idx];
        let lbl = format!(
            "Cue #{} ({}-{})",
            cue_idx + 1,
            format_short_time(cue.start_ms),
            format_short_time(cue.end_ms)
        );
        let val = format!(
            "{} [{} CPS]",
            cue.single_line_preview(),
            format_tenths(cue.cps_tenths())
        );
        tree.list_item(
            NID_CUE_ROW_BASE + vis_row as u32,
            layout::cue_row_rect(vis_row),
            &lbl,
            &val,
            cue_idx == doc.selected_cue,
        );
    }

    // 3. Right Stage Preview & Cue Inspector (15 interactive + 1 readout label)
    for (i, align) in AlignMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Caption Alignment: {}", align.label());
        tree.button(
            NID_ALIGN_BASE + i as u32,
            layout::align_btn_rect(i),
            &lbl,
            true,
            doc.align == align,
        );
    }

    let stage_val = format!(
        "{} | {} | {} | @{} | Cue #{}/{}",
        doc.aspect.label(),
        doc.preset.spec().name,
        doc.align.label(),
        format_srt_time(doc.playhead_ms),
        doc.selected_cue + 1,
        doc.cues.len()
    );
    tree.document(
        NID_STAGE_PREVIEW,
        STAGE_VIEWPORT_RECT,
        "Live Stage Preview Monitor",
        &stage_val,
        doc.focus == FocusField::None,
    );

    for (i, preset) in StylePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Style Preset: {}", preset.spec().name);
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_btn_rect(i),
            &lbl,
            true,
            doc.preset == preset,
        );
    }

    tree.button(NID_START_MINUS, layout::start_minus_rect(), "Nudge Cue Start -100ms", doc.active_cue().is_some(), false);
    tree.button(NID_START_PLUS, layout::start_plus_rect(), "Nudge Cue Start +100ms", doc.active_cue().is_some(), false);
    tree.button(NID_END_MINUS, layout::end_minus_rect(), "Nudge Cue End -100ms", doc.active_cue().is_some(), false);
    tree.button(NID_END_PLUS, layout::end_plus_rect(), "Nudge Cue End +100ms", doc.active_cue().is_some(), false);

    let cps_val = if let Some(cue) = doc.active_cue() {
        format!(
            "{} CPS ({})",
            format_tenths(cue.cps_tenths()),
            cue.cps_level().badge_label()
        )
    } else {
        String::from("0.0 CPS")
    };
    tree.label_val(NID_CPS_BADGE, layout::cps_badge_rect(), "CPS Readability", &cps_val);

    let active_text = doc.active_cue().map(|c| c.text.as_str()).unwrap_or("");
    tree.textbox(
        NID_CUE_TEXT_INPUT,
        layout::cue_text_input_rect(),
        "Cue Text",
        active_text,
        doc.focus == FocusField::CueText,
    );
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Audio Waveform Timeline (7 interactive controls)
    tree.button(NID_SEEK_START, layout::seek_start_rect(), "Seek to Start", true, false);
    tree.button(NID_PREV_CUE, layout::prev_cue_rect(), "Previous Cue", doc.selected_cue > 0, false);
    tree.button(
        NID_NEXT_CUE,
        layout::next_cue_rect(),
        "Next Cue",
        doc.selected_cue + 1 < doc.cues.len(),
        false,
    );
    tree.button(NID_SEEK_END, layout::seek_end_rect(), "Seek to End", !doc.cues.is_empty(), false);
    tree.button(
        NID_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Timeline Zoom Out",
        doc.timeline_zoom > MIN_TIMELINE_ZOOM,
        false,
    );
    tree.button(
        NID_ZOOM_IN,
        layout::zoom_in_rect(),
        "Timeline Zoom In",
        doc.timeline_zoom < MAX_TIMELINE_ZOOM,
        false,
    );
    let tl_val = format!(
        "{} / {} ({}%)",
        format_srt_time(doc.playhead_ms),
        format_srt_time(doc.total_duration_ms()),
        doc.timeline_zoom * 100
    );
    tree.document(
        NID_TIMELINE,
        layout::timeline_interactive_rect(),
        "Audio Waveform Timeline",
        &tl_val,
        false,
    );

    // 5. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `SubDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut SubDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_project();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SRT if is_click => {
            if let Err(e) = doc.export_srt_to_fs(fs) {
                doc.status = format!("SRT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_ASS if is_click => {
            if let Err(e) = doc.export_ass_to_fs(fs) {
                doc.status = format!("ASS export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_VTT if is_click => {
            if let Err(e) = doc.export_vtt_to_fs(fs) {
                doc.status = format!("VTT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_FFMPEG if is_click => {
            if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
                doc.status = format!("FFmpeg script export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_SHIFT_MINUS if is_click => {
            doc.shift_all(-500);
            SemanticOutcome::Ok
        }
        NID_SHIFT_PLUS if is_click => {
            doc.shift_all(500);
            SemanticOutcome::Ok
        }
        NID_ASPECT_16_9 if is_click => {
            doc.set_aspect(AspectMode::Wide16x9);
            SemanticOutcome::Ok
        }
        NID_ASPECT_9_16 if is_click => {
            doc.set_aspect(AspectMode::Shorts9x16);
            SemanticOutcome::Ok
        }
        NID_TOGGLE_BOX if is_toggle => {
            doc.toggle_box();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_KARAOKE if is_toggle => {
            doc.toggle_karaoke();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_search_query(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH if is_click => {
            doc.clear_search();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_ADD_CUE if is_click => {
            doc.add_cue();
            SemanticOutcome::Ok
        }
        NID_DUP_CUE if is_click => {
            doc.duplicate_cue();
            SemanticOutcome::Ok
        }
        NID_DEL_CUE if is_click => {
            doc.delete_cue();
            SemanticOutcome::Ok
        }
        NID_SPLIT_CUE if is_click => {
            doc.split_cue();
            SemanticOutcome::Ok
        }
        NID_MERGE_CUE if is_click => {
            doc.merge_with_next();
            SemanticOutcome::Ok
        }
        NID_SCROLL_UP if is_click => {
            doc.scroll_list(-2);
            SemanticOutcome::Ok
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_list(2);
            SemanticOutcome::Ok
        }
        id if (NID_CUE_ROW_BASE..NID_CUE_ROW_BASE + MAX_VISIBLE_CUE_ROWS as u32).contains(&id)
            && is_click =>
        {
            let vis_row = (id - NID_CUE_ROW_BASE) as usize;
            let visible = doc.visible_filtered_slice();
            if let Some(&cue_idx) = visible.get(vis_row) {
                doc.select_cue(cue_idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_ALIGN_BASE..NID_ALIGN_BASE + 3).contains(&id) && is_click => {
            let idx = (id - NID_ALIGN_BASE) as usize;
            doc.set_align(AlignMode::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_STAGE_PREVIEW => match action {
            SemanticAction::Invoke => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(ts) => {
                if let Some(ms) = parse_seek_arg(ts) {
                    doc.seek_ms(ms);
                    doc.status = format!("Stage seeked to {}", format_srt_time(doc.playhead_ms));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id) && is_click => {
            doc.set_preset(StylePreset::from_index((id - NID_PRESET_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_START_MINUS if is_click => {
            doc.nudge_start(-100);
            SemanticOutcome::Ok
        }
        NID_START_PLUS if is_click => {
            doc.nudge_start(100);
            SemanticOutcome::Ok
        }
        NID_END_MINUS if is_click => {
            doc.nudge_end(-100);
            SemanticOutcome::Ok
        }
        NID_END_PLUS if is_click => {
            doc.nudge_end(100);
            SemanticOutcome::Ok
        }
        NID_CUE_TEXT_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_active_cue_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::CueText;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("File path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEEK_START if is_click => {
            doc.seek_start();
            SemanticOutcome::Ok
        }
        NID_PREV_CUE if is_click => {
            doc.prev_cue();
            SemanticOutcome::Ok
        }
        NID_NEXT_CUE if is_click => {
            doc.next_cue();
            SemanticOutcome::Ok
        }
        NID_SEEK_END if is_click => {
            doc.seek_end();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.adjust_timeline_zoom(-1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN if is_click => {
            doc.adjust_timeline_zoom(1);
            SemanticOutcome::Ok
        }
        NID_TIMELINE => match action {
            SemanticAction::SetValue(arg) => {
                if let Some(ms) = parse_seek_arg(arg) {
                    doc.seek_ms(ms);
                    doc.status = format!("Timeline seeked to {}", format_srt_time(doc.playhead_ms));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}

fn parse_seek_arg(raw: &str) -> Option<u32> {
    let t = raw.trim();
    if let Ok(ms) = t.parse::<u32>() {
        return Some(ms);
    }
    parse_timestamp_ms(t)
}
