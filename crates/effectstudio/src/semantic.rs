//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema, and `OP_SEMANTIC_ACT` router for EffectStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes `NID_APP_CTL` (`id=1`), `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` with
//! `parent_id` links, explicit `CAP_*` bits, and full command control over transport, timeline,
//! layers, keyframes, easing, blend modes, per-layer & master 7-VFX stack, and exports.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::comp::{BlendMode, Easing, LayerKind, MAX_LAYERS, VALID_FPS};
use crate::engine::{
    now_ms, AppState, FocusArea, InspectorTab, LayerVfxKind, Layout, PropField, FILES_VISIBLE,
    LAYER_PALETTE, TIMELINE_VISIBLE,
};
use crate::vfx::VfxKind;

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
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
pub const NID_TIMELINE_AREA: u32 = 58;

// Inspector Tabs & Filename (60..=63)
pub const NID_TAB_TRANSFORM: u32 = 60;
pub const NID_TAB_VFX: u32 = 61;
pub const NID_TAB_PROJECT: u32 = 62;
pub const NID_FILENAME: u32 = 63;

// Transform Tab (70..=89, 140..=145)
pub const NID_BLEND_MODE: u32 = 70;
pub const NID_PROP_DEC_BASE: u32 = 71; // 71..=75 (PosX, PosY, Scale, Rot, Opac)
pub const NID_PROP_INC_BASE: u32 = 76; // 76..=80
pub const NID_LAYER_VFX_BASE: u32 = 81; // 81..=84 (Bloom, Chromatic, Blur, Wave)
pub const NID_PROP_SLIDER_BASE: u32 = 85; // 85..=89 (5 Transform sliders)
pub const NID_COLOR_SWATCH_BASE: u32 = 140; // 140..=145 (6 Layer palette swatches)

// VFX Stack Tab (90..=119, 130..=136)
pub const NID_VFX_RESET: u32 = 90;
pub const NID_VFX_PRESET: u32 = 91;
pub const NID_VFX_TOGGLE_BASE: u32 = 92; // 92..=98 (7 VFX toggles)
pub const NID_VFX_DEC_BASE: u32 = 100;   // 100..=106 (7 VFX intensity -)
pub const NID_VFX_INC_BASE: u32 = 110;   // 110..=116 (7 VFX intensity +)
pub const NID_VFX_SLIDER_BASE: u32 = 130; // 130..=136 (7 VFX intensity sliders)

