//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for PhotoStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes, unique non-zero IDs, in-bounds rectangles, descriptive labels,
//! and complete headless/agentic control over layers, blend modes, masks, filters, adjustments,
//! canvas drawing primitives, filename, and `.psd`/`.png`/`.bmp`/`.pdf` I/O.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::canvas::{unpack_argb, FilterKind, Tool, MAX_LAYERS};
use crate::engine::{
    AdjField, AppState, FocusArea, InspectorTab, Layout, FILES_VISIBLE, LAYERS_VISIBLE,
};

// ============================================================================
// Stable Semantic Node IDs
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

// Left Tool Palette (50..=63)
pub const NID_TOOL_BASE: u32 = 50; // 50..=58 (9 tools)
pub const NID_SHAPE_FILL: u32 = 59;
pub const NID_BRUSH_MINUS: u32 = 60;
pub const NID_BRUSH_PLUS: u32 = 61;
pub const NID_HARDNESS: u32 = 62;
pub const NID_SWAP_COLORS: u32 = 63;

// Canvas Document (70)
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
pub const NID_FILE_ITEM_BASE: u32 = 140; // 140..=146

// Status Bar (160)
pub const NID_STATUS: u32 = 160;

/// Build the complete, deterministic OS-native `SemanticTree` for PhotoStudio Pro (<= 96 nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let zoom = state.effective_zoom_pct(l.canvas);

    // 1. Top Toolbar Row 1
    tree.button(NID_NEW, l.btn_new, "New Canvas", true, false);
    tree.button(NID_OPEN, l.btn_open, "Open /home", true, false);
    tree.button(NID_SAVE_PSD, l.btn_save_psd, "Save PSD", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export PDF", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.doc.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.doc.redo_len() > 0, false);
    tree.button(NID_ZOOM_OUT, l.btn_zoom_out, "Zoom Out", zoom > 25, false);
    tree.button(NID_ZOOM_FIT, l.btn_zoom_fit, "Zoom Fit", true, state.zoom_fit);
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
    tree.checkbox(NID_HARDNESS, l.btn_hardness, "Hard Brush", state.brush_hard, true);
    {
        let (r, g, b, _) = unpack_argb(state.fg_color);
        let val = format!("#{:02X}{:02X}{:02X}", r, g, b);
        tree.push(
            NID_SWAP_COLORS,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_swap_colors,
            "Swap FG/BG Color",
            &val,
        );
    }

    // 4. Center Active Canvas Document
    {
        let active = state.doc.active();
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
        tree.document(
            NID_CANVAS,
            l.canvas,
            "PhotoStudio Canvas",
            &val,
            state.focus == FocusArea::Canvas,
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
            let active = state.doc.active();
            tree.push(
                NID_BLEND_MODE,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                l.btn_blend,
                "Blend Mode",
                active.blend_mode.label(),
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
            tree.list(NID_LAYER_LIST, l.layer_list_rect, "Layer Stack", &list_val);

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
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
                if idx == state.doc.active_layer {
                    st |= ST_SELECTED;
                }
                tree.push(
                    NID_LAYER_ITEM_BASE + slot as u32,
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
            let adj = state.doc.active().adjustments;
            tree.button(NID_ADJ_RESET, l.btn_adj_reset, "Reset Adjustments", !adj.is_identity(), false);
            let adj_meta = [
                ("Brightness", format!("{:+}", adj.brightness)),
                ("Contrast", format!("{:+}", adj.contrast)),
                ("Saturation", format!("{:+}", adj.saturation)),
                ("Hue", format!("{:+} deg", adj.hue_shift)),
                ("Gamma", format!("{}.{:02}", adj.gamma_pct / 100, adj.gamma_pct % 100)),
            ];
            for (i, &(_, _, minus_r, plus_r)) in l.adj_rows.iter().enumerate() {
                let (name, ref val) = adj_meta[i];
                tree.push(
                    NID_ADJ_DEC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    minus_r,
                    &format!("{} -", name),
                    val,
                );
                tree.push(
                    NID_ADJ_INC_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                    plus_r,
                    &format!("{} +", name),
                    val,
                );
            }
            tree.button(NID_REFRESH_FILES, l.btn_refresh_files, "Refresh /home", true, false);
            tree.button(NID_EXP_BMP, l.btn_exp_bmp, "Export BMP", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.list(NID_FILE_LIST, l.file_list_rect, "Home Files", &fl_val);

            for slot in 0..FILES_VISIBLE {
                let idx = state.file_scroll + slot;
                let Some(entry) = state.home_files.get(idx) else {
                    break;
                };
                let val = format!("{} {} B", entry.badge, entry.size);
                tree.list_item(NID_FILE_ITEM_BASE + slot as u32, l.file_rows[slot], &entry.name, &val, false);
            }
        }
    }

    // 7. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` action directly against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => { state.zoom_to_fit(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => { state.zoom_in(l.canvas); SemanticOutcome::Ok }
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_PLUS => match action {
            SemanticAction::Invoke => { state.adjust_brush_size(2); SemanticOutcome::Ok }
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
        NID_BLEND_MODE if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => { state.cycle_blend_mode(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_MINUS if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => { state.step_opacity(-10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_PLUS if state.inspector_tab == InspectorTab::Layers => match action {
            SemanticAction::Invoke => { state.step_opacity(10); SemanticOutcome::Ok }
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
        id if state.inspector_tab == InspectorTab::Layers
            && (NID_LAYER_ITEM_BASE..NID_LAYER_ITEM_BASE + LAYERS_VISIBLE as u32).contains(&id) =>
        {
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
            && (NID_ADJ_DEC_BASE..NID_ADJ_DEC_BASE + 5).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let i = (id - NID_ADJ_DEC_BASE) as usize;
                    let field = l.adj_rows[i].0;
                    let step = match field {
                        AdjField::Hue => -15,
                        AdjField::Gamma => -10,
                        _ => -10,
                    };
                    state.step_adjustment(field, step);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_ADJ_INC_BASE..NID_ADJ_INC_BASE + 5).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let i = (id - NID_ADJ_INC_BASE) as usize;
                    let field = l.adj_rows[i].0;
                    let step = match field {
                        AdjField::Hue => 15,
                        AdjField::Gamma => 10,
                        _ => 10,
                    };
                    state.step_adjustment(field, step);
                    SemanticOutcome::Ok
                }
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
        id if state.inspector_tab == InspectorTab::AdjustFiles
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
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
        _ => SemanticOutcome::NotFound,
    }
}
