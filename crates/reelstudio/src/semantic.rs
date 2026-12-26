//! ReelStudio — OS-Native Semantic UI tree builder (`<= 96` nodes, ~60 nodes / 59 interactive)
//! and `OP_SEMANTIC_ACT` router supporting zero-coordinate control of every tool, reframe,
//! filter, safe-zone, caption/hook editor, beat-sync timeline, and export pipeline.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::ReelDocument;
use crate::layout::{self, PHONE_SCREEN_RECT, STATUS_RECT};
use crate::model::{
    beat_index_at, beat_ms, format_timecode_ms, BPM_PRESETS, ColorLook, FocusField, ReframePreset,
    SafeZone, TitlePosition, TitleTemplate, MAX_CLIPS, PAN_X_MAX, PAN_X_MIN, PAN_Y_MAX, PAN_Y_MIN,
    ZOOM_MAX, ZOOM_MIN,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_SRT: u32 = 15;
pub const NID_EXPORT_FFMPEG: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SAFE_BASE: u32 = 20; // 20..=23 (Shorts, Reels, TikTok, Off)
pub const NID_LOOP: u32 = 24;
pub const NID_RELOAD_DEMO: u32 = 25;
pub const NID_PLAY_PAUSE: u32 = 26;

pub const NID_REFRAME_BASE: u32 = 30; // 30..=33 (4 presets)
pub const NID_PAN_X_DEC: u32 = 34;
pub const NID_PAN_X_INC: u32 = 35;
pub const NID_PAN_Y_DEC: u32 = 36;
pub const NID_PAN_Y_INC: u32 = 37;
pub const NID_ZOOM_DEC: u32 = 38;
pub const NID_ZOOM_INC: u32 = 39;
pub const NID_LOOK_BASE: u32 = 40; // 40..=44 (5 color looks)

pub const NID_HOOK_INPUT: u32 = 50;
pub const NID_CAPTION_INPUT: u32 = 51;
pub const NID_TEMPLATE_BASE: u32 = 52; // 52..=55 (4 templates)
pub const NID_POSITION_BASE: u32 = 56; // 56..=58 (3 positions)
pub const NID_PATH_INPUT: u32 = 59;

pub const NID_TL_START: u32 = 60;
pub const NID_TL_PREV: u32 = 61;
pub const NID_TL_NEXT: u32 = 62;
pub const NID_TL_ADD: u32 = 63;
pub const NID_TL_DUP: u32 = 64;
pub const NID_TL_DEL: u32 = 65;
pub const NID_TL_TRIM_SHORTER: u32 = 66;
pub const NID_TL_TRIM_LONGER: u32 = 67;
pub const NID_BPM_BASE: u32 = 68; // 68..=70 (110, 128, 140)
pub const NID_BEAT_SNAP: u32 = 71;
pub const NID_SNAP_CUT: u32 = 72;

pub const NID_CLIP_BASE: u32 = 80; // 80..=91 (up to 12 clips)

pub const NID_STAGE: u32 = 110;
pub const NID_STATUS: u32 = 111;

/// Build the deterministic, bounded (`<= 96` nodes) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &ReelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let clip = doc.active();

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Vertical Reel", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.reel.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.reel.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a Preview", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export 9:16 Cover Poster PNG", true, false);
    tree.button(NID_EXPORT_SRT, layout::export_srt_rect(), "Export Synchronized SRT Captions", true, false);
    tree.button(NID_EXPORT_FFMPEG, layout::export_ffmpeg_rect(), "Export FFmpeg 1080x1920 Render Script", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    for (i, sz) in SafeZone::ALL.iter().copied().enumerate() {
        let lbl = format!("Safe-Zone: {}", sz.name());
        tree.button(
            NID_SAFE_BASE + i as u32,
            layout::safe_zone_rect(i),
            &lbl,
            true,
            doc.project.safe_zone == sz,
        );
    }

    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.project.loop_playback, true);
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Reload Launch Reel Showcase", true, false);
    let play_lbl = if doc.playing { "Pause Preview (Space)" } else { "Play Preview (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Panel — 16:9 -> 9:16 Reframe & Color Look (15 interactive controls)
    for (i, pr) in ReframePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Reframe Preset: {}", pr.name());
        tree.button(
            NID_REFRAME_BASE + i as u32,
            layout::reframe_preset_rect(i),
            &lbl,
            true,
            clip.reframe == pr,
        );
    }
    tree.button(
        NID_PAN_X_DEC,
        layout::pan_x_dec_rect(),
        &format!("Horizontal Pan Left ({:+}%)", clip.pan_x),
        clip.pan_x > PAN_X_MIN,
        false,
    );
    tree.button(
        NID_PAN_X_INC,
        layout::pan_x_inc_rect(),
        &format!("Horizontal Pan Right ({:+}%)", clip.pan_x),
        clip.pan_x < PAN_X_MAX,
        false,
    );
    tree.button(
        NID_PAN_Y_DEC,
        layout::pan_y_dec_rect(),
        &format!("Vertical Pan Up ({:+}%)", clip.pan_y),
        clip.pan_y > PAN_Y_MIN,
        false,
    );
    tree.button(
        NID_PAN_Y_INC,
        layout::pan_y_inc_rect(),
        &format!("Vertical Pan Down ({:+}%)", clip.pan_y),
        clip.pan_y < PAN_Y_MAX,
        false,
    );
    tree.button(
        NID_ZOOM_DEC,
        layout::zoom_dec_rect(),
        &format!("Reframe Zoom Out ({}%)", clip.zoom_pct),
        clip.zoom_pct > ZOOM_MIN,
        false,
    );
    tree.button(
        NID_ZOOM_INC,
        layout::zoom_inc_rect(),
        &format!("Reframe Zoom In ({}%)", clip.zoom_pct),
        clip.zoom_pct < ZOOM_MAX,
        false,
    );

    for (i, look) in ColorLook::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Look: {}", look.name());
        tree.button(
            NID_LOOK_BASE + i as u32,
            layout::color_look_rect(i),
            &lbl,
            true,
            clip.look == look,
        );
    }

    // 3. Right Panel — Hook Titles, Captions & Project Path (10 interactive controls)
    tree.textbox(
        NID_HOOK_INPUT,
        layout::hook_input_rect(),
        "Hook Headline",
        &clip.hook_text,
        doc.focus == FocusField::HookText,
    );
    tree.textbox(
        NID_CAPTION_INPUT,
        layout::caption_input_rect(),
        "Caption Subtitle",
        &clip.caption_text,
        doc.focus == FocusField::CaptionText,
    );
    for (i, tpl) in TitleTemplate::ALL.iter().copied().enumerate() {
        let lbl = format!("Title Template: {}", tpl.name());
        tree.button(
            NID_TEMPLATE_BASE + i as u32,
            layout::template_rect(i),
            &lbl,
            true,
            clip.template == tpl,
        );
    }
    for (i, pos) in TitlePosition::ALL.iter().copied().enumerate() {
        let lbl = format!("Overlay Position: {}", pos.name());
        tree.button(
            NID_POSITION_BASE + i as u32,
            layout::position_rect(i),
            &lbl,
            true,
            clip.position == pos,
        );
    }
    tree.textbox(
        NID_PATH_INPUT,
        layout::project_path_rect(),
        "Project File Path",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 4. Bottom Beat-Sync Multi-Track Timeline (13 controls + active clips)
    tree.button(NID_TL_START, layout::tl_start_rect(), "Jump to Start", doc.playhead_ms > 0, false);
    tree.button(NID_TL_PREV, layout::tl_prev_rect(), "Previous Clip", doc.active_clip > 0, false);
    tree.button(
        NID_TL_NEXT,
        layout::tl_next_rect(),
        "Next Clip",
        doc.active_clip + 1 < doc.project.clips.len(),
        false,
    );
    tree.button(
        NID_TL_ADD,
        layout::tl_add_rect(),
        "Add Scene Clip",
        doc.project.clips.len() < MAX_CLIPS,
        false,
    );
    tree.button(
        NID_TL_DUP,
        layout::tl_dup_rect(),
        "Duplicate Clip",
        doc.project.clips.len() < MAX_CLIPS,
        false,
    );
    tree.button(
        NID_TL_DEL,
        layout::tl_del_rect(),
        "Delete Clip",
        doc.project.clips.len() > 1,
        false,
    );
    tree.button(NID_TL_TRIM_SHORTER, layout::tl_trim_shorter_rect(), "Trim Clip Shorter", true, false);
    tree.button(NID_TL_TRIM_LONGER, layout::tl_trim_longer_rect(), "Trim Clip Longer", true, false);

    for (i, &bpm) in BPM_PRESETS.iter().enumerate() {
        tree.button(
            NID_BPM_BASE + i as u32,
            layout::bpm_rect(i),
            &format!("Tempo {bpm} BPM"),
            true,
            doc.project.bpm == bpm,
        );
    }
    tree.checkbox(
        NID_BEAT_SNAP,
        layout::beat_snap_rect(),
        "Beat-Snap Grid",
        doc.project.beat_snap,
        true,
    );
    tree.button(
        NID_SNAP_CUT,
        layout::snap_cut_rect(),
        "Align Clip Cut to Beat Grid",
        true,
        false,
    );

    for (i, c) in doc.project.clips.iter().enumerate().take(MAX_CLIPS) {
        let val = format!(
            "{} | {} | {}",
            format_timecode_ms(c.duration_ms),
            c.look.short_label(),
            c.template.name()
        );
        tree.list_item(
            NID_CLIP_BASE + i as u32,
            layout::clip_bar_rect(&doc.project, i),
            &c.name,
            &val,
            doc.active_clip == i,
        );
    }

    // 5. Center 9:16 Vertical Stage Document & Status Bar
    let stage_val = format!(
        "9:16 {} | C{}/{} {} | B{} @{}bpm | Pan({:+},{:+}) {}% | {} | {}",
        format_timecode_ms(doc.playhead_ms),
        doc.active_clip + 1,
        doc.project.clips.len(),
        clip.name,
        beat_index_at(doc.playhead_ms, doc.project.bpm),
        doc.project.bpm,
        clip.pan_x,
        clip.pan_y,
        clip.zoom_pct,
        clip.look.short_label(),
        doc.project.safe_zone.short_label(),
    );
    tree.document(
        NID_STAGE,
        PHONE_SCREEN_RECT,
        "9:16 Vertical Video Stage",
        &stage_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ReelDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ReelDocument,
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
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GIF if is_click => {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_cover_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SRT if is_click => {
            if let Err(e) = doc.export_srt_to_fs(fs) {
                doc.status = format!("SRT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_FFMPEG if is_click => {
            if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
                doc.status = format!("FFmpeg export failed: {e}");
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
        id if (NID_SAFE_BASE..NID_SAFE_BASE + SafeZone::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_SAFE_BASE) as usize;
            doc.set_safe_zone(SafeZone::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_REFRAME_BASE..NID_REFRAME_BASE + ReframePreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_REFRAME_BASE) as usize;
            doc.set_reframe_preset(ReframePreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_PAN_X_DEC if is_click => {
            doc.adjust_pan_x(-10);
            SemanticOutcome::Ok
        }
        NID_PAN_X_INC if is_click => {
            doc.adjust_pan_x(10);
            SemanticOutcome::Ok
        }
        NID_PAN_Y_DEC if is_click => {
            doc.adjust_pan_y(-5);
            SemanticOutcome::Ok
        }
        NID_PAN_Y_INC if is_click => {
            doc.adjust_pan_y(5);
            SemanticOutcome::Ok
        }
        NID_ZOOM_DEC if is_click => {
            doc.adjust_zoom(-10);
            SemanticOutcome::Ok
        }
        NID_ZOOM_INC if is_click => {
            doc.adjust_zoom(10);
            SemanticOutcome::Ok
        }
        id if (NID_LOOK_BASE..NID_LOOK_BASE + ColorLook::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_LOOK_BASE) as usize;
            doc.set_color_look(ColorLook::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_HOOK_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::HookText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::HookText;
                doc.set_hook_text(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAPTION_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::CaptionText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::CaptionText;
                doc.set_caption_text(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TEMPLATE_BASE..NID_TEMPLATE_BASE + TitleTemplate::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_TEMPLATE_BASE) as usize;
            doc.set_title_template(TitleTemplate::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_POSITION_BASE..NID_POSITION_BASE + TitlePosition::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_POSITION_BASE) as usize;
            doc.set_title_position(TitlePosition::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ProjectPath;
                doc.project_path = String::from(v.trim());
                doc.status = format!("Project path: {}", doc.project_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TL_START if is_click => {
            doc.jump_to_start();
            SemanticOutcome::Ok
        }
        NID_TL_PREV if is_click => {
            doc.prev_clip();
            SemanticOutcome::Ok
        }
        NID_TL_NEXT if is_click => {
            doc.next_clip();
            SemanticOutcome::Ok
        }
        NID_TL_ADD if is_click => {
            doc.add_clip();
            SemanticOutcome::Ok
        }
        NID_TL_DUP if is_click => {
            doc.duplicate_active_clip();
            SemanticOutcome::Ok
        }
        NID_TL_DEL if is_click => {
            doc.delete_active_clip();
            SemanticOutcome::Ok
        }
        NID_TL_TRIM_SHORTER if is_click => {
            doc.trim_active_clip(-1);
            SemanticOutcome::Ok
        }
        NID_TL_TRIM_LONGER if is_click => {
            doc.trim_active_clip(1);
            SemanticOutcome::Ok
        }
        id if (NID_BPM_BASE..NID_BPM_BASE + BPM_PRESETS.len() as u32).contains(&id) && is_click => {
            let idx = (id - NID_BPM_BASE) as usize;
            doc.set_bpm(BPM_PRESETS[idx]);
            SemanticOutcome::Ok
        }
        NID_BEAT_SNAP if is_toggle => {
            doc.toggle_beat_snap();
            SemanticOutcome::Ok
        }
        NID_SNAP_CUT if is_click => {
            doc.snap_active_clip_to_beat();
            SemanticOutcome::Ok
        }
        id if (NID_CLIP_BASE..NID_CLIP_BASE + MAX_CLIPS as u32).contains(&id) && is_click => {
            let idx = (id - NID_CLIP_BASE) as usize;
            if idx < doc.project.clips.len() {
                doc.select_clip(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_STAGE => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => apply_stage_command(doc, cmd),
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}

/// Direct zero-coordinate stage commands via `OP_SEMANTIC_ACT` `SetValue` on `NID_STAGE`:
/// - `seek:<ms>` — seek playhead in milliseconds
/// - `beat:<1-based-beat>` — jump directly to beat marker
/// - `pan:<x>,<y>` — set reframe horizontal & vertical pan
/// - `zoom:<pct>` — set reframe zoom percentage (100..200)
fn apply_stage_command(doc: &mut ReelDocument, cmd: &str) -> SemanticOutcome {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix("seek:") {
        if let Ok(ms) = rest.trim().parse::<u32>() {
            doc.seek_ms(ms, false);
            return SemanticOutcome::Ok;
        }
    } else if let Some(rest) = trimmed.strip_prefix("beat:") {
        if let Ok(beat_num) = rest.trim().parse::<u32>() {
            let b = beat_ms(doc.project.bpm);
            let ms = beat_num.saturating_sub(1).saturating_mul(b);
            doc.seek_ms(ms, false);
            return SemanticOutcome::Ok;
        }
    } else if let Some(rest) = trimmed.strip_prefix("pan:") {
        let mut parts = rest.split(',');
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
            if let (Ok(px), Ok(py)) = (xs.trim().parse::<i32>(), ys.trim().parse::<i32>()) {
                doc.set_pan_x(px);
                doc.set_pan_y(py);
                return SemanticOutcome::Ok;
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("zoom:") {
        if let Ok(z) = rest.trim().parse::<i32>() {
            doc.set_zoom_pct(z);
            return SemanticOutcome::Ok;
        }
    }
    SemanticOutcome::Unsupported
}
