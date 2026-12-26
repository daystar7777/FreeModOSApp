//! ScreenCraft — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Exposes 71 bounded nodes (70 labeled interactive controls + status bar, `<= 96` max)
//! with unique non-zero IDs, strictly in-bounds rects, and direct stage commands.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::ScreenCraftDoc;
use crate::layout::{self, STAGE_IMG_RECT, STATUS_RECT};
use crate::model::{
    effective_zoom_pct, format_zoom_x, FocusField, FPS_OPTIONS, HUD_PRESETS, PADDING_OPTIONS,
    RADIUS_OPTIONS, SpeedMode, Wallpaper, ZOOM_PRESETS,
};

// Stable unique non-zero semantic node IDs
pub const NID_IMPORT_PNG: u32 = 10;
pub const NID_CAPTURE_FRAME: u32 = 11;
pub const NID_SAVE_PROJECT: u32 = 12;
pub const NID_LOAD_PROJECT: u32 = 13;
pub const NID_EXPORT_GIF: u32 = 14;
pub const NID_EXPORT_PNG: u32 = 15;
pub const NID_EXPORT_STRIP: u32 = 16;
pub const NID_EXPORT_MP4: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_REDO: u32 = 19;
pub const NID_RELOAD_DEMO: u32 = 20;
pub const NID_FPS_BASE: u32 = 21; // 21..=23 (8, 12, 15 FPS)
pub const NID_LOOP: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_WALLPAPER_BASE: u32 = 30; // 30..=35 (6 wallpapers)
pub const NID_PADDING_BASE: u32 = 36; // 36..=39 (0, 16, 32, 48)
pub const NID_RADIUS_BASE: u32 = 40; // 40..=42 (0, 10, 18)
pub const NID_DROP_SHADOW: u32 = 43;
pub const NID_TITLE_CHROME: u32 = 44;
pub const NID_PROJECT_PATH: u32 = 45;

pub const NID_ZOOM_BASE: u32 = 50; // 50..=53 (100, 140, 180, 220%)
pub const NID_ZOOM_AUTO: u32 = 54;
pub const NID_CLICK_RIPPLE: u32 = 55;
pub const NID_CENTER_CURSOR: u32 = 56;
pub const NID_HUD_PRESET_BASE: u32 = 57; // 57..=60 (Off, Ctrl+S, Ctrl+K, Enter)
pub const NID_HUD_INPUT: u32 = 61;
pub const NID_TRIM_IN: u32 = 62;
pub const NID_TRIM_OUT: u32 = 63;
pub const NID_TRIM_FULL: u32 = 64;
pub const NID_SPEED_BASE: u32 = 65; // 65..=67 (0.5x, 1x, 2x)
pub const NID_IMPORT_PATH: u32 = 68;

pub const NID_FIRST_FRAME: u32 = 70;
pub const NID_PREV_FRAME: u32 = 71;
pub const NID_NEXT_FRAME: u32 = 72;
pub const NID_LAST_FRAME: u32 = 73;
pub const NID_DUP_FRAME: u32 = 74;
pub const NID_DEL_FRAME: u32 = 75;
pub const NID_MOVE_LEFT: u32 = 76;
pub const NID_MOVE_RIGHT: u32 = 77;

pub const NID_FRAME_CARD_BASE: u32 = 80; // 80..=89 (up to 10 visible frame cards)

