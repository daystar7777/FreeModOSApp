//! DotStudio Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 80+ labeled interactive controls (`<= 96` max nodes) plus direct pixel
//! drawing commands on the canvas node (`NID_CANVAS`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{DotDocument, MAX_TIMELINE_COLS, MAX_ZOOM, MIN_ZOOM};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{CANVAS_PRESETS, FocusField, LAYER_COUNT, PALETTE_SLOTS, Tool};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_SHEET: u32 = 14;
pub const NID_EXPORT_ATLAS: u32 = 15;
pub const NID_EXPORT_GPL: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SYM_X: u32 = 19;
pub const NID_SYM_Y: u32 = 20;
pub const NID_TILE_PREVIEW: u32 = 21;
pub const NID_ONION_SKIN: u32 = 22;
pub const NID_GRID: u32 = 23;
pub const NID_ZOOM_OUT: u32 = 24;
pub const NID_ZOOM_IN: u32 = 25;
pub const NID_FPS_8: u32 = 26;
pub const NID_FPS_12: u32 = 27;
pub const NID_PLAY_PAUSE: u32 = 28;

pub const NID_TOOL_BASE: u32 = 30; // 30..=38 (9 tools)
pub const NID_PIXEL_PERFECT: u32 = 39;
pub const NID_FILL_SHAPES: u32 = 40;
pub const NID_TOOL_MODE: u32 = 41;
pub const NID_SWAP_FG_BG: u32 = 42;
pub const NID_SWATCH_BASE: u32 = 44; // 44..=59 (16 swatches)
pub const NID_IMPORT_PAL: u32 = 60;
pub const NID_EXPORT_HEX: u32 = 61;
pub const NID_EXPORT_PAL: u32 = 62;

pub const NID_SIZE_BASE: u32 = 64; // 64..=67 (16, 32, 48, 64)
pub const NID_FLIP_H: u32 = 68;
pub const NID_FLIP_V: u32 = 69;
pub const NID_CLEAR_LAYER: u32 = 70;
pub const NID_RELOAD_DEMO: u32 = 71;
pub const NID_LOOP: u32 = 72;
pub const NID_PATH_INPUT: u32 = 73;

pub const NID_FIRST_FRAME: u32 = 74;
pub const NID_PREV_FRAME: u32 = 75;
pub const NID_NEXT_FRAME: u32 = 76;
pub const NID_LAST_FRAME: u32 = 77;
pub const NID_ADD_BLANK_FRAME: u32 = 78;
pub const NID_DUP_FRAME: u32 = 79;
pub const NID_DEL_FRAME: u32 = 80;

pub const NID_LAYER_VIS_BASE: u32 = 82; // 82..=84
pub const NID_LAYER_SEL_BASE: u32 = 86; // 86..=88
pub const NID_FRAME_CELL_BASE: u32 = 90; // 90..=101 (up to 12 visible cells)

pub const NID_CANVAS: u32 = 120;
pub const NID_STATUS: u32 = 121;

pub fn visible_timeline_cols(doc: &DotDocument) -> usize {
    doc.frames
        .len()
        .saturating_sub(doc.timeline_scroll)
        .min(MAX_TIMELINE_COLS)
}

