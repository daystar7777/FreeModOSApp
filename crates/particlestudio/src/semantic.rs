//! ParticleStudio — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Publishes 80 bounded nodes (`<= 96`, 79 labeled interactive controls + 1 status label)
//! with unique non-zero IDs and strictly in-bounds `Rect`s.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::ParticleDocument;
use crate::layout::{self, STAGE_RECT, STATUS_RECT};
use crate::model::{
    BlendMode, ColorThemeId, EmitterShape, FocusField, ParamId, ParticleShape, PresetId,
    FRAME_COUNT,
};

// Stable unique non-zero semantic node IDs
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_EXPORT_GIF: u32 = 12;
pub const NID_EXPORT_SHEET: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;

pub const NID_PRESET_BASE: u32 = 20; // 20..=25 (6 presets)
pub const NID_EMITTER_SHAPE_BASE: u32 = 30; // 30..=32 (3 shapes)
pub const NID_PARTICLE_SHAPE_BASE: u32 = 34; // 34..=37 (4 shapes)
pub const NID_BLEND_MODE_BASE: u32 = 38; // 38..=39 (2 blend modes)
pub const NID_COLOR_THEME_BASE: u32 = 40; // 40..=45 (6 color themes)

pub const NID_PARAM_DEC_BASE: u32 = 50; // 50..=58 (9 param '-')
pub const NID_PARAM_INC_BASE: u32 = 60; // 60..=68 (9 param '+')
pub const NID_PATH_INPUT: u32 = 70;

pub const NID_PREV_FRAME: u32 = 72;
pub const NID_PLAY_PAUSE: u32 = 73;
pub const NID_NEXT_FRAME: u32 = 74;
pub const NID_FPS_12: u32 = 75;
pub const NID_FPS_24: u32 = 76;
pub const NID_LOOP: u32 = 77;
pub const NID_RESEED: u32 = 78;

pub const NID_FRAME_BASE: u32 = 80; // 80..=103 (24 timeline frame dots)

