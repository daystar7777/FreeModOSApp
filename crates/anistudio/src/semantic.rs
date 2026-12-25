//! AniStudio Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{AniDocument, FocusField, Tool, MAX_TIMELINE_COLS};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{swatch_name, LAYER_COUNT, SWATCH_COUNT};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_SVG: u32 = 14;
pub const NID_EXPORT_SHEET: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_DEL_SHAPE: u32 = 18;
pub const NID_ONION_SKIN: u32 = 19;
pub const NID_AUTO_TWEEN: u32 = 20;
pub const NID_FPS_6: u32 = 21;
pub const NID_FPS_12: u32 = 22;
pub const NID_FPS_24: u32 = 23;
pub const NID_LOOP: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_TOOL_BASE: u32 = 30; // 30..=36 (7 tools)
pub const NID_FILL_TOGGLE: u32 = 37;
pub const NID_SWATCH_BASE: u32 = 40; // 40..=47 (8 swatches)
pub const NID_STROKE_DOWN: u32 = 48;
pub const NID_STROKE_UP: u32 = 49;
pub const NID_STAR_MODE: u32 = 50;
pub const NID_ADD_SHAPE: u32 = 51;

pub const NID_SEL_INFO: u32 = 55;
pub const NID_DUP_SHAPE: u32 = 56;
pub const NID_FRONT_SHAPE: u32 = 57;
pub const NID_BACK_SHAPE: u32 = 58;
pub const NID_RESET_DEMO: u32 = 59;
pub const NID_CLEAR_CELL: u32 = 60;
pub const NID_PATH_INPUT: u32 = 61;

pub const NID_FIRST_FRAME: u32 = 65;
pub const NID_PREV_FRAME: u32 = 66;
pub const NID_NEXT_FRAME: u32 = 67;
pub const NID_LAST_FRAME: u32 = 68;
pub const NID_ADD_BLANK_FRAME: u32 = 69;
pub const NID_DUP_FRAME: u32 = 70;
pub const NID_DEL_FRAME: u32 = 71;
pub const NID_TIMELINE_PREV_PAGE: u32 = 72;
pub const NID_TIMELINE_NEXT_PAGE: u32 = 73;

pub const NID_LAYER_VIS_BASE: u32 = 75; // 75..=77
pub const NID_LAYER_SEL_BASE: u32 = 80; // 80..=82
pub const NID_FRAME_CELL_BASE: u32 = 90; // 90..=105 (up to 16 visible frame cells on active layer)

pub const NID_STAGE: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Compute how many frame columns are visible in the current timeline viewport.
pub fn visible_timeline_cols(doc: &AniDocument) -> usize {
    doc.frames
        .len()
        .saturating_sub(doc.timeline_scroll)
        .min(MAX_TIMELINE_COLS)
}