// Project Tab (120..=127)
pub const NID_REFRESH_FILES: u32 = 120;
pub const NID_FILE_LIST: u32 = 121;
pub const NID_FILE_ITEM_BASE: u32 = 122; // 122..=127 (6 file rows)

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL`.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<transform|vfx|project>",
        summary: "Switch active right inspector tab",
    },
    CommandSpec {
        verb: "play",
        args: "[on|off|toggle]",
        summary: "Play, pause, or toggle motion playback",
    },
    CommandSpec {
        verb: "frame",
        args: "<0..47|start|prev|next|end|+N|-N>",
        summary: "Seek or step timeline playhead frame",
    },
    CommandSpec {
        verb: "fps",
        args: "<8|12|24|next|+N|-N>",
        summary: "Set or cycle composition frame rate",
    },
    CommandSpec {
        verb: "comp.new",
        args: "",
        summary: "Create a new blank composition",
    },
    CommandSpec {
        verb: "comp.demo",
        args: "",
        summary: "Reload 4-layer Cosmic Showcase composition",
    },
    CommandSpec {
        verb: "layer.add",
        args: "<shape|ring|title|particle|orb>",
        summary: "Add a procedural motion-graphics layer",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<idx|name>",
        summary: "Select active layer by index or name",
    },
    CommandSpec {
        verb: "layer.dup",
        args: "",
        summary: "Duplicate active layer",
    },
    CommandSpec {
        verb: "layer.move",
        args: "<up|down>",
        summary: "Reorder active layer in stack",
    },
    CommandSpec {
        verb: "layer.mute",
        args: "[on|off|toggle]",
        summary: "Mute or unmute active layer",
    },
    CommandSpec {
        verb: "layer.solo",
        args: "[on|off|toggle]",
        summary: "Solo or unsolo active layer",
    },
    CommandSpec {
        verb: "layer.delete",
        args: "",
        summary: "Delete active layer",
    },
    CommandSpec {
        verb: "layer.blend",
        args: "<normal|add|screen|multiply|next>",
        summary: "Set or cycle active layer blend mode",
    },
    CommandSpec {
        verb: "layer.color",
        args: "<0..5>",
        summary: "Apply color palette preset to active layer",
    },
    CommandSpec {
        verb: "layer.text",
        args: "<TEXT>",
        summary: "Set title text on active layer",
    },
    CommandSpec {
        verb: "layer.vfx",
        args: "<bloom|chromatic|blur|wave> [on|off|toggle]",
        summary: "Toggle per-layer VFX pass",
    },
    CommandSpec {
        verb: "transform",
        args: "[x=N] [y=N] [scale=N] [rot=N] [opacity=N]",
        summary: "Set active layer transform channels at playhead",
    },
    CommandSpec {
        verb: "key.add",
        args: "",
        summary: "Insert or update keyframe at playhead",
    },
    CommandSpec {
        verb: "key.delete",
        args: "",
        summary: "Remove keyframe at playhead",
    },
    CommandSpec {
        verb: "easing",
        args: "<linear|ease_in_out|ease_out_bounce|next>",
        summary: "Set or cycle keyframe easing curve",
    },
    CommandSpec {
        verb: "vfx.toggle",
        args: "<bloom|chromatic|vignette|box_blur|scanlines|sine_warp|starfield> [on|off|toggle]",
        summary: "Enable or disable master VFX filter",
    },
    CommandSpec {
        verb: "vfx.intensity",
        args: "<FILTER> <+N|-N|=N|0..100>",
        summary: "Adjust master VFX filter intensity",
    },
    CommandSpec {
        verb: "vfx.preset",
        args: "<cyber|reset>",
        summary: "Apply Cyber CRT preset or reset all master VFX",
    },
    CommandSpec {
        verb: "timeline.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll timeline layer tracks",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last composition edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "filename",
        args: "<NAME>",
        summary: "Set project filename (.ecomp)",
    },
    CommandSpec {
        verb: "save",
        args: "[NAME]",
        summary: "Save composition to /home/<stem>.ecomp",
    },
    CommandSpec {
        verb: "load",
        args: "[NAME|PATH]",
        summary: "Load .ecomp composition from filesystem",
    },
    CommandSpec {
        verb: "export",
        args: "<gif|png|strip>",
        summary: "Export Animated GIF89a, PNG frame, or PNG strip",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Rescan /home studio files",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full composition status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for EffectStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("effectstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = state.comp.active();
    let xf = active.evaluate(state.comp.playhead);
    let n_layers = state.comp.layers.len();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    let ctl_summary = format!(
        "F{:02}/{} @ {}fps | {} layers | {} | VFX:{} | {}",
        state.comp.playhead + 1,
        state.comp.frames,
        state.comp.fps,
        n_layers,
        active.name,
        state.comp.vfx.enabled_count(),
        if state.playing { "PLAY" } else { "PAUSED" }
    );
    tree.app_control(l.app_control, "EffectStudio Control", &ctl_summary);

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
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | if state.playing { ST_SELECTED } else { 0 },
        l.btn_play,
        if state.playing { "Pause Playback" } else { "Play Animation" },
        if state.playing { "Playing" } else { "Paused" },
    );
    tree.button(NID_NEXT_FRAME, l.btn_next, "Next Frame", true, false);
    tree.push(
        NID_FPS,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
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
    tree.button(
        NID_LAYER_UP,
        l.btn_layer_up,
        "Move Layer Up",
        state.comp.active_layer + 1 < n_layers,
        false,
    );
    tree.button(
        NID_LAYER_DOWN,
        l.btn_layer_down,
        "Move Layer Down",
        state.comp.active_layer > 0,
        false,
    );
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
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE,
        l.btn_easing,
        "Keyframe Easing",
        state.comp.default_easing.label(),
    );

    // 3. Live Canvas Viewport (`Role::Canvas`) + Timeline Slider & ScrollArea Tracks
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
    tree.push(
        NID_VIEWPORT,
        Role::Canvas,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SET_VALUE
            | CAP_SCROLL
            | CAP_INVOKE
            | if state.focus == FocusArea::Canvas {
                ST_FOCUSED
            } else {
                0
            },
        l.viewport,
        "EffectStudio Viewport",
        &vp_val,
    );
    tree.push(
        NID_TIMELINE_RULER,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
        l.timeline_ruler,
        "Timeline Scrubber",
        &format!("Frame {}/{}", state.comp.playhead + 1, state.comp.frames),
    );
    let tracks_rect = Rect::from_xywh(12, 434, 604, 132);
    let tracks_val = format!("{} layers (scroll {})", n_layers, state.layer_scroll);
    tree.scrollarea(NID_TIMELINE_AREA, tracks_rect, "Timeline Layer Tracks", &tracks_val);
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
        if idx == state.comp.active_layer {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_LAYER_TRACK_BASE + slot as u32,
            NID_TIMELINE_AREA,
            Role::ListItem,
            st,
            l.timeline_rows[slot],
            &layer.name,
            &val,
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
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE,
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
            for (i, &(field, row_r, dec_r, inc_r)) in l.prop_rows.iter().enumerate() {
                let slider_r = Rect::new(row_r.left, row_r.top, dec_r.left - 4, row_r.bottom);
                tree.slider(
                    NID_PROP_SLIDER_BASE + i as u32,
                    slider_r,
                    field.label(),
                    &vals[i],
                    true,
                    false,
                );
                tree.push(
                    NID_PROP_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
                    dec_r,
                    &format!("{} -", field.label()),
                    &vals[i],
                );
                tree.push(
                    NID_PROP_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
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
            for (i, &rect) in l.color_swatches.iter().enumerate() {
                let selected = LAYER_PALETTE
                    .get(i)
                    .is_some_and(|&(c, _)| c == active.color);
                tree.button(
                    NID_COLOR_SWATCH_BASE + i as u32,
                    rect,
                    &format!("Layer Palette {}", i + 1),
                    true,
                    selected,
                );
            }
        }
        InspectorTab::VfxStack => {
            tree.button(NID_VFX_RESET, l.btn_vfx_reset, "Reset All VFX", true, false);
            tree.button(NID_VFX_PRESET, l.btn_vfx_preset, "Apply Cyber CRT Preset", true, false);
            for (i, &(kind, _, tog_r, dec_r, inc_r)) in l.vfx_rows.iter().enumerate() {
                let slot = state.comp.vfx.slot(kind);
                let val = format!("{}%", slot.intensity);
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_INVOKE;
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
                let slider_r = Rect::new(tog_r.right + 4, tog_r.top, dec_r.left - 4, tog_r.bottom);
                tree.slider(
                    NID_VFX_SLIDER_BASE + i as u32,
                    slider_r,
                    &format!("{} Intensity", kind.short_label()),
                    &val,
                    true,
                    false,
                );
                tree.push(
                    NID_VFX_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
                    dec_r,
                    &format!("{} -", kind.short_label()),
                    &val,
                );
                tree.push(
                    NID_VFX_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
                    inc_r,
                    &format!("{} +", kind.short_label()),
                    &val,
                );
            }
        }
        InspectorTab::Project => {
            tree.button(NID_REFRESH_FILES, l.btn_refresh_files, "Scan /home Files", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.scrollarea(NID_FILE_LIST, l.file_list_rect, "Home Studio Files", &fl_val);
            for slot in 0..FILES_VISIBLE {
                let idx = state.file_scroll + slot;
                let Some(entry) = state.home_files.get(idx) else {
                    break;
                };
                let val = format!("{} {} B", entry.badge, entry.size);
                tree.list_item_in(
                    NID_FILE_ITEM_BASE + slot as u32,
                    NID_FILE_LIST,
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

fn parse_bool_mode(arg: &str) -> Option<Option<bool>> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(None)
    } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
        Some(Some(true))
    } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
        Some(Some(false))
    } else {
        None
    }
}

fn parse_vfx_kind(s: &str) -> Option<VfxKind> {
    let t = s.trim();
    if verb_eq(t, "bloom") || verb_eq(t, "glow") {
        Some(VfxKind::Bloom)
    } else if verb_eq(t, "chromatic") || verb_eq(t, "chrom") || verb_eq(t, "chromab") {
        Some(VfxKind::Chromatic)
    } else if verb_eq(t, "vignette") || verb_eq(t, "vig") {
        Some(VfxKind::Vignette)
    } else if verb_eq(t, "box_blur") || verb_eq(t, "blur") || verb_eq(t, "boxblur") {
        Some(VfxKind::BoxBlur)
    } else if verb_eq(t, "scanlines") || verb_eq(t, "crt") || verb_eq(t, "scanline") {
        Some(VfxKind::Scanlines)
    } else if verb_eq(t, "sine_warp") || verb_eq(t, "warp") || verb_eq(t, "wave") || verb_eq(t, "sinewarp") {
        Some(VfxKind::SineWarp)
    } else if verb_eq(t, "starfield") || verb_eq(t, "stars") || verb_eq(t, "starfld") {
        Some(VfxKind::Starfield)
    } else {
        None
    }
}

fn parse_layer_vfx_kind(s: &str) -> Option<LayerVfxKind> {
    let t = s.trim();
    if verb_eq(t, "bloom") {
        Some(LayerVfxKind::Bloom)
    } else if verb_eq(t, "chromatic") || verb_eq(t, "chrom") {
        Some(LayerVfxKind::Chromatic)
    } else if verb_eq(t, "blur") {
        Some(LayerVfxKind::Blur)
    } else if verb_eq(t, "wave") || verb_eq(t, "warp") {
        Some(LayerVfxKind::Wave)
    } else {
        None
    }
}

fn handle_frame_adjust(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let last = state.comp.frames.saturating_sub(1) as i32;
    if verb_eq(s, "start") || verb_eq(s, "first") || verb_eq(s, "min") {
        state.seek(0);
    } else if verb_eq(s, "end") || verb_eq(s, "last") || verb_eq(s, "max") {
        state.seek(last as u16);
    } else if verb_eq(s, "prev") || verb_eq(s, "left") {
        state.step_frame(-1);
    } else if verb_eq(s, "next") || verb_eq(s, "right") {
        state.step_frame(1);
    } else if let Some(next) = parse_adjust_delta(s, state.comp.playhead as i32, 1, 0, last) {
        state.seek(next.max(0) as u16);
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Scrubbed to F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
    SemanticOutcome::Ok
}

fn handle_fps_adjust(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "next") {
        let fps = state.comp.cycle_fps();
        state.status = format!("Timeline frame rate set to {} FPS", fps);
        return SemanticOutcome::Ok;
    }
    let clean = s
        .strip_suffix("fps")
        .or_else(|| s.strip_suffix("FPS"))
        .unwrap_or(s)
        .trim();
    let Some(next) = parse_adjust_delta(clean, state.comp.fps as i32, 4, 8, 24) else {
        return SemanticOutcome::Unsupported;
    };
    // Snap to closest supported VALID_FPS (8, 12, 24)
    let chosen = *VALID_FPS
        .iter()
        .min_by_key(|&&v| ((v as i32) - next).abs())
        .unwrap_or(&12);
    state.comp.fps = chosen;
    state.status = format!("Timeline frame rate set to {} FPS", chosen);
    SemanticOutcome::Ok
}

fn handle_prop_adjust(state: &mut AppState, field: PropField, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let clean = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix('%'))
        .or_else(|| s.strip_suffix("deg"))
        .unwrap_or(s)
        .trim();
    let cur = state.comp.active().evaluate(state.comp.playhead);
    let (cur_v, step, lo, hi) = match field {
        PropField::PosX => (cur.pos_x as i32, 8, -160, 160),
        PropField::PosY => (cur.pos_y as i32, 8, -120, 120),
        PropField::Scale => (cur.scale as i32, 10, 20, 250),
        PropField::Rotation => (cur.rotation as i32, 15, -720, 720),
        PropField::Opacity => (cur.opacity as i32, 10, 0, 100),
    };
    let Some(next) = parse_adjust_delta(clean, cur_v, step, lo, hi) else {
        return SemanticOutcome::Unsupported;
    };
    let delta = (next - cur_v) as i16;
    match field {
        PropField::PosX => state.comp.nudge_property(delta, 0, 0, 0, 0, true),
        PropField::PosY => state.comp.nudge_property(0, delta, 0, 0, 0, true),
        PropField::Scale => state.comp.nudge_property(0, 0, delta, 0, 0, true),
        PropField::Rotation => state.comp.nudge_property(0, 0, 0, delta, 0, true),
        PropField::Opacity => state.comp.nudge_property(0, 0, 0, 0, delta, true),
    }
    state.re_render();
    state.status = format!("{} -> {}", field.label(), next);
    SemanticOutcome::Ok
}

fn handle_vfx_intensity_adjust(state: &mut AppState, kind: VfxKind, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = state.comp.vfx.slot(kind).intensity as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 10, 0, 100) else {
        return SemanticOutcome::Unsupported;
    };
    state.comp.push_undo();
    let slot = state.comp.vfx.slot_mut(kind);
    slot.intensity = next.clamp(0, 100) as u8;
    if slot.intensity > 0 {
        slot.enabled = true;
    }
    let inten = slot.intensity;
    state.re_render();
    state.status = format!("VFX {} intensity -> {}%", kind.label(), inten);
    SemanticOutcome::Ok
}

fn handle_timeline_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.comp.layers.len().saturating_sub(TIMELINE_VISIBLE);
    if verb_eq(s, "up") {
        state.layer_scroll = state.layer_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.layer_scroll = (state.layer_scroll + 1).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.layer_scroll = state.layer_scroll.saturating_sub(TIMELINE_VISIBLE);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.layer_scroll = (state.layer_scroll + TIMELINE_VISIBLE).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.layer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.layer_scroll = max_s;
    } else if let Some(next) =
        parse_adjust_delta(s, state.layer_scroll as i32, 1, 0, max_s as i32)
    {
        state.layer_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Timeline layer scroll {}/{}", state.layer_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_file_list_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
    if verb_eq(s, "up") {
        state.file_scroll = state.file_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.file_scroll = (state.file_scroll + 1).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.file_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.file_scroll = max_s;
    } else if let Some(next) =
        parse_adjust_delta(s, state.file_scroll as i32, 1, 0, max_s as i32)
    {
        state.file_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command on `NID_APP_CTL`.
pub fn execute_command(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "tab") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "transform") || verb_eq(tok, "xf") {
            state.inspector_tab = InspectorTab::Transform;
        } else if verb_eq(tok, "vfx") || verb_eq(tok, "vfx_stack") {
            state.inspector_tab = InspectorTab::VfxStack;
        } else if verb_eq(tok, "project") || verb_eq(tok, "files") {
            state.inspector_tab = InspectorTab::Project;
            state.refresh_home_files(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.tab", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "play") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => state.toggle_play(),
            Some(v) => {
                state.playing = v;
                state.status = if v {
                    format!("Playing @ {} FPS", state.comp.fps)
                } else {
                    format!("Paused at F{:02}/{}", state.comp.playhead + 1, state.comp.frames)
                };
            }
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.play",
            "transport",
            if state.playing { "playing" } else { "paused" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "frame") {
        let res = handle_frame_adjust(state, args);
        if res == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.frame",
                "playhead",
                &format!("F{:02}", state.comp.playhead + 1),
            );
        }
        return res;
    }

    if verb_eq(verb, "fps") {
        let res = handle_fps_adjust(state, args);
        if res == SemanticOutcome::Ok {
            state.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "cmd.fps", "transport", &format!("{}fps", state.comp.fps));
        }
        return res;
    }

    if verb_eq(verb, "comp.new") {
        state.new_blank_comp();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.comp", "new", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "comp.demo") {
        state.reset_showcase();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.comp", "demo", "cosmic_showcase");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.add") {
        let (tok, _) = parse_command_line(args);
        let Some(kind) = LayerKind::from_key_name(&tok.to_ascii_lowercase()) else {
            return SemanticOutcome::Unsupported;
        };
        if !state.comp.add_layer(kind) {
            state.sem_log.log_error(ts, NID_APP_CTL, "cmd.layer.add", tok, "max layers reached");
            return SemanticOutcome::Unsupported;
        }
        state.ensure_active_layer_visible();
        state.re_render();
        state.status = format!("Added layer '{}'", state.comp.active().name);
        state.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.layer.add", &state.comp.active().name.clone(), "added");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.select") {
        let t = args.trim();
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(i) = t.parse::<usize>() {
            (i < state.comp.layers.len()).then_some(i)
        } else {
            state
                .comp
                .layers
                .iter()
                .position(|ly| ly.name.eq_ignore_ascii_case(t) || ly.name.to_ascii_lowercase().contains(&t.to_ascii_lowercase()))
        };
        let Some(idx) = idx else {
            return SemanticOutcome::Unsupported;
        };
        state.select_layer(idx);
        state.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.layer.sel", &state.comp.active().name.clone(), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.dup") {
        if !state.comp.duplicate_active_layer() {
            return SemanticOutcome::Unsupported;
        }
        state.ensure_active_layer_visible();
        state.re_render();
        state.status = format!("Duplicated layer '{}'", state.comp.active().name);
        state.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.layer.dup", &state.comp.active().name.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.move") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "up") {
            state.comp.move_layer_up();
        } else if verb_eq(tok, "down") {
            state.comp.move_layer_down();
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.ensure_active_layer_visible();
        state.re_render();
        state.status = format!("Moved layer {tok}");
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.move", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.mute") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        let muted = match mode {
            None => state.comp.toggle_mute_active(),
            Some(v) => {
                if state.comp.active().muted != v {
                    state.comp.toggle_mute_active()
                } else {
                    v
                }
            }
        };
        state.re_render();
        state.status = format!("Layer '{}' {}", state.comp.active().name, if muted { "muted" } else { "unmuted" });
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.mute", &state.comp.active().name.clone(), if muted { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.solo") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        let solo = match mode {
            None => state.comp.toggle_solo_active(),
            Some(v) => {
                if state.comp.active().solo != v {
                    state.comp.toggle_solo_active()
                } else {
                    v
                }
            }
        };
        state.re_render();
        state.status = format!("Layer '{}' solo {}", state.comp.active().name, if solo { "ON" } else { "OFF" });
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.solo", &state.comp.active().name.clone(), if solo { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.delete") {
        if state.comp.delete_active_layer() {
            state.ensure_active_layer_visible();
            state.re_render();
            state.status = String::from("Deleted layer");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.del", "stack", &format!("{} left", state.comp.layers.len()));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "layer.blend") {
        let (tok, _) = parse_command_line(args);
        let mode = if tok.is_empty() || verb_eq(tok, "next") {
            state.comp.cycle_blend_active()
        } else if let Some(m) = BlendMode::from_key_name(&tok.to_ascii_lowercase()) {
            state.comp.push_undo();
            state.comp.active_mut().blend_mode = m;
            m
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.re_render();
        state.status = format!("Blend mode -> {}", mode.label());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.blend", mode.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.color") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= LAYER_PALETTE.len() {
            return SemanticOutcome::Unsupported;
        }
        state.set_layer_palette(idx);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.color", &format!("#{idx}"), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.text") || verb_eq(verb, "title") {
        let t = args.trim().trim_matches('"');
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.comp.push_undo();
        state.comp.active_mut().text = String::from(t);
        state.re_render();
        state.status = format!("Updated layer text to '{t}'");
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.text", &state.comp.active().name.clone(), t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.vfx") {
        let (kind_tok, rest) = parse_command_line(args);
        let Some(lv) = parse_layer_vfx_kind(kind_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(mode) = parse_bool_mode(rest) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = match lv {
            LayerVfxKind::Bloom => state.comp.active().vfx.bloom,
            LayerVfxKind::Chromatic => state.comp.active().vfx.chromatic,
            LayerVfxKind::Blur => state.comp.active().vfx.blur,
            LayerVfxKind::Wave => state.comp.active().vfx.wave,
        };
        let want = mode.unwrap_or(!cur);
        if want != cur {
            state.toggle_layer_vfx(lv);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.vfx", lv.label(), if want { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "transform") {
        let x_arg = parse_kv_arg(args, "x");
        let y_arg = parse_kv_arg(args, "y");
        let s_arg = parse_kv_arg(args, "scale");
        let r_arg = parse_kv_arg(args, "rot").or_else(|| parse_kv_arg(args, "rotation"));
        let o_arg = parse_kv_arg(args, "opacity").or_else(|| parse_kv_arg(args, "opac"));
        if x_arg.is_none() && y_arg.is_none() && s_arg.is_none() && r_arg.is_none() && o_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let cur = state.comp.active().evaluate(state.comp.playhead);
        let dx = match x_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n - cur.pos_x,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match y_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n - cur.pos_y,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let ds = match s_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n - cur.scale,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dr = match r_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n - cur.rotation,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dop = match o_arg {
            Some(v) => match v.parse::<i16>() {
                Ok(n) => n - cur.opacity as i16,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        state.comp.nudge_property(dx, dy, ds, dr, dop, true);
        state.re_render();
        let xf = state.comp.active().evaluate(state.comp.playhead);
        state.status = format!(
            "{} @ F{:02}: X={} Y={} S={}% R={} O={}%",
            state.comp.active().name,
            state.comp.playhead + 1,
            xf.pos_x,
            xf.pos_y,
            xf.scale,
            xf.rotation,
            xf.opacity
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.transform", &state.comp.active().name.clone(), &state.status.clone());
        return SemanticOutcome::Ok;
    }

    // Legacy direct canvas command verbs (`pos`, `scale`, `rot`, `opacity`)
    if matches!(verb.to_ascii_lowercase().as_str(), "pos" | "scale" | "rot" | "opacity") {
        if state.execute_canvas_command(raw) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.canvas", verb, &state.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "key.add") {
        state.comp.set_keyframe_at_playhead();
        state.re_render();
        state.status = format!("Set keyframe at F{:02}", state.comp.playhead + 1);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.key.add", &format!("F{:02}", state.comp.playhead + 1), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "key.delete") {
        if state.comp.remove_keyframe_at_playhead() {
            state.re_render();
            state.status = format!("Removed keyframe at F{:02}", state.comp.playhead + 1);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.key.del", &format!("F{:02}", state.comp.playhead + 1), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "easing") {
        let (tok, _) = parse_command_line(args);
        let e = if tok.is_empty() || verb_eq(tok, "next") {
            state.comp.cycle_easing()
        } else if let Some(parsed) = Easing::from_key_name(tok) {
            state.comp.push_undo();
            state.comp.default_easing = parsed;
            for kf in &mut state.comp.active_mut().keyframes {
                kf.easing = parsed;
            }
            parsed
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.re_render();
        state.status = format!("Easing set to {}", e.label());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.easing", e.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "vfx.toggle") {
        let (kind_tok, rest) = parse_command_line(args);
        let Some(kind) = parse_vfx_kind(kind_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(mode) = parse_bool_mode(rest) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = state.comp.vfx.slot(kind).enabled;
        let want = mode.unwrap_or(!cur);
        if want != cur {
            state.toggle_vfx(kind);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.vfx.toggle", kind.key_name(), if want { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "vfx.intensity") {
        let (kind_tok, rest) = parse_command_line(args);
        let Some(kind) = parse_vfx_kind(kind_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let res = handle_vfx_intensity_adjust(state, kind, rest);
        if res == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.vfx.int",
                kind.key_name(),
                &format!("{}%", state.comp.vfx.slot(kind).intensity),
            );
        }
        return res;
    }

    if verb_eq(verb, "vfx.preset") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "cyber") || verb_eq(tok, "crt") {
            state.apply_vfx_preset();
        } else if verb_eq(tok, "reset") || verb_eq(tok, "off") {
            state.reset_vfx();
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.vfx.preset", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "timeline.scroll") {
        let res = handle_timeline_scroll(state, args);
        if res == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.timeline",
                "scroll",
                &format!("offset={}", state.layer_scroll),
            );
        }
        return res;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.undo", "history", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.redo", "history", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filename") {
        let t = args.trim();
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_filename(t);
        state.status = format!("Filename set to {}", state.filename);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.filename", &state.filename.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let t = args.trim();
        if !t.is_empty() {
            state.set_filename(t);
        }
        if let Err(e) = state.save_ecomp(fs) {
            state.status = format!("Save failed: {e}");
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.save", &state.filename.clone(), &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let t = args.trim();
        let res = if t.starts_with('/') {
            state.load_ecomp_path(t, fs)
        } else {
            if !t.is_empty() {
                state.set_filename(t);
            }
            state.load_current_ecomp(fs).map(|_| ())
        };
        if let Err(e) = res {
            state.status = format!("Load failed: {e}");
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.load", &state.filename.clone(), &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (fmt, _) = parse_command_line(args);
        let res = if verb_eq(fmt, "gif") {
            state.export_gif(fs)
        } else if verb_eq(fmt, "png") || verb_eq(fmt, "frame") {
            state.export_png(fs)
        } else if verb_eq(fmt, "strip") || verb_eq(fmt, "spritesheet") {
            state.export_strip(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            state.status = format!("Export {fmt} failed: {e}");
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.export", fmt, &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.refresh") {
        state.refresh_home_files(fs);
        state.status = format!("Scanned /home ({} studio files)", state.home_files.len());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.files", "refresh", &format!("{} files", state.home_files.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: tab play frame fps comp.* layer.* transform key.* easing vfx.* timeline.scroll undo/redo save load export",
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.help", "effectstudio", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.schema",
            "effectstudio",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let active = state.comp.active();
        let xf = active.evaluate(state.comp.playhead);
        state.status = format!(
            "F{:02}/{} @ {}fps | {} layers | '{}' ({} X={} Y={} S={}% R={} O={}%) | VFX:{}",
            state.comp.playhead + 1,
            state.comp.frames,
            state.comp.fps,
            state.comp.layers.len(),
            active.name,
            active.blend_mode.short_label(),
            xf.pos_x,
            xf.pos_y,
            xf.scale,
            xf.rotation,
            xf.opacity,
            state.comp.vfx.enabled_count()
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.status", "effectstudio", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch all 8 `SemanticAction` variants cleanly against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW => match action {
            SemanticAction::Invoke => {
                state.new_blank_comp();
                SemanticOutcome::Ok
            }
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
            SemanticAction::Invoke => {
                state.reset_showcase();
                SemanticOutcome::Ok
            }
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
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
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
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_fps_adjust(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
            SemanticAction::SetValue(val) => {
                if let Some(parsed) = Easing::from_key_name(val.trim()) {
                    state.comp.push_undo();
                    state.comp.default_easing = parsed;
                    for kf in &mut state.comp.active_mut().keyframes {
                        kf.easing = parsed;
                    }
                    state.re_render();
                    state.status = format!("Easing set to {}", parsed.label());
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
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
            SemanticAction::Command(cmd) => {
                state.focus = FocusArea::Canvas;
                if state.execute_canvas_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_command(state, l, fs, cmd)
                }
            }
            SemanticAction::Scroll(arg) => handle_frame_adjust(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_RULER => match action {
            SemanticAction::Invoke => {
                state.step_frame(4);
                state.status = format!("Scrubbed to F{:02}/{}", state.comp.playhead + 1, state.comp.frames);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_frame_adjust(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_AREA => match action {
            SemanticAction::Scroll(arg) => handle_timeline_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_TRACK_BASE..NID_LAYER_TRACK_BASE + TIMELINE_VISIBLE as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_timeline_scroll(state, arg);
            }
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
            SemanticAction::SetValue(val) => {
                if let Some(m) = BlendMode::from_key_name(&val.trim().to_ascii_lowercase()) {
                    state.comp.push_undo();
                    state.comp.active_mut().blend_mode = m;
                    state.re_render();
                    state.status = format!("Blend mode -> {}", m.label());
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_PROP_SLIDER_BASE..NID_PROP_SLIDER_BASE + 5).contains(&id) =>
        {
            let field = PropField::ALL[(id - NID_PROP_SLIDER_BASE) as usize];
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    handle_prop_adjust(state, field, arg)
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_PROP_DEC_BASE..NID_PROP_DEC_BASE + 5).contains(&id) =>
        {
            let field = PropField::ALL[(id - NID_PROP_DEC_BASE) as usize];
            match action {
                SemanticAction::Invoke => {
                    state.step_property(field, -1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_prop_adjust(state, field, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_PROP_INC_BASE..NID_PROP_INC_BASE + 5).contains(&id) =>
        {
            let field = PropField::ALL[(id - NID_PROP_INC_BASE) as usize];
            match action {
                SemanticAction::Invoke => {
                    state.step_property(field, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_prop_adjust(state, field, arg),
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
        id if state.inspector_tab == InspectorTab::Transform
            && (NID_COLOR_SWATCH_BASE..NID_COLOR_SWATCH_BASE + LAYER_PALETTE.len() as u32)
                .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_layer_palette((id - NID_COLOR_SWATCH_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_VFX_RESET if state.inspector_tab == InspectorTab::VfxStack => match action {
            SemanticAction::Invoke => {
                state.reset_vfx();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VFX_PRESET if state.inspector_tab == InspectorTab::VfxStack => match action {
            SemanticAction::Invoke => {
                state.apply_vfx_preset();
                SemanticOutcome::Ok
            }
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
            && (NID_VFX_SLIDER_BASE..NID_VFX_SLIDER_BASE + 7).contains(&id) =>
        {
            let kind = VfxKind::ALL[(id - NID_VFX_SLIDER_BASE) as usize];
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    handle_vfx_intensity_adjust(state, kind, arg)
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::VfxStack
            && (NID_VFX_DEC_BASE..NID_VFX_DEC_BASE + 7).contains(&id) =>
        {
            let kind = VfxKind::ALL[(id - NID_VFX_DEC_BASE) as usize];
            match action {
                SemanticAction::Invoke => {
                    state.step_vfx_intensity(kind, -10);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_vfx_intensity_adjust(state, kind, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::VfxStack
            && (NID_VFX_INC_BASE..NID_VFX_INC_BASE + 7).contains(&id) =>
        {
            let kind = VfxKind::ALL[(id - NID_VFX_INC_BASE) as usize];
            match action {
                SemanticAction::Invoke => {
                    state.step_vfx_intensity(kind, 10);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_vfx_intensity_adjust(state, kind, arg),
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
        NID_FILE_LIST if state.inspector_tab == InspectorTab::Project => match action {
            SemanticAction::Scroll(arg) => handle_file_list_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Project
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return handle_file_list_scroll(state, arg);
            }
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx).cloned() else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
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
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