pub const NID_STAGE: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Build the deterministic bounded OS-Native Semantic Tree (80 nodes, 79 interactive controls).
pub fn build_semantic_tree(doc: &ParticleDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (7 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Emitter (.emitter.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Emitter (.emitter.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a", true, false);
    tree.button(
        NID_EXPORT_SHEET,
        layout::export_sheet_rect(),
        "Export 6x4 PNG Spritesheet",
        true,
        false,
    );
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Single Frame PNG", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    // 2. Left Panel — Presets, Shapes, Blend, Color Ramp Themes (21 interactive controls)
    for (i, preset) in PresetId::ALL.iter().copied().enumerate() {
        let lbl = format!("Preset: {}", preset.name());
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.preset == preset,
        );
    }

    for (i, shape) in EmitterShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Emitter Shape: {}", shape.name());
        tree.button(
            NID_EMITTER_SHAPE_BASE + i as u32,
            layout::emitter_shape_rect(i),
            &lbl,
            true,
            doc.config.emitter_shape == shape,
        );
    }

    for (i, shape) in ParticleShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Particle Shape: {}", shape.name());
        tree.button(
            NID_PARTICLE_SHAPE_BASE + i as u32,
            layout::particle_shape_rect(i),
            &lbl,
            true,
            doc.config.particle_shape == shape,
        );
    }

    for (i, mode) in BlendMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Blend Mode: {}", mode.name());
        tree.button(
            NID_BLEND_MODE_BASE + i as u32,
            layout::blend_mode_rect(i),
            &lbl,
            true,
            doc.config.blend_mode == mode,
        );
    }

    for (i, theme) in ColorThemeId::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Ramp: {}", theme.full_name());
        tree.button(
            NID_COLOR_THEME_BASE + i as u32,
            layout::color_theme_rect(i),
            &lbl,
            true,
            doc.config.color_theme == theme,
        );
    }

    // 3. Right Panel — 9 Emitter Parameters (-) & (+) + Config Path (19 interactive controls)
    for (i, param) in ParamId::ALL.iter().copied().enumerate() {
        let cur = doc.config.get_param(param);
        let (mn, mx, _) = param.bounds_step();
        let val_s = param.format_value(cur);
        let dec_lbl = format!("Decrease {} ({})", param.name(), val_s);
        let inc_lbl = format!("Increase {} ({})", param.name(), val_s);
        let can_dec = param == ParamId::DirDeg || cur > mn;
        let can_inc = param == ParamId::DirDeg || cur < mx;
        tree.button(NID_PARAM_DEC_BASE + i as u32, layout::param_dec_rect(i), &dec_lbl, can_dec, false);
        tree.button(NID_PARAM_INC_BASE + i as u32, layout::param_inc_rect(i), &inc_lbl, can_inc, false);
    }
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Emitter Config Path",
        &doc.config_path,
        doc.focus == FocusField::ConfigPath,
    );

    // 4. Bottom Timeline Transport (7 interactive controls) + 24 Frame Dots (24 interactive controls)
    tree.button(NID_PREV_FRAME, layout::prev_frame_rect(), "Previous Frame", true, false);
    let play_lbl = if doc.playing {
        "Pause Playback (Space)"
    } else {
        "Play Playback (Space)"
    };
    tree.button(NID_PLAY_PAUSE, layout::play_pause_rect(), play_lbl, true, doc.playing);
    tree.button(NID_NEXT_FRAME, layout::next_frame_rect(), "Next Frame", true, false);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);
    tree.button(NID_FPS_24, layout::fps24_rect(), "24 FPS", true, doc.fps == 24);
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    tree.button(NID_RESEED, layout::reseed_rect(), "Reseed PRNG", true, false);

    for f in 0..FRAME_COUNT {
        let lbl = format!("Frame {}", f + 1);
        let val = if f == doc.current_frame { "active" } else { "" };
        tree.list_item(
            NID_FRAME_BASE + f as u32,
            layout::frame_dot_rect(f),
            &lbl,
            val,
            doc.current_frame == f,
        );
    }

    // 5. Center Particle Stage Document (1 interactive control) & Status Label (1 non-interactive)
    let stage_val = format!(
        "{} | F{}/{} {}fps | {} {} {} | Origin ({},{})",
        doc.preset.name(),
        doc.current_frame + 1,
        FRAME_COUNT,
        doc.fps,
        doc.config.emitter_shape.name(),
        doc.config.particle_shape.short_label(),
        doc.config.blend_mode.name(),
        doc.config.origin_x,
        doc.config.origin_y,
    );
    tree.document(
        NID_STAGE,
        STAGE_RECT,
        "Particle VFX Stage",
        &stage_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ParticleDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ParticleDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_config_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_config_from_fs(fs) {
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
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Sheet export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_frame_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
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
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PresetId::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            if let Some(pid) = PresetId::from_index((id - NID_PRESET_BASE) as usize) {
                doc.select_preset(pid);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_EMITTER_SHAPE_BASE
            ..NID_EMITTER_SHAPE_BASE + EmitterShape::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let shape = EmitterShape::ALL[(id - NID_EMITTER_SHAPE_BASE) as usize];
            doc.set_emitter_shape(shape);
            SemanticOutcome::Ok
        }
        id if (NID_PARTICLE_SHAPE_BASE
            ..NID_PARTICLE_SHAPE_BASE + ParticleShape::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let shape = ParticleShape::ALL[(id - NID_PARTICLE_SHAPE_BASE) as usize];
            doc.set_particle_shape(shape);
            SemanticOutcome::Ok
        }
        id if (NID_BLEND_MODE_BASE..NID_BLEND_MODE_BASE + BlendMode::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let mode = BlendMode::ALL[(id - NID_BLEND_MODE_BASE) as usize];
            doc.set_blend_mode(mode);
            SemanticOutcome::Ok
        }
        id if (NID_COLOR_THEME_BASE..NID_COLOR_THEME_BASE + ColorThemeId::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            if let Some(theme) = ColorThemeId::from_index((id - NID_COLOR_THEME_BASE) as usize) {
                doc.set_color_theme(theme);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + ParamId::ALL.len() as u32)
            .contains(&id) =>
        {
            let param = ParamId::ALL[(id - NID_PARAM_DEC_BASE) as usize];
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.nudge_param(param, -1);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) => match s.trim().parse::<i32>() {
                    Ok(v) => {
                        doc.set_param_with_undo(param, v, true);
                        SemanticOutcome::Ok
                    }
                    Err(_) => SemanticOutcome::Unsupported,
                },
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + ParamId::ALL.len() as u32)
            .contains(&id) =>
        {
            let param = ParamId::ALL[(id - NID_PARAM_INC_BASE) as usize];
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.nudge_param(param, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) => match s.trim().parse::<i32>() {
                    Ok(v) => {
                        doc.set_param_with_undo(param, v, true);
                        SemanticOutcome::Ok
                    }
                    Err(_) => SemanticOutcome::Unsupported,
                },
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.config_path = String::from(v.trim());
                doc.status = format!("Config path set: {}", doc.config_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ConfigPath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_FRAME if is_click => {
            doc.prev_frame();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        NID_NEXT_FRAME if is_click => {
            doc.next_frame();
            SemanticOutcome::Ok
        }
        NID_FPS_12 if is_click => {
            doc.set_fps(12);
            SemanticOutcome::Ok
        }
        NID_FPS_24 if is_click => {
            doc.set_fps(24);
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_RESEED if is_click => {
            doc.reseed();
            SemanticOutcome::Ok
        }
        id if (NID_FRAME_BASE..NID_FRAME_BASE + FRAME_COUNT as u32).contains(&id) && is_click => {
            let f = (id - NID_FRAME_BASE) as usize;
            doc.select_frame(f);
            SemanticOutcome::Ok
        }
        NID_STAGE => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_stage_command(cmd) {
                Ok(()) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Stage cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Invoke => {
                doc.set_origin(128, 128, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
