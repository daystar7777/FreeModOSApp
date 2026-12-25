//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for EffectStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 50+ richly labeled controls (<= 96 `MAX_NODES`) covering transport, timeline,
//! layer management, keyframe & easing control, blend modes, per-layer & master 7-VFX stack,
//! project `.ecomp` save/load, and Animated GIF89a / PNG / PNG Sprite Strip exports.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_CHECKED, ST_ENABLED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::comp::{LayerKind, MAX_LAYERS};
use crate::engine::{
    AppState, FocusArea, InspectorTab, LayerVfxKind, Layout, PropField, FILES_VISIBLE,
    TIMELINE_VISIBLE,
};
use crate::vfx::VfxKind;

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

// Row 1 Toolbar (10..=23)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE_ECOMP: u32 = 11;
pub const NID_LOAD_ECOMP: u32 = 12;
pub const NID_DEMO: u32 = 13;
pub const NID_EXP_GIF: u32 = 14;
pub const NID_EXP_PNG: u32 = 15;
pub const NID_EXP_STRIP: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_START: u32 = 19;
pub const NID_PREV_FRAME: u32 = 20;
pub const NID_PLAY_PAUSE: u32 = 21;
pub const NID_NEXT_FRAME: u32 = 22;
pub const NID_FPS: u32 = 23;

// Row 2 Layer & Keyframe Strip (30..=43)
pub const NID_ADD_LAYER_BASE: u32 = 30; // 30..=34 (Shape, Ring, Title, Particle, GlowOrb)
pub const NID_LAYER_DUP: u32 = 35;
pub const NID_LAYER_UP: u32 = 36;
pub const NID_LAYER_DOWN: u32 = 37;
pub const NID_LAYER_MUTE: u32 = 38;
pub const NID_LAYER_SOLO: u32 = 39;
pub const NID_LAYER_DEL: u32 = 40;
pub const NID_KEY_ADD: u32 = 41;
pub const NID_KEY_DEL: u32 = 42;
pub const NID_EASING: u32 = 43;

// Viewport & Timeline (50..=59)
pub const NID_VIEWPORT: u32 = 50;
pub const NID_TIMELINE_RULER: u32 = 51;
pub const NID_LAYER_TRACK_BASE: u32 = 52; // 52..=56 (5 visible timeline tracks)

// Inspector Tabs & Filename (60..=63)
pub const NID_TAB_TRANSFORM: u32 = 60;
pub const NID_TAB_VFX: u32 = 61;
pub const NID_TAB_PROJECT: u32 = 62;
pub const NID_FILENAME: u32 = 63;

// Transform Tab (70..=89)
pub const NID_BLEND_MODE: u32 = 70;
pub const NID_PROP_DEC_BASE: u32 = 71; // 71..=75 (PosX, PosY, Scale, Rot, Opac)
pub const NID_PROP_INC_BASE: u32 = 76; // 76..=80
pub const NID_LAYER_VFX_BASE: u32 = 81; // 81..=84 (Bloom, Chromatic, Blur, Wave)

// VFX Stack Tab (90..=119)
pub const NID_VFX_RESET: u32 = 90;
pub const NID_VFX_PRESET: u32 = 91;
pub const NID_VFX_TOGGLE_BASE: u32 = 92; // 92..=98 (7 VFX toggles)
pub const NID_VFX_DEC_BASE: u32 = 100;   // 100..=106 (7 VFX intensity -)
pub const NID_VFX_INC_BASE: u32 = 110;   // 110..=116 (7 VFX intensity +)