pub const NID_STAGE: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Build the bounded (`<= 96` nodes, ~70 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &ScreenCraftDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_IMPORT_PNG, layout::import_png_rect(), "Import PNG Frame", true, false);
    tree.button(NID_CAPTURE_FRAME, layout::capture_btn_rect(), "Capture Snapshot Frame", true, false);
    tree.button(NID_SAVE_PROJECT, layout::save_btn_rect(), "Save Project (.scraft.json)", true, false);
    tree.button(NID_LOAD_PROJECT, layout::load_btn_rect(), "Load Project (.scraft.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Current Frame PNG", true, false);
    tree.button(NID_EXPORT_STRIP, layout::export_strip_rect(), "Export PNG Filmstrip", true, false);
    tree.button(NID_EXPORT_MP4, layout::export_mp4_rect(), "Export FFmpeg MP4 Script", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Reload 10-Frame Showcase", true, false);

    for (i, &fps) in FPS_OPTIONS.iter().enumerate() {
        let lbl = format!("Set {fps} FPS");
        tree.button(NID_FPS_BASE + i as u32, layout::fps_rect(i), &lbl, true, doc.fps == fps);
    }
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    let play_lbl = if doc.playing { "Pause Preview (Space)" } else { "Play Preview (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Presentation Style Panel (16 interactive controls)
    for (i, wp) in Wallpaper::ALL.iter().copied().enumerate() {
        let lbl = format!("Wallpaper: {}", wp.name());
        tree.button(
            NID_WALLPAPER_BASE + i as u32,
            layout::wallpaper_rect(i),
            &lbl,
            true,
            doc.style.wallpaper == wp,
        );
    }
    for (i, &pad) in PADDING_OPTIONS.iter().enumerate() {
        let lbl = format!("Padding {pad}px");
        tree.button(
            NID_PADDING_BASE + i as u32,
            layout::padding_rect(i),
            &lbl,
            true,
            doc.style.padding == pad,
        );
    }
    for (i, &rad) in RADIUS_OPTIONS.iter().enumerate() {
        let lbl = format!("Corner Radius {rad}px");
        tree.button(
            NID_RADIUS_BASE + i as u32,
            layout::radius_rect(i),
            &lbl,
            true,
            doc.style.corner_radius == rad,
        );
    }
    tree.checkbox(
        NID_DROP_SHADOW,
        layout::drop_shadow_rect(),
        "Drop Shadow",
        doc.style.drop_shadow,
        true,
    );
    tree.checkbox(
        NID_TITLE_CHROME,
        layout::title_chrome_rect(),
        "Window Title Chrome",
        doc.style.title_chrome,
        true,
    );
    tree.textbox(
        NID_PROJECT_PATH,
        layout::project_path_rect(),
        "Project Path (.scraft.json)",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 3. Right Cursor, Zoom & Keystroke HUD Inspector (19 interactive controls)
    let cur = doc.active_frame();
    for (i, &z) in ZOOM_PRESETS.iter().enumerate() {
        let lbl = format!("Zoom Keyframe {z}% ({})", format_zoom_x(z));
        tree.button(
            NID_ZOOM_BASE + i as u32,
            layout::zoom_preset_rect(i),
            &lbl,
            true,
            cur.zoom_kf == Some(z),
        );
    }
    tree.button(
        NID_ZOOM_AUTO,
        layout::zoom_auto_rect(),
        "Auto Ease Zoom Interpolation",
        true,
        cur.zoom_kf.is_none(),
    );
    tree.checkbox(
        NID_CLICK_RIPPLE,
        layout::click_ripple_rect(),
        "Click-Ripple Halo",
        cur.click_ripple,
        true,
    );
    tree.button(
        NID_CENTER_CURSOR,
        layout::center_cursor_rect(),
        "Center Cursor Focus",
        true,
        false,
    );

    for (i, &preset) in HUD_PRESETS.iter().enumerate() {
        let lbl = if preset.is_empty() {
            String::from("Keystroke HUD: Off")
        } else {
            format!("Keystroke HUD: {preset}")
        };
        tree.button(
            NID_HUD_PRESET_BASE + i as u32,
            layout::hud_preset_rect(i),
            &lbl,
            true,
            cur.key_hud == preset,
        );
    }
    tree.textbox(
        NID_HUD_INPUT,
        layout::hud_input_rect(),
        "Custom Keystroke HUD Label",
        &cur.key_hud,
        doc.focus == FocusField::HudInput,
    );

    tree.button(NID_TRIM_IN, layout::trim_in_rect(), "Set Trim In Marker", true, false);
    tree.button(NID_TRIM_OUT, layout::trim_out_rect(), "Set Trim Out Marker", true, false);
    tree.button(NID_TRIM_FULL, layout::trim_full_rect(), "Reset Full Trim Range", true, false);

    for (i, sp) in SpeedMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Speed {}", sp.label());
        tree.button(
            NID_SPEED_BASE + i as u32,
            layout::speed_rect(i),
            &lbl,
            true,
            doc.speed == sp,
        );
    }
    tree.textbox(
        NID_IMPORT_PATH,
        layout::import_path_rect(),
        "PNG Import Path",
        &doc.import_path,
        doc.focus == FocusField::ImportPath,
    );

    // 4. Bottom Frame Strip Timeline (8 action buttons + up to 10 frame cards)
    tree.button(NID_FIRST_FRAME, layout::first_frame_rect(), "First Frame", doc.current_frame > 0, false);
    tree.button(NID_PREV_FRAME, layout::prev_frame_rect(), "Previous Frame", doc.frames.len() > 1, false);
    tree.button(NID_NEXT_FRAME, layout::next_frame_rect(), "Next Frame", doc.frames.len() > 1, false);
    tree.button(
        NID_LAST_FRAME,
        layout::last_frame_rect(),
        "Last Frame",
        doc.current_frame + 1 < doc.frames.len(),
        false,
    );
    tree.button(NID_DUP_FRAME, layout::dup_frame_rect(), "Duplicate Frame", true, false);
    tree.button(NID_DEL_FRAME, layout::del_frame_rect(), "Delete Frame", doc.frames.len() > 1, false);
    tree.button(NID_MOVE_LEFT, layout::move_left_rect(), "Move Frame Left", doc.current_frame > 0, false);
    tree.button(
        NID_MOVE_RIGHT,
        layout::move_right_rect(),
        "Move Frame Right",
        doc.current_frame + 1 < doc.frames.len(),
        false,
    );

    let vis_cards = doc.visible_timeline_count();
    for slot in 0..vis_cards {
        let fi = doc.timeline_scroll + slot;
        let fr = &doc.frames[fi];
        let eff = effective_zoom_pct(&doc.frames, fi);
        let lbl = format!("Frame {}: {}", fi + 1, fr.label);
        let in_trim = fi >= doc.trim_in && fi <= doc.trim_out;
        let val = format!(
            "{}{}{}{}",
            format_zoom_x(eff),
            if fr.zoom_kf.is_some() { "K" } else { "A" },
            if fr.click_ripple { " Ripple" } else { "" },
            if !in_trim { " [Trimmed]" } else { "" },
        );
        tree.list_item(
            NID_FRAME_CARD_BASE + slot as u32,
            layout::frame_card_rect(slot),
            &lbl,
            &val,
            doc.current_frame == fi,
        );
    }

    // 5. Center Preview Stage & Status Bar
    let eff = doc.current_effective_zoom();
    let stage_val = format!(
        "F{}/{} {} {} | Cursor({},{}) | Ripple:{} | HUD:{} | WP:{} | Trim:F{}..F{}",
        doc.current_frame + 1,
        doc.frames.len(),
        format_zoom_x(eff),
        if cur.zoom_kf.is_some() { "Key" } else { "Auto" },
        cur.cursor_x,
        cur.cursor_y,
        if cur.click_ripple { "ON" } else { "OFF" },
        if cur.key_hud.is_empty() { "-" } else { &cur.key_hud },
        doc.style.wallpaper.short_label(),
        doc.trim_in + 1,
        doc.trim_out + 1,
    );
    tree.document(
        NID_STAGE,
        STAGE_IMG_RECT,
        "ScreenCraft Preview Stage",
        &stage_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ScreenCraftDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ScreenCraftDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_IMPORT_PNG if is_click => {
            if let Err(e) = doc.import_png_frame(fs) {
                doc.status = format!("Import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_CAPTURE_FRAME if is_click => {
            doc.capture_new_frame();
            SemanticOutcome::Ok
        }
        NID_SAVE_PROJECT if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_PROJECT if is_click => {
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
            if let Err(e) = doc.export_frame_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_STRIP if is_click => {
            if let Err(e) = doc.export_strip_png_to_fs(fs) {
                doc.status = format!("Strip export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MP4 if is_click => {
            if let Err(e) = doc.export_mp4_script_to_fs(fs) {
                doc.status = format!("MP4 script export failed: {e}");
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
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        id if (NID_FPS_BASE..NID_FPS_BASE + FPS_OPTIONS.len() as u32).contains(&id) && is_click => {
            let idx = (id - NID_FPS_BASE) as usize;
            doc.set_fps(FPS_OPTIONS[idx]);
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click || matches!(action, SemanticAction::Toggle) => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_WALLPAPER_BASE..NID_WALLPAPER_BASE + Wallpaper::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_WALLPAPER_BASE) as usize;
            doc.set_wallpaper(Wallpaper::from_index(idx));
            SemanticOutcome::Ok
        }
        id if (NID_PADDING_BASE..NID_PADDING_BASE + PADDING_OPTIONS.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_PADDING_BASE) as usize;
            doc.set_padding(PADDING_OPTIONS[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_RADIUS_BASE..NID_RADIUS_BASE + RADIUS_OPTIONS.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_RADIUS_BASE) as usize;
            doc.set_corner_radius(RADIUS_OPTIONS[idx]);
            SemanticOutcome::Ok
        }
        NID_DROP_SHADOW if is_toggle => {
            doc.toggle_drop_shadow();
            SemanticOutcome::Ok
        }
        NID_TITLE_CHROME if is_toggle => {
            doc.toggle_title_chrome();
            SemanticOutcome::Ok
        }
        NID_PROJECT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.project_path = String::from(v.trim());
                doc.focus = FocusField::ProjectPath;
                doc.status = format!("Project path set: {}", doc.project_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ZOOM_BASE..NID_ZOOM_BASE + ZOOM_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_ZOOM_BASE) as usize;
            doc.set_zoom_kf(Some(ZOOM_PRESETS[idx]));
            SemanticOutcome::Ok
        }
        NID_ZOOM_AUTO if is_click => {
            doc.set_zoom_kf(None);
            SemanticOutcome::Ok
        }
        NID_CLICK_RIPPLE if is_toggle => {
            doc.toggle_click_ripple();
            SemanticOutcome::Ok
        }
        NID_CENTER_CURSOR if is_click => {
            doc.center_cursor();
            SemanticOutcome::Ok
        }
        id if (NID_HUD_PRESET_BASE..NID_HUD_PRESET_BASE + HUD_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_HUD_PRESET_BASE) as usize;
            doc.set_key_hud(HUD_PRESETS[idx]);
            SemanticOutcome::Ok
        }
        NID_HUD_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::HudInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.set_key_hud(v);
                doc.focus = FocusField::HudInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRIM_IN if is_click => {
            doc.set_trim_in_here();
            SemanticOutcome::Ok
        }
        NID_TRIM_OUT if is_click => {
            doc.set_trim_out_here();
            SemanticOutcome::Ok
        }
        NID_TRIM_FULL if is_click => {
            doc.reset_trim_full();
            SemanticOutcome::Ok
        }
        id if (NID_SPEED_BASE..NID_SPEED_BASE + SpeedMode::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_SPEED_BASE) as usize;
            doc.set_speed(SpeedMode::from_index(idx));
            SemanticOutcome::Ok
        }
        NID_IMPORT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ImportPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.import_path = String::from(v.trim());
                doc.focus = FocusField::ImportPath;
                doc.status = format!("Import path set: {}", doc.import_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FIRST_FRAME if is_click => {
            doc.first_frame();
            SemanticOutcome::Ok
        }
        NID_PREV_FRAME if is_click => {
            doc.prev_frame();
            SemanticOutcome::Ok
        }
        NID_NEXT_FRAME if is_click => {
            doc.next_frame();
            SemanticOutcome::Ok
        }
        NID_LAST_FRAME if is_click => {
            doc.last_frame();
            SemanticOutcome::Ok
        }
        NID_DUP_FRAME if is_click => {
            doc.duplicate_frame();
            SemanticOutcome::Ok
        }
        NID_DEL_FRAME if is_click => {
            doc.delete_frame();
            SemanticOutcome::Ok
        }
        NID_MOVE_LEFT if is_click => {
            doc.move_frame_left();
            SemanticOutcome::Ok
        }
        NID_MOVE_RIGHT if is_click => {
            doc.move_frame_right();
            SemanticOutcome::Ok
        }
        id if (NID_FRAME_CARD_BASE..NID_FRAME_CARD_BASE + 10).contains(&id) && is_click => {
            let slot = (id - NID_FRAME_CARD_BASE) as usize;
            let fidx = doc.timeline_scroll + slot;
            if fidx < doc.frames.len() {
                doc.select_frame(fidx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_STAGE => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => apply_stage_command(doc, cmd),
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}

/// Direct scriptable stage commands via `SetValue` on `NID_STAGE`:
/// - `"cursor <x> <y>"`
/// - `"zoom <100|140|180|220|auto>"`
/// - `"hud <text>"`
/// - `"ripple <on|off|toggle>"`
/// - `"frame <1..N>"`
fn apply_stage_command(doc: &mut ScreenCraftDoc, cmd: &str) -> SemanticOutcome {
    let trimmed = cmd.trim();
    let mut parts = trimmed.split_whitespace();
    let Some(op) = parts.next() else {
        return SemanticOutcome::Unsupported;
    };
    match op.to_ascii_lowercase().as_str() {
        "cursor" => {
            let (Some(xs), Some(ys)) = (parts.next(), parts.next()) else {
                return SemanticOutcome::Unsupported;
            };
            let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_cursor_pos(x, y);
            SemanticOutcome::Ok
        }
        "zoom" => {
            let Some(val) = parts.next() else {
                return SemanticOutcome::Unsupported;
            };
            if val.eq_ignore_ascii_case("auto") {
                doc.set_zoom_kf(None);
                return SemanticOutcome::Ok;
            }
            let Ok(pct) = val.trim_end_matches('%').parse::<u16>() else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_zoom_kf(Some(pct));
            SemanticOutcome::Ok
        }
        "hud" => {
            let rest = trimmed.get(3..).unwrap_or("").trim();
            doc.set_key_hud(rest);
            SemanticOutcome::Ok
        }
        "ripple" => {
            match parts.next().unwrap_or("toggle").to_ascii_lowercase().as_str() {
                "on" => {
                    if !doc.active_frame().click_ripple {
                        doc.toggle_click_ripple();
                    }
                }
                "off" => {
                    if doc.active_frame().click_ripple {
                        doc.toggle_click_ripple();
                    }
                }
                _ => doc.toggle_click_ripple(),
            }
            SemanticOutcome::Ok
        }
        "frame" => {
            let Some(fs) = parts.next() else {
                return SemanticOutcome::Unsupported;
            };
            let Ok(one_based) = fs.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if one_based >= 1 && one_based <= doc.frames.len() {
                doc.select_frame(one_based - 1);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        _ => SemanticOutcome::Unsupported,
    }
}