/// Build the complete bounded (`<= 96` nodes, 60+ interactive labeled controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &AniDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

    // 1. Top Toolbar (16 interactive nodes)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Project", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.ani.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.ani.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Animated SVG", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Spritesheet", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DEL_SHAPE, layout::del_shape_rect(), "Delete Shape", has_sel, false);

    tree.checkbox(NID_ONION_SKIN, layout::onion_rect(), "Onion Skinning (O)", doc.onion_skin, true);
    tree.button(NID_AUTO_TWEEN, layout::tween_rect(), "Auto Tween", doc.frames.len() >= 2, false);

    tree.button(NID_FPS_6, layout::fps6_rect(), "6 FPS", true, doc.fps == 6);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);
    tree.button(NID_FPS_24, layout::fps24_rect(), "24 FPS", true, doc.fps == 24);

    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    let play_lbl = if doc.playing { "Pause Animation (Space)" } else { "Play Animation (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Tool Rail (20 interactive nodes)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(NID_FILL_TOGGLE, layout::fill_toggle_rect(), "Fill Shapes", doc.fill_enabled, true);

    for i in 0..SWATCH_COUNT {
        let lbl = format!("Color Swatch: {}", swatch_name(i));
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.swatch_idx == i,
        );
    }
    tree.button(
        NID_STROKE_DOWN,
        layout::stroke_down_rect(),
        "Decrease Stroke Width",
        doc.stroke_width > 1.0,
        false,
    );
    tree.button(
        NID_STROKE_UP,
        layout::stroke_up_rect(),
        "Increase Stroke Width",
        doc.stroke_width < 12.0,
        false,
    );
    tree.button(
        NID_STAR_MODE,
        layout::star_mode_rect(),
        if doc.star_mode { "Shape: 5-Point Star" } else { "Shape: Hexagon" },
        true,
        doc.star_mode,
    );
    let add_lbl = format!("Add {} Shape", doc.tool.name());
    tree.button(NID_ADD_SHAPE, layout::add_shape_rect(), &add_lbl, true, false);

    // 3. Right Inspector (6 interactive + 1 info label)
    let sel_val = if let Some(sh) = doc.selected_shape() {
        let bb = sh.bbox();
        format!(
            "{} #{} ({},{}) {}x{} W:{}px",
            sh.kind.type_name(),
            sh.id,
            bb.min_x as i32,
            bb.min_y as i32,
            bb.width() as i32,
            bb.height() as i32,
            sh.stroke_width as i32
        )
    } else {
        format!(
            "Frame {}/{} | Layer: {} | {} objs",
            doc.current_frame + 1,
            doc.frames.len(),
            doc.layers[doc.active_layer].name,
            doc.total_shapes_in_current_frame()
        )
    };
    tree.label_val(NID_SEL_INFO, layout::sel_info_rect(), "Selection", &sel_val);
    tree.button(NID_DUP_SHAPE, layout::dup_shape_rect(), "Duplicate Shape", has_sel, false);
    tree.button(NID_FRONT_SHAPE, layout::front_shape_rect(), "Bring Shape to Front", has_sel, false);
    tree.button(NID_BACK_SHAPE, layout::back_shape_rect(), "Send Shape to Back", has_sel, false);
    tree.button(NID_RESET_DEMO, layout::reset_demo_rect(), "Reset 12-Frame Demo", true, false);
    tree.button(NID_CLEAR_CELL, layout::clear_cell_rect(), "Clear Active Layer Cell", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Multi-Layer Timeline Controls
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
    tree.button(NID_DUP_FRAME, layout::dup_frame_rect(), "Duplicate Frame (F6)", true, false);
    tree.button(NID_DEL_FRAME, layout::del_frame_rect(), "Delete Frame", true, false);
    tree.button(
        NID_TIMELINE_PREV_PAGE,
        layout::timeline_prev_page_rect(),
        "Timeline Previous Page",
        doc.timeline_scroll > 0,
        false,
    );
    tree.button(
        NID_TIMELINE_NEXT_PAGE,
        layout::timeline_next_page_rect(),
        "Timeline Next Page",
        doc.timeline_scroll + MAX_TIMELINE_COLS < doc.frames.len(),
        false,
    );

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
        let cnt = doc.frames[doc.current_frame].layers[li].len();
        let val = format!("{cnt} objs{}", if lm.visible { "" } else { " (hidden)" });
        tree.list_item(
            NID_LAYER_SEL_BASE + li as u32,
            layout::layer_select_rect(li),
            &lm.name,
            &val,
            doc.active_layer == li,
        );
    }

    // Active layer's visible frame cells (up to 16)
    let vis_cols = visible_timeline_cols(doc);
    for col in 0..vis_cols {
        let fidx = doc.timeline_scroll + col;
        let lbl = format!("Frame {}", fidx + 1);
        let cnt = doc.frames[fidx].layers[doc.active_layer].len();
        let val = format!("{cnt} objs");
        tree.list_item(
            NID_FRAME_CELL_BASE + col as u32,
            layout::frame_cell_rect(doc.active_layer, col),
            &lbl,
            &val,
            doc.current_frame == fidx,
        );
    }

    // 5. Center Stage Document & Status Bar
    let stage_val = format!(
        "{}x{} | F{}/{} | {} FPS | Onion:{} | Tool:{} | Layer:{}",
        doc.width,
        doc.height,
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        if doc.onion_skin { "ON" } else { "OFF" },
        doc.tool.name(),
        doc.layers[doc.active_layer].name
    );
    tree.document(
        NID_STAGE,
        VIEWPORT_RECT,
        "Animation Stage",
        &stage_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `AniDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut AniDocument,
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
        NID_EXPORT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Spritesheet export failed: {e}");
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
        NID_DEL_SHAPE if is_click => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_ONION_SKIN if is_toggle => {
            doc.toggle_onion_skin();
            SemanticOutcome::Ok
        }
        NID_AUTO_TWEEN if is_click => {
            doc.auto_tween();
            SemanticOutcome::Ok
        }
        NID_FPS_6 if is_click => {
            doc.set_fps(6);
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
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.tool = Tool::from_index((id - NID_TOOL_BASE) as usize);
            doc.status = format!("Tool: {}", doc.tool.name());
            SemanticOutcome::Ok
        }
        NID_FILL_TOGGLE if is_toggle => {
            doc.toggle_fill();
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id) && is_click => {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_STROKE_DOWN if is_click => {
            doc.adjust_stroke_width(-1.0);
            SemanticOutcome::Ok
        }
        NID_STROKE_UP if is_click => {
            doc.adjust_stroke_width(1.0);
            SemanticOutcome::Ok
        }
        NID_STAR_MODE if is_click => {
            doc.toggle_star_mode();
            SemanticOutcome::Ok
        }
        NID_ADD_SHAPE if is_click => {
            doc.add_quick_shape();
            SemanticOutcome::Ok
        }
        NID_DUP_SHAPE if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_FRONT_SHAPE if is_click => {
            doc.bring_to_front();
            SemanticOutcome::Ok
        }
        NID_BACK_SHAPE if is_click => {
            doc.send_to_back();
            SemanticOutcome::Ok
        }
        NID_RESET_DEMO if is_click => {
            doc.load_showcase_animation();
            SemanticOutcome::Ok
        }
        NID_CLEAR_CELL if is_click => {
            doc.clear_active_cell();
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
        NID_TIMELINE_PREV_PAGE if is_click => {
            doc.scroll_timeline(-4);
            SemanticOutcome::Ok
        }
        NID_TIMELINE_NEXT_PAGE if is_click => {
            doc.scroll_timeline(4);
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
        NID_STAGE => match action {
            SemanticAction::Invoke => {
                doc.add_quick_shape();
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