// Project Tab (120..=135)
pub const NID_REFRESH_FILES: u32 = 120;
pub const NID_FILE_LIST: u32 = 121;
pub const NID_FILE_ITEM_BASE: u32 = 122; // 122..=127 (6 file rows)

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = state.comp.active();
    let xf = active.evaluate(state.comp.playhead);
    let n_layers = state.comp.layers.len();

    // 1. Row 1 Toolbar (14 nodes)
    tree.button(NID_NEW, l.btn_new, "New Composition", true, false);
    tree.button(NID_SAVE_ECOMP, l.btn_save, "Save Project (.ecomp)", true, false);
    tree.button(NID_LOAD_ECOMP, l.btn_load, "Load Project (.ecomp)", true, false);
    tree.button(NID_DEMO, l.btn_demo, "Load Cosmic Showcase", true, false);
    tree.button(NID_EXP_GIF, l.btn_exp_gif, "Export Animated GIF", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export Frame PNG", true, false);
    tree.button(NID_EXP_STRIP, l.btn_exp_strip, "Export PNG Sprite Strip", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.comp.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.comp.redo_len() > 0, false);
    tree.button(NID_START, l.btn_start, "Jump to Start Frame", true, false);
    tree.button(NID_PREV_FRAME, l.btn_prev, "Previous Frame", true, false);
    tree.push(
        NID_PLAY_PAUSE,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | if state.playing { ST_SELECTED } else { 0 },
        l.btn_play,
        if state.playing { "Pause Playback" } else { "Play Animation" },
        if state.playing { "Playing" } else { "Paused" },
    );
    tree.button(NID_NEXT_FRAME, l.btn_next, "Next Frame", true, false);
    tree.push(
        NID_FPS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_fps,
        "Frame Rate (FPS)",
        &format!("{} FPS", state.comp.fps),
    );

    // 2. Row 2 Layer & Keyframe Strip (14 nodes)
    for (i, &(kind, rect)) in l.add_layer_btns.iter().enumerate() {
        tree.button(
            NID_ADD_LAYER_BASE + i as u32,
            rect,
            &format!("Add {} Layer", kind.label()),
            n_layers < MAX_LAYERS,
            false,
        );
    }
    tree.button(NID_LAYER_DUP, l.btn_layer_dup, "Duplicate Layer", n_layers < MAX_LAYERS, false);
    tree.button(NID_LAYER_UP, l.btn_layer_up, "Move Layer Up", state.comp.active_layer + 1 < n_layers, false);
    tree.button(NID_LAYER_DOWN, l.btn_layer_down, "Move Layer Down", state.comp.active_layer > 0, false);
    tree.checkbox(NID_LAYER_MUTE, l.btn_layer_mute, "Mute Layer", active.muted, true);
    tree.checkbox(NID_LAYER_SOLO, l.btn_layer_solo, "Solo Layer", active.solo, true);
    tree.button(NID_LAYER_DEL, l.btn_layer_del, "Delete Layer", n_layers > 1, false);
    tree.button(
        NID_KEY_ADD,
        l.btn_key_add,
        "Add Keyframe at Playhead",
        true,
        active.has_keyframe_at(state.comp.playhead),
    );
    tree.button(
        NID_KEY_DEL,
        l.btn_key_del,
        "Remove Keyframe at Playhead",
        active.has_keyframe_at(state.comp.playhead) && active.keyframes.len() > 1,
        false,
    );
    tree.push(
        NID_EASING,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_easing,
        "Keyframe Easing",
        state.comp.default_easing.label(),
    );

    // 3. Live Canvas Viewport + Timeline (up to 7 nodes)
    let vp_val = format!(
        "F{:02}/{} @ {}FPS | {}x{} | Active:'{}' ({} X={} Y={} S={}% R={} O={}%) | VFX:{}",
        state.comp.playhead + 1,
        state.comp.frames,
        state.comp.fps,
        state.comp.width,
        state.comp.height,
        active.name,
        active.blend_mode.short_label(),
        xf.pos_x,
        xf.pos_y,
        xf.scale,
        xf.rotation,
        xf.opacity,
        state.comp.vfx.enabled_count()
    );
    tree.document(
        NID_VIEWPORT,
        l.viewport,
        "EffectStudio Viewport",
        &vp_val,
        state.focus == FocusArea::Canvas,
    );
    tree.push(
        NID_TIMELINE_RULER,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.timeline_ruler,
        "Timeline Scrubber",
        &format!("Frame {}/{}", state.comp.playhead + 1, state.comp.frames),
    );
    for slot in 0..TIMELINE_VISIBLE {
        let Some(idx) = state.layer_index_for_slot(slot) else {
            break;
        };
        let layer = &state.comp.layers[idx];
        let val = format!(
            "{} | {} keys{}{}",
            layer.blend_mode.short_label(),
            layer.keyframes.len(),
            if layer.muted { " [Muted]" } else { "" },
            if layer.solo { " [Solo]" } else { "" }
        );
        tree.list_item(
            NID_LAYER_TRACK_BASE + slot as u32,
            l.timeline_rows[slot],
            &layer.name,
            &val,
            idx == state.comp.active_layer,
        );
    }

    // 4. Right Inspector Tabs & Persistent Filename (4 nodes)
    tree.tab(
        NID_TAB_TRANSFORM,
        l.tab_transform,
        "Transform",
        state.inspector_tab == InspectorTab::Transform,
        false,
    );
    tree.tab(
        NID_TAB_VFX,
        l.tab_vfx,
        "VFX Stack",
        state.inspector_tab == InspectorTab::VfxStack,
        false,
    );
    tree.tab(
        NID_TAB_PROJECT,
        l.tab_project,
        "Project",
        state.inspector_tab == InspectorTab::Project,
        false,
    );
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Project Filename",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 5. Active Inspector Tab Controls
    match state.inspector_tab {
        InspectorTab::Transform => {
            tree.push(
                NID_BLEND_MODE,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.btn_blend,
                "Blend Mode",
                active.blend_mode.label(),
            );
            let vals = [
                format!("{} px", xf.pos_x),
                format!("{} px", xf.pos_y),
                format!("{}%", xf.scale),
                format!("{} deg", xf.rotation),
                format!("{}%", xf.opacity),
            ];
            for (i, &(field, _, dec_r, inc_r)) in l.prop_rows.iter().enumerate() {
                tree.push(
                    NID_PROP_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    dec_r,
                    &format!("{} -", field.label()),
                    &vals[i],
                );
                tree.push(
                    NID_PROP_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    inc_r,
                    &format!("{} +", field.label()),
                    &vals[i],
                );
            }
            for (i, &(lv, rect)) in l.layer_vfx_btns.iter().enumerate() {
                let checked = match lv {
                    LayerVfxKind::Bloom => active.vfx.bloom,
                    LayerVfxKind::Chromatic => active.vfx.chromatic,
                    LayerVfxKind::Blur => active.vfx.blur,
                    LayerVfxKind::Wave => active.vfx.wave,
                };
                tree.checkbox(NID_LAYER_VFX_BASE + i as u32, rect, lv.label(), checked, true);
            }
        }
        InspectorTab::VfxStack => {
            tree.button(NID_VFX_RESET, l.btn_vfx_reset, "Reset All VFX", true, false);
            tree.button(NID_VFX_PRESET, l.btn_vfx_preset, "Apply Cyber CRT Preset", true, false);
            for (i, &(kind, _, tog_r, dec_r, inc_r)) in l.vfx_rows.iter().enumerate() {
                let slot = state.comp.vfx.slot(kind);
                let val = format!("{}%", slot.intensity);
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
                if slot.enabled {
                    st |= ST_CHECKED;
                }
                tree.push(
                    NID_VFX_TOGGLE_BASE + i as u32,
                    Role::Checkbox,
                    st,
                    tog_r,
                    kind.label(),
                    &val,
                );
                tree.push(
                    NID_VFX_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    dec_r,
                    &format!("{} -", kind.short_label()),
                    &val,
                );
                tree.push(
                    NID_VFX_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    inc_r,
                    &format!("{} +", kind.short_label()),
                    &val,
                );
            }
        }
        InspectorTab::Project => {
            tree.button(NID_REFRESH_FILES, l.btn_refresh_files, "Scan /home Files", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.list(NID_FILE_LIST, l.file_list_rect, "Home Studio Files", &fl_val);
            for slot in 0..FILES_VISIBLE {
                let idx = state.file_scroll + slot;
                let Some(entry) = state.home_files.get(idx) else {
                    break;
                };
                let val = format!("{} {} B", entry.badge, entry.size);
                tree.list_item(
                    NID_FILE_ITEM_BASE + slot as u32,
                    l.file_rows[slot],
                    &entry.name,
                    &val,
                    false,
                );
            }
        }
    }

    // 6. Status Bar (1 node)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

pub fn handle_semantic_act(
    state: &mut AppState,
    _l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_NEW => match action {
            SemanticAction::Invoke => { state.new_blank_comp(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_ECOMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_ecomp(fs) {
                    state.status = format!("Save failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_ECOMP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_current_ecomp(fs) {
                    state.status = format!("Load failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => { state.reset_showcase(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_GIF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_gif(fs) {
                    state.status = format!("Export GIF failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_STRIP => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_strip(fs) {
                    state.status = format!("Export Strip failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => { state.undo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => { state.redo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_START => match action {
            SemanticAction::Invoke => {
                state.seek(0);
                state.status = String::from("Playhead jumped to start (F01)");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_FRAME => match action {
            SemanticAction::Invoke => {
                state.step_frame(-1);
                state.status = format!("Frame F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_play();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_FRAME => match action {
            SemanticAction::Invoke => {
                state.step_frame(1);
                state.status = format!("Frame F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FPS => match action {
            SemanticAction::Invoke => {
                let fps = state.comp.cycle_fps();
                state.status = format!("Timeline frame rate set to {} FPS", fps);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ADD_LAYER_BASE..NID_ADD_LAYER_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke => {
                let kind = LayerKind::ADDABLE[(id - NID_ADD_LAYER_BASE) as usize];
                if state.comp.add_layer(kind) {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = format!("Added layer '{}'", state.comp.active().name);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DUP => match action {
            SemanticAction::Invoke => {
                if state.comp.duplicate_active_layer() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = format!("Duplicated layer '{}'", state.comp.active().name);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_UP => match action {
            SemanticAction::Invoke => {
                if state.comp.move_layer_up() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Moved layer up");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DOWN => match action {
            SemanticAction::Invoke => {
                if state.comp.move_layer_down() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Moved layer down");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_MUTE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let muted = state.comp.toggle_mute_active();
                state.re_render();
                state.status = format!(
                    "Layer '{}' {}",
                    state.comp.active().name,
                    if muted { "muted" } else { "unmuted" }
                );
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_SOLO => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let solo = state.comp.toggle_solo_active();
                state.re_render();
                state.status = format!(
                    "Layer '{}' solo {}",
                    state.comp.active().name,
                    if solo { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DEL => match action {
            SemanticAction::Invoke => {
                if state.comp.delete_active_layer() {
                    state.ensure_active_layer_visible();
                    state.re_render();
                    state.status = String::from("Deleted layer");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_KEY_ADD => match action {
            SemanticAction::Invoke => {
                state.comp.set_keyframe_at_playhead();
                state.re_render();
                state.status = format!("Set keyframe at F{:02}", state.comp.playhead + 1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_KEY_DEL => match action {
            SemanticAction::Invoke => {
                if state.comp.remove_keyframe_at_playhead() {
                    state.re_render();
                    state.status = format!("Removed keyframe at F{:02}", state.comp.playhead + 1);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EASING => match action {
            SemanticAction::Invoke => {
                let e = state.comp.cycle_easing();
                state.re_render();
                state.status = format!("Easing set to {}", e.label());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Canvas;
                if state.execute_canvas_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_RULER => match action {
            SemanticAction::Invoke => {
                state.step_frame(4);
                state.status = format!("Scrubbed to F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                if let Ok(f) = v.trim().parse::<u16>() {
                    state.seek(f);
                    state.status = format!("Scrubbed to F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_TRACK_BASE..NID_LAYER_TRACK_BASE + TIMELINE_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_LAYER_TRACK_BASE) as usize;
            let Some(idx) = state.layer_index_for_slot(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_layer(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    state.select_layer(idx);
                    let muted = state.comp.toggle_mute_active();
                    state.re_render();
                    state.status = format!(
                        "'{}' {}",
                        state.comp.active().name,
                        if muted { "muted" } else { "unmuted" }
                    );
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_TAB_TRANSFORM => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Transform;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_VFX => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::VfxStack;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_PROJECT => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Project;
                state.refresh_home_files(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Filename;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_filename(v);
                state.status = format!("Filename set to {}", state.filename);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BLEND_MODE if state.inspector_tab == InspectorTab::Transform => match action {
            SemanticAction::Invoke => {
                let m = state.comp.cycle_blend_active();
                state.re_render();
                state.status = format!("Blend mode -> {}", m.label());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_PROP_DEC_BASE..NID_PROP_DEC_BASE + 5).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let field = PropField::ALL[(id - NID_PROP_DEC_BASE) as usize];
                    state.step_property(field, -1);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_PROP_INC_BASE..NID_PROP_INC_BASE + 5).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let field = PropField::ALL[(id - NID_PROP_INC_BASE) as usize];
                    state.step_property(field, 1);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_LAYER_VFX_BASE..NID_LAYER_VFX_BASE + 4).contains(&id) =>
        {
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    let lv = LayerVfxKind::ALL[(id - NID_LAYER_VFX_BASE) as usize];
                    state.toggle_layer_vfx(lv);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_VFX_RESET if state.inspector_tab == InspectorTab::VfxStack => match action {
            SemanticAction::Invoke => { state.reset_vfx(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VFX_PRESET if state.inspector_tab == InspectorTab::VfxStack => match action {
            SemanticAction::Invoke => { state.apply_vfx_preset(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::VfxStack
            && (NID_VFX_TOGGLE_BASE..NID_VFX_TOGGLE_BASE + 7).contains(&id) =>
        {
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    let kind = VfxKind::ALL[(id - NID_VFX_TOGGLE_BASE) as usize];
                    state.toggle_vfx(kind);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::VfxStack
            && (NID_VFX_DEC_BASE..NID_VFX_DEC_BASE + 7).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let kind = VfxKind::ALL[(id - NID_VFX_DEC_BASE) as usize];
                    state.step_vfx_intensity(kind, -10);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::VfxStack
            && (NID_VFX_INC_BASE..NID_VFX_INC_BASE + 7).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let kind = VfxKind::ALL[(id - NID_VFX_INC_BASE) as usize];
                    state.step_vfx_intensity(kind, 10);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_REFRESH_FILES if state.inspector_tab == InspectorTab::Project => match action {
            SemanticAction::Invoke => {
                state.refresh_home_files(fs);
                state.status = format!("Scanned /home ({} studio files)", state.home_files.len());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Project
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx).cloned() else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if entry.badge == "ECOMP" {
                        if let Err(e) = state.load_ecomp_path(&entry.path, fs) {
                            state.status = format!("Load failed: {}", e);
                        }
                    } else {
                        state.set_filename(&entry.name);
                        state.status = format!("Selected file {}", entry.name);
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
