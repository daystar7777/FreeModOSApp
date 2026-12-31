//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for PhotoStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes, unique non-zero IDs (`NID_APP_CTL = 1` reserved),
//! in-bounds rectangles, explicit `CAP_*` bits, `Role::Canvas`/`Slider`/`ScrollArea` with
//! `parent_id` links, and complete zero-coordinate control over layers, blend modes, masks,
//! filters, adjustments, selections, canvas primitives, filename, and `.psd`/`.png`/`.bmp`/`.pdf` I/O.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;
use studio_io::FsBackend;

use crate::canvas::{unpack_argb, BlendMode, FilterKind, Tool, MAX_LAYERS};
use crate::engine::{
    AdjField, AppState, FocusArea, InspectorTab, Layout, FILES_VISIBLE, LAYERS_VISIBLE,
    SWATCH_COLORS,
};

// ============================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` is reserved)
// ============================================================================

// Toolbar Row 1 (10..=21)
pub const NID_NEW: u32 = 10;
pub const NID_OPEN: u32 = 11;
pub const NID_SAVE_PSD: u32 = 12;
pub const NID_EXP_PNG: u32 = 13;
pub const NID_EXP_PDF: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_ZOOM_OUT: u32 = 17;
pub const NID_ZOOM_FIT: u32 = 18;
pub const NID_ZOOM_IN: u32 = 19;
pub const NID_CROP: u32 = 20;
pub const NID_CLEAR_SEL: u32 = 21;

// Filter Strip Row 2 (30..=43)
pub const NID_FILTER_BASE: u32 = 30; // 30..=41 (12 filters)
pub const NID_FLATTEN: u32 = 42;
pub const NID_DEMO: u32 = 43;

// Left Tool Palette (50..=64)
pub const NID_TOOL_BASE: u32 = 50; // 50..=58 (9 tools)
pub const NID_SHAPE_FILL: u32 = 59;
pub const NID_BRUSH_MINUS: u32 = 60;
pub const NID_BRUSH_PLUS: u32 = 61;
pub const NID_HARDNESS: u32 = 62;
pub const NID_SWAP_COLORS: u32 = 63;
pub const NID_BRUSH_SLIDER: u32 = 64;

// Canvas (70)
pub const NID_CANVAS: u32 = 70;

// Right Inspector Tabs & Persistent Filename (80..=82)
pub const NID_TAB_LAYERS: u32 = 80;
pub const NID_TAB_ADJUST: u32 = 81;
pub const NID_FILENAME: u32 = 82;

// Layers Tab Controls (90..=119)
pub const NID_BLEND_MODE: u32 = 90;
pub const NID_OPACITY_MINUS: u32 = 91;
pub const NID_OPACITY_PLUS: u32 = 92;
pub const NID_MASK_TOGGLE: u32 = 93;
pub const NID_MASK_CLEAR: u32 = 94;
pub const NID_LOCK_TOGGLE: u32 = 95;
pub const NID_LAYER_LIST: u32 = 96;
pub const NID_OPACITY_SLIDER: u32 = 97;
pub const NID_LAYER_ITEM_BASE: u32 = 100; // 100..=105 (6 visible rows)
pub const NID_LAYER_ADD: u32 = 110;
pub const NID_LAYER_DUP: u32 = 111;
pub const NID_LAYER_MERGE: u32 = 112;
pub const NID_LAYER_UP: u32 = 113;
pub const NID_LAYER_DOWN: u32 = 114;
pub const NID_LAYER_DEL: u32 = 115;

// Adjust & Files Tab Controls (120..=149)
pub const NID_ADJ_RESET: u32 = 120;
pub const NID_ADJ_DEC_BASE: u32 = 121; // 121..=125
pub const NID_ADJ_INC_BASE: u32 = 126; // 126..=130
pub const NID_REFRESH_FILES: u32 = 131;
pub const NID_EXP_BMP: u32 = 132;
pub const NID_FILE_LIST: u32 = 133;
pub const NID_ADJ_SLIDER_BASE: u32 = 134; // 134..=138 (5 adjustment sliders)
pub const NID_FILE_ITEM_BASE: u32 = 140; // 140..=146