/// Build the bounded (`<= 96` nodes, 80+ interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &DotDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (19 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Sprite", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.dot.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.dot.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Spritesheet", true, false);
    tree.button(NID_EXPORT_ATLAS, layout::export_atlas_rect(), "Export JSON Sprite Atlas", true, false);
    tree.button(NID_EXPORT_GPL, layout::export_gpl_rect(), "Export Palette (.gpl)", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.checkbox(NID_SYM_X, layout::sym_x_rect(), "Horizontal Symmetry (X)", doc.sym_x, true);
    tree.checkbox(NID_SYM_Y, layout::sym_y_rect(), "Vertical Symmetry (Y)", doc.sym_y, true);
    tree.checkbox(NID_TILE_PREVIEW, layout::tile_rect(), "3x3 Seamless Tilemap Preview (T)", doc.tile_preview, true);
    tree.checkbox(NID_ONION_SKIN, layout::onion_rect(), "Onion Skinning (N)", doc.onion_skin, true);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Pixel Grid Overlay", doc.grid_visible, true);

    tree.button(NID_ZOOM_OUT, layout::zoom_out_rect(), "Zoom Out (-)", doc.zoom > MIN_ZOOM, false);
    tree.button(NID_ZOOM_IN, layout::zoom_in_rect(), "Zoom In (+)", doc.zoom < MAX_ZOOM, false);
    tree.button(NID_FPS_8, layout::fps8_rect(), "8 FPS", true, doc.fps == 8);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);
    let play_lbl = if doc.playing { "Pause Animation (Space)" } else { "Play Animation (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Tool & Palette Rail (32 interactive controls)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(
        NID_PIXEL_PERFECT,
        layout::pixel_perfect_rect(),
        "Pixel-Perfect Pencil (P)",
        doc.pixel_perfect,
        true,
    );
    tree.checkbox(
        NID_FILL_SHAPES,
        layout::fill_shapes_rect(),
        "Fill Rect/Ellipse Shapes",
        doc.fill_shapes,
        true,
    );
    let mode_lbl = if doc.tool == Tool::Shading {
        format!("Shade Mode: {}", doc.shade_mode.label())
    } else {
        format!("Dither Mode: {}", doc.dither_pattern.label())
    };
    tree.button(NID_TOOL_MODE, layout::tool_mode_rect(), &mode_lbl, true, false);
    tree.button(NID_SWAP_FG_BG, layout::swap_fg_bg_rect(), "Swap Primary/Secondary Color", true, false);

    let swatch_n = doc.palette.len().min(PALETTE_SLOTS);
    for i in 0..swatch_n {
        let c = &doc.palette[i];
        let lbl = format!("Swatch {}: {} (#{})", i + 1, c.name, c.hex_string());
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.fg_idx == i,
        );
    }
    tree.button(NID_IMPORT_PAL, layout::import_pal_rect(), "Import/Cycle Palette (.gpl/.pal/.hex)", true, false);
    tree.button(NID_EXPORT_HEX, layout::export_hex_rect(), "Export Palette (.hex)", true, false);
    tree.button(NID_EXPORT_PAL, layout::export_pal_rect(), "Export Palette (.pal)", true, false);

    // 3. Right Inspector (10 interactive controls)
    for (i, &dim) in CANVAS_PRESETS.iter().enumerate() {
        let lbl = format!("Canvas Size {}x{}", dim, dim);
        tree.button(
            NID_SIZE_BASE + i as u32,
            layout::size_preset_rect(i),
            &lbl,
            true,
            doc.width == dim && doc.height == dim,
        );
    }
    tree.button(NID_FLIP_H, layout::flip_h_rect(), "Flip Layer Horizontal", true, false);
    tree.button(NID_FLIP_V, layout::flip_v_rect(), "Flip Layer Vertical", true, false);
    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Active Layer", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Knight 8f Showcase", true, false);
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Multi-Layer Timeline (7 + 6 + up to 12 = <= 25 interactive controls)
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
    tree.button(NID_ADD_BLANK_FRAME, layout::add_blank_frame_rect(), "Insert Blank Frame", true, false);
    tree.button(NID_DUP_FRAME, layout::dup_frame_rect(), "Duplicate Frame", true, false);
    tree.button(NID_DEL_FRAME, layout::del_frame_rect(), "Delete Frame", doc.frames.len() > 1, false);

    for li in 0..LAYER_COUNT {
        let lm = &doc.layers[li];
        let vis_lbl = format!("Toggle Layer Visibility: {}", lm.name);
        tree.checkbox(
            NID_LAYER_VIS_BASE + li as u32,
            layout::layer_vis_rect(li),
            &vis_lbl,
            lm.visible,
            true,
        );
        let px_cnt = doc.frames[doc.current_frame].layers[li].non_empty_count();
        let val = format!("{px_cnt}px{}", if lm.visible { "" } else { " (hidden)" });
        tree.list_item(
            NID_LAYER_SEL_BASE + li as u32,
            layout::layer_select_rect(li),
            &lm.name,
            &val,
            doc.active_layer == li,
        );
    }

    let vis_cols = visible_timeline_cols(doc);
    for col in 0..vis_cols {
        let fidx = doc.timeline_scroll + col;
        let lbl = format!("Frame {}", fidx + 1);
        let px_cnt = doc.frames[fidx].layers[doc.active_layer].non_empty_count();
        let val = format!("{px_cnt}px");
        tree.list_item(
            NID_FRAME_CELL_BASE + col as u32,
            layout::frame_cell_rect(doc.active_layer, col),
            &lbl,
            &val,
            doc.current_frame == fidx,
        );
    }

    // 5. Center Pixel Canvas Document & Status Bar
    let canvas_val = format!(
        "{}x{} {}x | F{}/{} {}fps | L:{} | T:{} | Onion:{} | Sym:{}{} | Tile:{}",
        doc.width,
        doc.height,
        doc.zoom,
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        doc.layers[doc.active_layer].name,
        doc.tool.name(),
        if doc.onion_skin { "ON" } else { "OFF" },
        if doc.sym_x { "X" } else { "-" },
        if doc.sym_y { "Y" } else { "-" },
        if doc.tile_preview { "3x3" } else { "1x1" },
    );
    tree.document(
        NID_CANVAS,
        VIEWPORT_RECT,
        "Pixel Art Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `DotDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut DotDocument,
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
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_ATLAS if is_click => {
            if let Err(e) = doc.export_atlas_to_fs(fs) {
                doc.status = format!("Atlas export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GPL if is_click => {
            if let Err(e) = doc.export_gpl_to_fs(fs) {
                doc.status = format!("GPL export failed: {e}");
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
        NID_SYM_X if is_toggle => {
            doc.toggle_sym_x();
            SemanticOutcome::Ok
        }
        NID_SYM_Y if is_toggle => {
            doc.toggle_sym_y();
            SemanticOutcome::Ok
        }
        NID_TILE_PREVIEW if is_toggle => {
            doc.toggle_tile_preview();
            SemanticOutcome::Ok
        }
        NID_ONION_SKIN if is_toggle => {
            doc.toggle_onion_skin();
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.adjust_zoom(-1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN if is_click => {
            doc.adjust_zoom(1);
            SemanticOutcome::Ok
        }
        NID_FPS_8 if is_click => {
            doc.set_fps(8);
            SemanticOutcome::Ok
        }
        NID_FPS_12 if is_click => {
            doc.set_fps(12);
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.tool = Tool::from_index((id - NID_TOOL_BASE) as usize);
            doc.status = format!("Tool: {} ({})", doc.tool.name(), doc.tool.shortcut());
            SemanticOutcome::Ok
        }
        NID_PIXEL_PERFECT if is_toggle => {
            doc.toggle_pixel_perfect();
            SemanticOutcome::Ok
        }
        NID_FILL_SHAPES if is_toggle => {
            doc.toggle_fill_shapes();
            SemanticOutcome::Ok
        }
        NID_TOOL_MODE if is_click => {
            doc.cycle_tool_mode();
            SemanticOutcome::Ok
        }
        NID_SWAP_FG_BG if is_click => {
            doc.swap_fg_bg();
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_SLOTS as u32).contains(&id) && is_click => {
            let idx = (id - NID_SWATCH_BASE) as usize;
            if idx < doc.palette.len() {
                doc.set_swatch(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_IMPORT_PAL => match action {
            SemanticAction::SetValue(text) => {
                if let Err(e) = doc.import_palette_text(text) {
                    doc.status = format!("Palette import failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.import_palette_from_fs_or_cycle(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_HEX if is_click => {
            if let Err(e) = doc.export_hex_to_fs(fs) {
                doc.status = format!("HEX export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PAL if is_click => {
            if let Err(e) = doc.export_jasc_pal_to_fs(fs) {
                doc.status = format!("PAL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        id if (NID_SIZE_BASE..NID_SIZE_BASE + CANVAS_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let dim = CANVAS_PRESETS[(id - NID_SIZE_BASE) as usize];
            doc.resize_canvas(dim, dim);
            SemanticOutcome::Ok
        }
        NID_FLIP_H if is_click => {
            doc.flip_active_layer_h();
            SemanticOutcome::Ok
        }
        NID_FLIP_V if is_click => {
            doc.flip_active_layer_v();
            SemanticOutcome::Ok
        }
        NID_CLEAR_LAYER if is_click => {
            doc.clear_active_layer();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Project path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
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
        NID_ADD_BLANK_FRAME if is_click => {
            doc.insert_blank_frame();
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
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visible((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_FRAME_CELL_BASE..NID_FRAME_CELL_BASE + MAX_TIMELINE_COLS as u32).contains(&id)
            && is_click =>
        {
            let col = (id - NID_FRAME_CELL_BASE) as usize;
            let fidx = doc.timeline_scroll + col;
            if fidx < doc.frames.len() {
                doc.select_frame(fidx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_canvas_command(cmd) {
                Ok(_) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Canvas cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Invoke => {
                let (cx, cy) = doc.cursor_px;
                let col = doc.fg_color;
                doc.push_undo();
                doc.plot_pixel(cx, cy, col);
                doc.status = format!("Plotted pixel at ({cx},{cy})");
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