// Status Bar (160)
pub const NID_STATUS: u32 = 160;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "doc.new",
        args: "[w=<N> h=<N>]",
        summary: "Create blank raster canvas",
    },
    CommandSpec {
        verb: "doc.demo",
        args: "",
        summary: "Load 4-layer showcase artwork",
    },
    CommandSpec {
        verb: "doc.resize",
        args: "w=<N> h=<N>",
        summary: "Resize canvas dimensions",
    },
    CommandSpec {
        verb: "doc.flatten",
        args: "",
        summary: "Flatten all visible layers",
    },
    CommandSpec {
        verb: "tool",
        args: "<brush|eraser|fill|eyedropper|rect|ellipse|line|select|move>",
        summary: "Select active drawing tool",
    },
    CommandSpec {
        verb: "brush",
        args: "[size=<1..32>] [hard=<on|off>] [fill=<on|off>]",
        summary: "Configure brush and shape options",
    },
    CommandSpec {
        verb: "color",
        args: "<#RRGGBB|swap|swatch <0..11>>",
        summary: "Set foreground color or swap FG/BG",
    },
    CommandSpec {
        verb: "paint",
        args: "<brush|eraser|line|rect|ellipse|fill> <coords>",
        summary: "Paint raster primitive on active layer",
    },
    CommandSpec {
        verb: "select",
        args: "<x,y,w,h|clear|crop>",
        summary: "Create selection, clear, or crop",
    },
    CommandSpec {
        verb: "filter",
        args: "<blur3|blur5|sharpen|emboss|edge|gray|sepia|invert|levels|fliph|flipv|rot90>",
        summary: "Apply filter or geometry transform",
    },
    CommandSpec {
        verb: "layer.add",
        args: "[name=<TEXT>]",
        summary: "Add new transparent layer",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<idx|name>",
        summary: "Select active layer by index or name",
    },
    CommandSpec {
        verb: "layer.ops",
        args: "<dup|del|merge|up|down>",
        summary: "Duplicate, delete, merge, or reorder layer",
    },
    CommandSpec {
        verb: "layer.move",
        args: "dx=<N> dy=<N>",
        summary: "Offset active layer pixels",
    },
    CommandSpec {
        verb: "layer.visible",
        args: "<on|off|toggle> [idx]",
        summary: "Set or toggle layer visibility",
    },
    CommandSpec {
        verb: "layer.lock",
        args: "<on|off|toggle>",
        summary: "Set or toggle active layer lock",
    },
    CommandSpec {
        verb: "layer.blend",
        args: "<normal|multiply|screen|overlay|softlight|difference|darken|lighten|next>",
        summary: "Set active layer blend mode",
    },
    CommandSpec {
        verb: "layer.opacity",
        args: "<+N|-N|=N|0..100>",
        summary: "Adjust active layer opacity (%)",
    },
    CommandSpec {
        verb: "layer.mask",
        args: "<toggle|clear>",
        summary: "Add/edit or clear active layer mask",
    },
    CommandSpec {
        verb: "adjust",
        args: "<brightness|contrast|saturation|hue|gamma|reset> [val]",
        summary: "Adjust active layer tone or reset",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|in|out|fit>",
        summary: "Adjust or fit viewport zoom",
    },
    CommandSpec {
        verb: "tab",
        args: "<layers|adjust>",
        summary: "Switch right inspector tab",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "filename",
        args: "<NAME>",
        summary: "Set active PSD/image filename",
    },
    CommandSpec {
        verb: "file.open",
        args: "<PATH|refresh>",
        summary: "Open image/PSD or refresh /home",
    },
    CommandSpec {
        verb: "export",
        args: "<psd|png|bmp|pdf>",
        summary: "Save PSD or export PNG/BMP/PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full studio status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for PhotoStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("photostudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete, deterministic OS-native Semantic Control v3 tree (<= 96 nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let zoom = state.effective_zoom_pct(l.canvas);
    let active = state.doc.active();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {}x{} | {}L | '{}' ({} {}%) | {} | {}%",
        state.filename,
        state.doc.width,
        state.doc.height,
        state.doc.layers.len(),
        active.name,
        active.blend_mode.short_label(),
        active.opacity,
        state.tool.label(),
        zoom
    );
    tree.app_control(l.app_ctl, "PhotoStudio Pro Control", &ctl_summary);

    // 1. Top Toolbar Row 1
    tree.button(NID_NEW, l.btn_new, "New Canvas", true, false);
    tree.button(NID_OPEN, l.btn_open, "Open /home", true, false);
    tree.button(NID_SAVE_PSD, l.btn_save_psd, "Save PSD", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export PDF", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.doc.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.doc.redo_len() > 0, false);
    tree.button(NID_ZOOM_OUT, l.btn_zoom_out, "Zoom Out", zoom > 25, false);
    let zoom_val = format!("{}%", zoom);
    let mut zoom_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE;
    if state.zoom_fit {
        zoom_st |= ST_SELECTED;
    }
    tree.push(
        NID_ZOOM_FIT,
        Role::Slider,
        zoom_st,
        l.btn_zoom_fit,
        "Zoom Level",
        &zoom_val,
    );
    tree.button(NID_ZOOM_IN, l.btn_zoom_in, "Zoom In", zoom < 400, false);
    tree.button(NID_CROP, l.btn_crop, "Crop to Selection", state.doc.selection.is_some(), false);
    tree.button(NID_CLEAR_SEL, l.btn_clear_sel, "Clear Selection", state.doc.selection.is_some(), false);

    // 2. Filter Quick Strip Row 2
    for (i, &(kind, rect)) in l.filter_btns.iter().enumerate() {
        tree.button(NID_FILTER_BASE + i as u32, rect, kind.label(), true, false);
    }
    tree.button(NID_FLATTEN, l.btn_flatten, "Flatten Layers", state.doc.layers.len() > 1, false);
    tree.button(NID_DEMO, l.btn_demo, "Load Showcase Artwork", true, false);

    // 3. Left Tool Palette
    for (i, &(tool, rect)) in l.tool_btns.iter().enumerate() {
        tree.button(NID_TOOL_BASE + i as u32, rect, tool.label(), true, state.tool == tool);
    }
    tree.checkbox(NID_SHAPE_FILL, l.btn_shape_fill, "Shape Filled", state.shape_filled, true);
    tree.button(NID_BRUSH_MINUS, l.btn_brush_minus, "Brush Size -", state.brush_size > 1, false);
    tree.button(NID_BRUSH_PLUS, l.btn_brush_plus, "Brush Size +", state.brush_size < 32, false);
    let brush_val = format!("{}px", state.brush_size);
    tree.slider(
        NID_BRUSH_SLIDER,
        Rect::from_xywh(92, 300, 27, 22),
        "Brush Size",
        &brush_val,
        true,
        false,
    );
    tree.checkbox(NID_HARDNESS, l.btn_hardness, "Hard Brush", state.brush_hard, true);
    {
        let (r, g, b, _) = unpack_argb(state.fg_color);
        let val = format!("#{:02X}{:02X}{:02X}", r, g, b);
        tree.push(
            NID_SWAP_COLORS,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_swap_colors,
            "Swap FG/BG Color",
            &val,
        );
    }

    // 4. Center Active Raster Canvas (`Role::Canvas`)
    {
        let mask_tag = if state.doc.editing_mask { " [MASK]" } else { "" };
        let val = format!(
            "{}x{} | {} layers | Active: '{}' ({} {}%){} | Tool: {} | Zoom {}%",
            state.doc.width,
            state.doc.height,
            state.doc.layers.len(),
            active.name,
            active.blend_mode.label(),
            active.opacity,
            mask_tag,
            state.tool.label(),
            zoom
        );
        let mut canvas_st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL;
        if state.focus == FocusArea::Canvas {
            canvas_st |= ST_FOCUSED;
        }
        tree.push(
            NID_CANVAS,
            Role::Canvas,
            canvas_st,
            l.canvas,
            "PhotoStudio Canvas",
            &val,
        );
    }

    // 5. Right Inspector Tabs & Always-Visible Filename Textbox
    tree.tab(
        NID_TAB_LAYERS,
        l.tab_layers,
        "Layers",
        state.inspector_tab == InspectorTab::Layers,
        false,
    );
    tree.tab(
        NID_TAB_ADJUST,
        l.tab_adjust,
        "Adjust & Files",
        state.inspector_tab == InspectorTab::AdjustFiles,
        false,
    );
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Filename",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 6. Active Inspector Tab Controls
    match state.inspector_tab {
        InspectorTab::Layers => {
            tree.push(
                NID_BLEND_MODE,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT,
                l.btn_blend,
                "Blend Mode",
                active.blend_mode.label(),
            );
            let op_val = format!("{}%", active.opacity);
            tree.slider(
                NID_OPACITY_SLIDER,
                Rect::from_xywh(662, 170, 138, 24),
                "Layer Opacity",
                &op_val,
                true,
                false,
            );
            tree.button(NID_OPACITY_MINUS, l.btn_opacity_minus, "Opacity -", active.opacity > 0, false);
            tree.button(NID_OPACITY_PLUS, l.btn_opacity_plus, "Opacity +", active.opacity < 100, false);
            let mask_lbl = if active.mask.is_none() {
                "Add Mask"
            } else if state.doc.editing_mask {
                "Editing Mask"
            } else {
                "Edit Mask"
            };
            tree.button(NID_MASK_TOGGLE, l.btn_mask_toggle, mask_lbl, true, state.doc.editing_mask);
            tree.button(
                NID_MASK_CLEAR,
                l.btn_mask_clear,
                "Clear Mask",
                active.mask.is_some(),
                false,
            );
            tree.checkbox(NID_LOCK_TOGGLE, l.btn_lock, "Lock Layer", active.locked, true);

            let list_val = format!("{}/{} layers", state.doc.active_layer + 1, state.doc.layers.len());
            tree.scrollarea(NID_LAYER_LIST, l.layer_list_rect, "Layer Stack", &list_val);

            for slot in 0..LAYERS_VISIBLE {
                let Some(idx) = state.layer_index_for_slot(slot) else {
                    break;
                };
                let layer = &state.doc.layers[idx];
                let val = format!(
                    "{} {}% {}{}",
                    layer.blend_mode.short_label(),
                    layer.opacity,
                    if layer.visible { "Visible" } else { "Hidden" },
                    if layer.mask.is_some() { " [Mask]" } else { "" }
                );
                let mut st =
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
                if idx == state.doc.active_layer {
                    st |= ST_SELECTED;
                }
                tree.push_child(
                    NID_LAYER_ITEM_BASE + slot as u32,
                    NID_LAYER_LIST,
                    Role::ListItem,
                    st,
                    l.layer_rows[slot],
                    &layer.name,
                    &val,
                );
            }

            let n = state.doc.layers.len();
            tree.button(NID_LAYER_ADD, l.btn_layer_add, "Add Layer", n < MAX_LAYERS, false);
            tree.button(NID_LAYER_DUP, l.btn_layer_dup, "Duplicate Layer", n < MAX_LAYERS, false);
            tree.button(NID_LAYER_MERGE, l.btn_layer_merge, "Merge Down", state.doc.active_layer > 0, false);
            tree.button(NID_LAYER_UP, l.btn_layer_up, "Move Layer Up", state.doc.active_layer + 1 < n, false);
            tree.button(NID_LAYER_DOWN, l.btn_layer_down, "Move Layer Down", state.doc.active_layer > 0, false);
            tree.button(NID_LAYER_DEL, l.btn_layer_del, "Delete Layer", n > 1, false);
        }
        InspectorTab::AdjustFiles => {
            let adj = active.adjustments;
            tree.button(NID_ADJ_RESET, l.btn_adj_reset, "Reset Adjustments", !adj.is_identity(), false);
            let adj_meta = [
                ("Brightness", format!("{:+}", adj.brightness)),
                ("Contrast", format!("{:+}", adj.contrast)),
                ("Saturation", format!("{:+}", adj.saturation)),
                ("Hue", format!("{:+} deg", adj.hue_shift)),
                ("Gamma", format!("{}.{:02}", adj.gamma_pct / 100, adj.gamma_pct % 100)),
            ];
            for (i, &(_, row_r, minus_r, plus_r)) in l.adj_rows.iter().enumerate() {
                let (name, ref val) = adj_meta[i];
                let slider_r = Rect::from_xywh(row_r.left, row_r.top, 140, row_r.height());
                tree.slider(
                    NID_ADJ_SLIDER_BASE + i as u32,
                    slider_r,
                    name,
                    val,
                    true,
                    false,
                );
                tree.push(
                    NID_ADJ_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
                    minus_r,
                    &format!("{} -", name),
                    val,
                );
                tree.push(
                    NID_ADJ_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
                    plus_r,
                    &format!("{} +", name),
                    val,
                );
            }
            tree.button(NID_REFRESH_FILES, l.btn_refresh_files, "Refresh /home", true, false);
            tree.button(NID_EXP_BMP, l.btn_exp_bmp, "Export BMP", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.scrollarea(NID_FILE_LIST, l.file_list_rect, "Home Files", &fl_val);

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

    // 7. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_zoom_arg(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        state.zoom_to_fit();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") {
        state.zoom_in(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        state.zoom_out(l.canvas);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = state.effective_zoom_pct(l.canvas) as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 25, 25, 400) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_zoom_pct(next as u16);
    SemanticOutcome::Ok
}

fn handle_brush_size_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("px")
        .or_else(|| raw.trim().strip_suffix("PX"))
        .unwrap_or(raw.trim());
    let Some(next) = parse_adjust_delta(clean, state.brush_size as i32, 2, 1, 32) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_brush_size(next as u8);
    SemanticOutcome::Ok
}

fn handle_opacity_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let clean = raw.trim().strip_suffix('%').unwrap_or(raw.trim());
    let cur = state.doc.active().opacity as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 10, 0, 100) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_opacity(next as u8);
    SemanticOutcome::Ok
}

fn handle_adj_arg(state: &mut AppState, field: AdjField, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let adj = state.doc.active().adjustments;
    let (cur, step, lo, hi) = match field {
        AdjField::Brightness => (adj.brightness as i32, 10, -100, 100),
        AdjField::Contrast => (adj.contrast as i32, 10, -100, 100),
        AdjField::Saturation => (adj.saturation as i32, 10, -100, 100),
        AdjField::Hue => (adj.hue_shift as i32, 15, -180, 180),
        AdjField::Gamma => (adj.gamma_pct as i32, 10, 20, 300),
    };
    let clean = s
        .strip_suffix("deg")
        .or_else(|| s.strip_suffix("DEG"))
        .unwrap_or(s)
        .trim();
    let Some(next) = parse_adjust_delta(clean, cur, step, lo, hi) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_adjustment(field, next as i16);
    SemanticOutcome::Ok
}

fn handle_layer_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.doc.layers.len().saturating_sub(LAYERS_VISIBLE);
    if verb_eq(s, "up") {
        state.layer_scroll = state.layer_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.layer_scroll = (state.layer_scroll + 1).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.layer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.layer_scroll = max_s;
    } else if let Some(next) = parse_adjust_delta(s, state.layer_scroll as i32, 1, 0, max_s as i32) {
        state.layer_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Layer scroll {}/{}", state.layer_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_file_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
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
    } else if let Some(next) = parse_adjust_delta(s, state.file_scroll as i32, 1, 0, max_s as i32) {
        state.file_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("File scroll {}/{}", state.file_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") || verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        state.zoom_in(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        state.zoom_out(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") || verb_eq(s, "top") {
        state.zoom_to_fit();
        return SemanticOutcome::Ok;
    }
    handle_zoom_arg(state, l, s)
}

fn parse_tool_name(s: &str) -> Option<Tool> {
    let a = s.trim();
    if verb_eq(a, "brush") || verb_eq(a, "b") {
        Some(Tool::Brush)
    } else if verb_eq(a, "eraser") || verb_eq(a, "erase") || verb_eq(a, "e") {
        Some(Tool::Eraser)
    } else if verb_eq(a, "fill") || verb_eq(a, "bucket") || verb_eq(a, "g") {
        Some(Tool::Fill)
    } else if verb_eq(a, "eyedropper") || verb_eq(a, "dropper") || verb_eq(a, "pick") || verb_eq(a, "i") {
        Some(Tool::Eyedropper)
    } else if verb_eq(a, "rect") || verb_eq(a, "rectangle") || verb_eq(a, "u") {
        Some(Tool::Rect)
    } else if verb_eq(a, "ellipse") || verb_eq(a, "circle") || verb_eq(a, "o") {
        Some(Tool::Ellipse)
    } else if verb_eq(a, "line") || verb_eq(a, "l") {
        Some(Tool::Line)
    } else if verb_eq(a, "select") || verb_eq(a, "marquee") || verb_eq(a, "m") {
        Some(Tool::SelectRect)
    } else if verb_eq(a, "move") || verb_eq(a, "v") {
        Some(Tool::Move)
    } else {
        None
    }
}

fn parse_filter_name(s: &str) -> Option<FilterKind> {
    let a = s.trim();
    if verb_eq(a, "blur3") || verb_eq(a, "blur") || verb_eq(a, "gaussian3") {
        Some(FilterKind::GaussianBlur3)
    } else if verb_eq(a, "blur5") || verb_eq(a, "gaussian5") {
        Some(FilterKind::GaussianBlur5)
    } else if verb_eq(a, "sharpen") || verb_eq(a, "sharp") {
        Some(FilterKind::Sharpen)
    } else if verb_eq(a, "emboss") {
        Some(FilterKind::Emboss)
    } else if verb_eq(a, "edge") || verb_eq(a, "edges") || verb_eq(a, "edgedetect") {
        Some(FilterKind::EdgeDetect)
    } else if verb_eq(a, "gray") || verb_eq(a, "grey") || verb_eq(a, "grayscale") {
        Some(FilterKind::Grayscale)
    } else if verb_eq(a, "sepia") {
        Some(FilterKind::Sepia)
    } else if verb_eq(a, "invert") {
        Some(FilterKind::Invert)
    } else if verb_eq(a, "levels") || verb_eq(a, "autolevels") {
        Some(FilterKind::AutoLevels)
    } else if verb_eq(a, "fliph") || verb_eq(a, "flip_h") {
        Some(FilterKind::FlipH)
    } else if verb_eq(a, "flipv") || verb_eq(a, "flip_v") {
        Some(FilterKind::FlipV)
    } else if verb_eq(a, "rot90") || verb_eq(a, "rotate90") || verb_eq(a, "rotate") {
        Some(FilterKind::Rotate90Cw)
    } else {
        None
    }
}

fn parse_blend_name(s: &str) -> Option<BlendMode> {
    let a = s.trim();
    if verb_eq(a, "normal") || verb_eq(a, "norm") {
        Some(BlendMode::Normal)
    } else if verb_eq(a, "multiply") || verb_eq(a, "mul") {
        Some(BlendMode::Multiply)
    } else if verb_eq(a, "screen") || verb_eq(a, "scrn") {
        Some(BlendMode::Screen)
    } else if verb_eq(a, "overlay") || verb_eq(a, "over") {
        Some(BlendMode::Overlay)
    } else if verb_eq(a, "softlight") || verb_eq(a, "soft") || verb_eq(a, "soft_light") {
        Some(BlendMode::SoftLight)
    } else if verb_eq(a, "difference") || verb_eq(a, "diff") {
        Some(BlendMode::Difference)
    } else if verb_eq(a, "darken") || verb_eq(a, "dark") {
        Some(BlendMode::Darken)
    } else if verb_eq(a, "lighten") || verb_eq(a, "lite") {
        Some(BlendMode::Lighten)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command against `AppState` and `FsBackend`.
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

    if verb_eq(verb, "doc.new") {
        let w = parse_kv_arg(args, "w").and_then(|v| v.parse::<u32>().ok());
        let h = parse_kv_arg(args, "h").and_then(|v| v.parse::<u32>().ok());
        match (w, h) {
            (Some(cw), Some(ch)) => state.new_blank_doc_sized(cw, ch),
            (None, None) => state.new_blank_doc(),
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.demo") {
        state.reset_showcase_doc();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.resize") || verb_eq(verb, "resize") {
        let (w, h) = match (
            parse_kv_arg(args, "w").and_then(|v| v.parse::<u32>().ok()),
            parse_kv_arg(args, "h").and_then(|v| v.parse::<u32>().ok()),
        ) {
            (Some(w), Some(h)) => (w, h),
            _ => {
                let cmd = format!("resize {}", args);
                return if state.execute_canvas_command(&cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                };
            }
        };
        if state.doc.resize_canvas(w, h) {
            state.zoom_fit = true;
            state.recomposite();
            state.status = format!("Resized canvas to {}x{}", state.doc.width, state.doc.height);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "doc.flatten") || verb_eq(verb, "flatten") {
        if state.doc.flatten_all() {
            state.recomposite();
            state.status = String::from("Flattened all layers");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let Some(t) = parse_tool_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_tool(t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "brush") {
        // Backward-compat: `brush x0,y0,x1,y1` paints a stroke!
        if args.contains(',') && !args.contains('=') {
            return if state.execute_canvas_command(raw) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let mut any = false;
        if let Some(sz) = parse_kv_arg(args, "size") {
            if handle_brush_size_arg(state, sz) != SemanticOutcome::Ok {
                return SemanticOutcome::Unsupported;
            }
            any = true;
        }
        if let Some(hard) = parse_kv_arg(args, "hard") {
            if verb_eq(hard, "on") || hard == "1" || verb_eq(hard, "true") {
                state.brush_hard = true;
            } else if verb_eq(hard, "off") || hard == "0" || verb_eq(hard, "false") {
                state.brush_hard = false;
            } else if verb_eq(hard, "toggle") {
                state.brush_hard = !state.brush_hard;
            } else {
                return SemanticOutcome::Unsupported;
            }
            any = true;
        }
        if let Some(fill) = parse_kv_arg(args, "fill") {
            if verb_eq(fill, "on") || fill == "1" || verb_eq(fill, "true") {
                state.shape_filled = true;
            } else if verb_eq(fill, "off") || fill == "0" || verb_eq(fill, "false") {
                state.shape_filled = false;
            } else if verb_eq(fill, "toggle") {
                state.shape_filled = !state.shape_filled;
            } else {
                return SemanticOutcome::Unsupported;
            }
            any = true;
        }
        if any {
            return SemanticOutcome::Ok;
        }
        // Single numeric size shorthand: `brush 12`
        return handle_brush_size_arg(state, args);
    }

    if verb_eq(verb, "color") {
        let (tok, rest) = parse_command_line(args);
        if verb_eq(tok, "swap") {
            state.swap_colors();
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "swatch") {
            let Ok(idx) = rest.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let Some(&col) = SWATCH_COLORS.get(idx) else {
                return SemanticOutcome::Unsupported;
            };
            state.fg_color = col;
            state.status = format!("Selected swatch #{}", idx + 1);
            return SemanticOutcome::Ok;
        }
        let cmd = format!("color {}", tok);
        return if state.execute_canvas_command(&cmd) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "paint") {
        return if state.execute_canvas_command(args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "clear") || verb_eq(a, "none") {
            state.clear_selection();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "crop") {
            state.crop_to_selection();
            return SemanticOutcome::Ok;
        }
        let cmd = format!("select {}", a);
        return if state.execute_canvas_command(&cmd) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "filter") {
        let Some(kind) = parse_filter_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.apply_filter(kind);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.add") {
        let name = parse_kv_arg(args, "name")
            .or_else(|| {
                let t = unquote_if_wrapped(args);
                (!t.is_empty()).then_some(t)
            })
            .map(String::from);
        if state.doc.add_layer(name) {
            state.ensure_active_layer_visible();
            state.recomposite();
            state.status = format!("Added '{}'", state.doc.active().name);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "layer.select") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(idx) = a.parse::<usize>() {
            if idx < state.doc.layers.len() {
                state.select_layer_idx(idx);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        let lower = a.to_ascii_lowercase();
        let Some(idx) = state
            .doc
            .layers
            .iter()
            .position(|ly| ly.name.to_ascii_lowercase().contains(&lower))
        else {
            return SemanticOutcome::Unsupported;
        };
        state.select_layer_idx(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.ops")
        || verb_eq(verb, "layer.duplicate")
        || verb_eq(verb, "layer.delete")
        || verb_eq(verb, "layer.merge")
        || verb_eq(verb, "layer.up")
        || verb_eq(verb, "layer.down")
    {
        let op = if verb_eq(verb, "layer.ops") {
            args.trim()
        } else if verb_eq(verb, "layer.duplicate") {
            "dup"
        } else if verb_eq(verb, "layer.delete") {
            "del"
        } else if verb_eq(verb, "layer.merge") {
            "merge"
        } else if verb_eq(verb, "layer.up") {
            "up"
        } else {
            "down"
        };
        if verb_eq(op, "dup") || verb_eq(op, "duplicate") {
            if state.doc.duplicate_active_layer() {
                state.ensure_active_layer_visible();
                state.recomposite();
                state.status = format!("Duplicated '{}'", state.doc.active().name);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(op, "del") || verb_eq(op, "delete") {
            if state.doc.delete_active_layer() {
                state.ensure_active_layer_visible();
                state.recomposite();
                state.status = String::from("Deleted layer");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(op, "merge") {
            if state.doc.merge_down() {
                state.ensure_active_layer_visible();
                state.recomposite();
                state.status = String::from("Merged active layer down");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(op, "up") {
            if state.doc.move_layer_up() {
                state.ensure_active_layer_visible();
                state.recomposite();
                state.status = String::from("Moved layer up");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(op, "down") {
            if state.doc.move_layer_down() {
                state.ensure_active_layer_visible();
                state.recomposite();
                state.status = String::from("Moved layer down");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "layer.move") {
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        state.doc.push_undo_active_layer();
        state.doc.offset_active_layer(dx, dy);
        state.recomposite();
        state.status = format!("Moved active layer by ({},{})", dx, dy);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.visible") {
        let (mode, rest) = parse_command_line(args);
        let idx = if rest.trim().is_empty() {
            state.doc.active_layer
        } else {
            let Ok(i) = rest.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if i >= state.doc.layers.len() {
                return SemanticOutcome::Unsupported;
            }
            i
        };
        if mode.is_empty() || verb_eq(mode, "toggle") {
            state.toggle_layer_visibility(idx);
            return SemanticOutcome::Ok;
        }
        let want = if verb_eq(mode, "on") || mode == "1" || verb_eq(mode, "true") {
            true
        } else if verb_eq(mode, "off") || mode == "0" || verb_eq(mode, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if state.doc.layers[idx].visible != want {
            state.toggle_layer_visibility(idx);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.lock") {
        let a = args.trim();
        let locked = if a.is_empty() || verb_eq(a, "toggle") {
            !state.doc.active().locked
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.doc.active_mut().locked = locked;
        state.status = if locked {
            String::from("Active layer locked")
        } else {
            String::from("Active layer unlocked")
        };
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.blend") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_blend_mode();
            return SemanticOutcome::Ok;
        }
        let Some(m) = parse_blend_name(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_blend_mode(m);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.opacity") {
        return handle_opacity_arg(state, args);
    }

    if verb_eq(verb, "layer.mask") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") || verb_eq(a, "add") || verb_eq(a, "edit") {
            let msg = state.doc.toggle_or_add_mask();
            state.recomposite();
            state.status = String::from(msg);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "clear") || verb_eq(a, "remove") {
            if state.doc.apply_or_clear_mask(false) {
                state.recomposite();
                state.status = String::from("Cleared layer mask");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "adjust") {
        let (field_tok, val_tok) = parse_command_line(args);
        if verb_eq(field_tok, "reset") {
            state.reset_adjustments();
            return SemanticOutcome::Ok;
        }
        let field = if verb_eq(field_tok, "brightness") || verb_eq(field_tok, "bright") {
            Some(AdjField::Brightness)
        } else if verb_eq(field_tok, "contrast") {
            Some(AdjField::Contrast)
        } else if verb_eq(field_tok, "saturation") || verb_eq(field_tok, "sat") {
            Some(AdjField::Saturation)
        } else if verb_eq(field_tok, "hue") {
            Some(AdjField::Hue)
        } else if verb_eq(field_tok, "gamma") {
            Some(AdjField::Gamma)
        } else {
            None
        };
        let Some(f) = field else {
            return SemanticOutcome::Unsupported;
        };
        return handle_adj_arg(state, f, val_tok);
    }

    if verb_eq(verb, "adjust.reset") {
        state.reset_adjustments();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        return handle_zoom_arg(state, l, args);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "layers") || a == "0" {
            state.inspector_tab = InspectorTab::Layers;
            state.status = String::from("Tab: Layers");
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "adjust") || verb_eq(a, "files") || a == "1" {
            state.inspector_tab = InspectorTab::AdjustFiles;
            state.refresh_home_files(fs);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filename") {
        let name = unquote_if_wrapped(args);
        if name.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_filename(name);
        state.status = format!("Filename set to {}", state.filename);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.open") || verb_eq(verb, "open") {
        let target = unquote_if_wrapped(args);
        if target.is_empty() || verb_eq(target, "refresh") {
            state.refresh_home_files(fs);
            return SemanticOutcome::Ok;
        }
        if let Err(e) = state.open_path(target, fs) {
            state.status = format!("Open failed: {}", e);
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.refresh") {
        state.refresh_home_files(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export")
        || verb_eq(verb, "save.psd")
        || verb_eq(verb, "export.png")
        || verb_eq(verb, "export.bmp")
        || verb_eq(verb, "export.pdf")
    {
        let fmt = if verb_eq(verb, "export") {
            args.trim()
        } else if verb_eq(verb, "save.psd") {
            "psd"
        } else if verb_eq(verb, "export.png") {
            "png"
        } else if verb_eq(verb, "export.bmp") {
            "bmp"
        } else {
            "pdf"
        };
        if verb_eq(fmt, "psd") {
            if let Err(e) = state.save_psd(fs) {
                state.status = format!("Save PSD failed: {}", e);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "png") {
            if let Err(e) = state.export_png(fs) {
                state.status = format!("Export PNG failed: {}", e);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "bmp") {
            if let Err(e) = state.export_bmp(fs) {
                state.status = format!("Export BMP failed: {}", e);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "pdf") {
            if let Err(e) = state.export_pdf(fs) {
                state.status = format!("Export PDF failed: {}", e);
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: doc.* tool brush color paint select filter layer.* adjust zoom tab undo/redo export",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let active = state.doc.active();
        state.status = format!(
            "{} | {}x{} | {} layers | Active:'{}' ({} {}%) | Tool:{} | {}%",
            state.filename,
            state.doc.width,
            state.doc.height,
            state.doc.layers.len(),
            active.name,
            active.blend_mode.label(),
            active.opacity,
            state.tool.label(),
            state.effective_zoom_pct(l.canvas)
        );
        return SemanticOutcome::Ok;
    }

    // Legacy direct canvas primitive shorthand (`line ...`, `rect ...`, `ellipse ...`, `fill ...`, `move ...`, `erase ...`)
    if state.execute_canvas_command(raw) {
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` action directly against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback.
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_NEW => match action {
            SemanticAction::Invoke => { state.new_blank_doc(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPEN => match action {
            SemanticAction::Invoke => {
                state.refresh_home_files(fs);
                state.inspector_tab = InspectorTab::AdjustFiles;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_PSD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_psd(fs) {
                    state.status = format!("Save PSD failed: {}", e);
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
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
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
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => { state.zoom_out(l.canvas); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_zoom_arg(state, l, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => { state.zoom_to_fit(); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_arg(state, l, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => { state.zoom_in(l.canvas); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_zoom_arg(state, l, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_CROP => match action {
            SemanticAction::Invoke => { state.crop_to_selection(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEL => match action {
            SemanticAction::Invoke => { state.clear_selection(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILTER_BASE..NID_FILTER_BASE + 12).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_FILTER_BASE) as usize;
                let kind: FilterKind = l.filter_btns[idx].0;
                state.apply_filter(kind);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FLATTEN => match action {
            SemanticAction::Invoke => {
                if state.doc.flatten_all() {
                    state.recomposite();
                    state.status = String::from("Flattened all layers");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => { state.reset_showcase_doc(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TOOL_BASE..NID_TOOL_BASE + 9).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_TOOL_BASE) as usize;
                state.set_tool(Tool::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHAPE_FILL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.shape_filled = !state.shape_filled;
                state.status = if state.shape_filled {
                    String::from("Shapes: Filled")
                } else {
                    String::from("Shapes: Outlined")
                };
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_MINUS => match action {
            SemanticAction::Invoke => { state.adjust_brush_size(-2); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_brush_size_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_PLUS => match action {
            SemanticAction::Invoke => { state.adjust_brush_size(2); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_brush_size_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_brush_size_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HARDNESS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => { state.toggle_hardness(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SWAP_COLORS => match action {
            SemanticAction::Invoke => { state.swap_colors(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Canvas;
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(state, l, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_LAYERS => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Layers;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_ADJUST => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::AdjustFiles;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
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
        NID_BLEND_MODE if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.cycle_blend_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_SLIDER if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_opacity_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_MINUS if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => { state.step_opacity(-10); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_opacity_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_PLUS if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => { state.step_opacity(10); SemanticOutcome::Ok }
            SemanticAction::Adjust(arg) => handle_opacity_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_MASK_TOGGLE if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                let msg = state.doc.toggle_or_add_mask();
                state.recomposite();
                state.status = String::from(msg);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_MASK_CLEAR if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.apply_or_clear_mask(false) {
                    state.recomposite();
                    state.status = String::from("Cleared layer mask");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOCK_TOGGLE if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let locked = !state.doc.active().locked;
                state.doc.active_mut().locked = locked;
                state.status = if locked {
                    String::from("Active layer locked")
                } else {
                    String::from("Active layer unlocked")
                };
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_LIST if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Scroll(arg) => handle_layer_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Layers
            && (NID_LAYER_ITEM_BASE..NID_LAYER_ITEM_BASE + LAYERS_VISIBLE as u32).contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return handle_layer_scroll(state, arg);
            }
            let slot = (id - NID_LAYER_ITEM_BASE) as usize;
            let Some(idx) = state.layer_index_for_slot(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_layer_idx(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    state.toggle_layer_visibility(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_LAYER_ADD if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.add_layer(None) {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = format!("Added '{}'", state.doc.active().name);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DUP if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.duplicate_active_layer() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = format!("Duplicated '{}'", state.doc.active().name);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_MERGE if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.merge_down() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Merged active layer down");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_UP if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.move_layer_up() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Moved layer up");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DOWN if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.move_layer_down() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Moved layer down");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYER_DEL if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => {
                if state.doc.delete_active_layer() {
                    state.ensure_active_layer_visible();
                    state.recomposite();
                    state.status = String::from("Deleted layer");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADJ_RESET if state.inspector_tab == InspectorTab::AdjustFiles => match action {
            SemanticAction::Invoke => { state.reset_adjustments(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_ADJ_SLIDER_BASE..NID_ADJ_SLIDER_BASE + 5).contains(&id) =>
        {
            let i = (id - NID_ADJ_SLIDER_BASE) as usize;
            let field = l.adj_rows[i].0;
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    handle_adj_arg(state, field, arg)
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_ADJ_DEC_BASE..NID_ADJ_DEC_BASE + 5).contains(&id) =>
        {
            let i = (id - NID_ADJ_DEC_BASE) as usize;
            let field = l.adj_rows[i].0;
            match action {
                SemanticAction::Invoke => {
                    let step = match field {
                        AdjField::Hue => -15,
                        AdjField::Gamma => -10,
                        _ => -10,
                    };
                    state.step_adjustment(field, step);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_adj_arg(state, field, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_ADJ_INC_BASE..NID_ADJ_INC_BASE + 5).contains(&id) =>
        {
            let i = (id - NID_ADJ_INC_BASE) as usize;
            let field = l.adj_rows[i].0;
            match action {
                SemanticAction::Invoke => {
                    let step = match field {
                        AdjField::Hue => 15,
                        AdjField::Gamma => 10,
                        _ => 10,
                    };
                    state.step_adjustment(field, step);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => handle_adj_arg(state, field, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_REFRESH_FILES if state.inspector_tab == InspectorTab::AdjustFiles => match action {
            SemanticAction::Invoke => { state.refresh_home_files(fs); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_BMP if state.inspector_tab == InspectorTab::AdjustFiles => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILE_LIST if state.inspector_tab == InspectorTab::AdjustFiles => match action {
            SemanticAction::Scroll(arg) => handle_file_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return handle_file_scroll(state, arg);
            }
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx).cloned() else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Err(e) = state.open_path(&entry.path, fs) {
                        state.status = format!("Open failed: {}", e);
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
