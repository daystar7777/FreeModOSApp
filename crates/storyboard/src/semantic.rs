//! StoryBoard Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 65–70 labeled interactive controls (`<= 96` max nodes) with stable non-zero IDs,
//! strictly in-bounds rects inside `880x580`, editable text fields (`SetValue`), and direct
//! storyboard canvas sketching commands on `NID_CANVAS`.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{StoryboardDocument, MAX_BOARDS};
use crate::layout::{self, CANVAS_RECT, MAX_VISIBLE_BOARDS, STATUS_RECT};
use crate::model::{
    format_runtime_ds, AspectRatio, CameraMove, FocusField, ShotType, Tool, BRUSH_SIZES, SWATCHES,
    SWATCH_COUNT,
};

// Stable unique non-zero semantic node IDs
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_PDF: u32 = 13;
pub const NID_EXPORT_GIF: u32 = 14;
pub const NID_EXPORT_EDL: u32 = 15;
pub const NID_EXPORT_SHEET: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_GRID: u32 = 19;
pub const NID_ONION: u32 = 20;
pub const NID_ASPECT_BASE: u32 = 21; // 21..=23 (16:9, 2.39:1, 9:16)
pub const NID_RELOAD_DEMO: u32 = 24;
pub const NID_CLEAR_BOARD: u32 = 25;
pub const NID_PLAY_PAUSE: u32 = 26;

pub const NID_TOOL_BASE: u32 = 30; // 30..=36 (7 tools)
pub const NID_BRUSH_BASE: u32 = 37; // 37..=39 (2px, 4px, 8px)
pub const NID_SWATCH_BASE: u32 = 40; // 40..=47 (8 swatches)

pub const NID_SHOT_BASE: u32 = 50; // 50..=54 (WS, MS, CU, ECU, OTS)
pub const NID_CAM_BASE: u32 = 55; // 55..=60 (Static, Pan L, Pan R, Tilt Up, Zoom In, Dolly)
pub const NID_DUR_DEC: u32 = 61;
pub const NID_DUR_VAL: u32 = 62;
pub const NID_DUR_INC: u32 = 63;
pub const NID_LOOP: u32 = 64;
pub const NID_ACTION_INPUT: u32 = 65;
pub const NID_DIALOGUE_INPUT: u32 = 66;
pub const NID_PATH_INPUT: u32 = 67;

pub const NID_PREV_BOARD: u32 = 70;
pub const NID_NEXT_BOARD: u32 = 71;
pub const NID_ADD_BOARD: u32 = 72;
pub const NID_DUP_BOARD: u32 = 73;
pub const NID_MOVE_LEFT: u32 = 74;
pub const NID_MOVE_RIGHT: u32 = 75;
pub const NID_DEL_BOARD: u32 = 76;
pub const NID_STRIP_LEFT: u32 = 77;
pub const NID_STRIP_RIGHT: u32 = 78;
pub const NID_BOARD_CARD_BASE: u32 = 80; // 80..=85 (up to 6 visible board cards)

pub const NID_CANVAS: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Build the bounded (`<= 96` nodes, ~69 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &StoryboardDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let cur = doc.current();

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Storyboard", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.sboard.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.sboard.json)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export PDF 1.4 Sheet", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animatic GIF89a", true, false);
    tree.button(NID_EXPORT_EDL, layout::export_edl_rect(), "Export CMX 3600 EDL", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Contact Sheet", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.checkbox(NID_GRID, layout::grid_rect(), "Rule-of-Thirds Grid (G)", doc.rule_of_thirds, true);
    tree.checkbox(NID_ONION, layout::onion_rect(), "Onion Skin Prev Board (O)", doc.onion_skin, true);

    for (i, asp) in AspectRatio::ALL.iter().copied().enumerate() {
        let lbl = format!("Aspect Ratio {}", asp.label());
        tree.button(
            NID_ASPECT_BASE + i as u32,
            layout::aspect_rect(i),
            &lbl,
            true,
            doc.aspect == asp,
        );
    }

    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Dawn Signal Demo", true, false);
    tree.button(NID_CLEAR_BOARD, layout::clear_board_rect(), "Clear Current Board", true, false);
    let play_lbl = if doc.playing {
        "Pause Animatic (Space)"
    } else {
        "Play Animatic (Space)"
    };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Tool & Ink Rail (18 interactive controls)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(
            NID_TOOL_BASE + i as u32,
            layout::tool_rect(i),
            &lbl,
            true,
            doc.tool == tool,
        );
    }
    for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
        let lbl = format!("Brush Size {}px", sz);
        tree.button(
            NID_BRUSH_BASE + i as u32,
            layout::brush_size_rect(i),
            &lbl,
            true,
            doc.thickness_idx == i,
        );
    }
    for (i, sw) in SWATCHES.iter().enumerate() {
        let lbl = format!("Ink Swatch {}: {}", i + 1, sw.name);
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.color_idx as usize == i,
        );
    }

    // 3. Right Shot & Directing Inspector (18 interactive controls)
    for (i, st) in ShotType::ALL.iter().copied().enumerate() {
        let lbl = format!("Shot Type: {} ({})", st.code(), st.full_name());
        tree.button(
            NID_SHOT_BASE + i as u32,
            layout::shot_type_rect(i),
            &lbl,
            true,
            cur.shot_type == st,
        );
    }
    for (i, cm) in CameraMove::ALL.iter().copied().enumerate() {
        let lbl = format!("Camera Move: {}", cm.label());
        tree.button(
            NID_CAM_BASE + i as u32,
            layout::camera_move_rect(i),
            &lbl,
            true,
            cur.camera_move == cm,
        );
    }
    tree.button(
        NID_DUR_DEC,
        layout::duration_dec_rect(),
        "Decrease Duration (-0.5s)",
        cur.duration_ds > crate::model::MIN_DURATION_DS,
        false,
    );
    tree.textbox(
        NID_DUR_VAL,
        layout::duration_val_rect(),
        "Board Duration",
        &cur.duration_text(),
        false,
    );
    tree.button(
        NID_DUR_INC,
        layout::duration_inc_rect(),
        "Increase Duration (+0.5s)",
        cur.duration_ds < crate::model::MAX_DURATION_DS,
        false,
    );
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Animatic", doc.loop_playback, true);
    tree.textbox(
        NID_ACTION_INPUT,
        layout::action_input_rect(),
        "Action Notes",
        &cur.action,
        doc.focus == FocusField::Action,
    );
    tree.textbox(
        NID_DIALOGUE_INPUT,
        layout::dialogue_input_rect(),
        "Dialogue Notes",
        &cur.dialogue,
        doc.focus == FocusField::Dialogue,
    );
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Board Strip Timeline (9 buttons + up to 6 visible board cards)
    tree.button(NID_PREV_BOARD, layout::prev_board_rect(), "Previous Board", doc.boards.len() > 1, false);
    tree.button(NID_NEXT_BOARD, layout::next_board_rect(), "Next Board", doc.boards.len() > 1, false);
    tree.button(NID_ADD_BOARD, layout::add_board_rect(), "Add Blank Board", doc.boards.len() < MAX_BOARDS, false);
    tree.button(NID_DUP_BOARD, layout::dup_board_rect(), "Duplicate Board", doc.boards.len() < MAX_BOARDS, false);
    tree.button(NID_MOVE_LEFT, layout::move_left_rect(), "Move Board Left", doc.current_board > 0, false);
    tree.button(
        NID_MOVE_RIGHT,
        layout::move_right_rect(),
        "Move Board Right",
        doc.current_board + 1 < doc.boards.len(),
        false,
    );
    tree.button(NID_DEL_BOARD, layout::del_board_rect(), "Delete Board", doc.boards.len() > 1, false);
    tree.button(
        NID_STRIP_LEFT,
        layout::strip_scroll_left_rect(),
        "Scroll Strip Left",
        doc.strip_scroll > 0,
        false,
    );
    tree.button(
        NID_STRIP_RIGHT,
        layout::strip_scroll_right_rect(),
        "Scroll Strip Right",
        doc.strip_scroll + MAX_VISIBLE_BOARDS < doc.boards.len(),
        false,
    );

    let vis = doc.visible_board_count();
    for slot in 0..vis {
        let bidx = doc.strip_scroll + slot;
        let b = &doc.boards[bidx];
        let lbl = format!("Board #{:02} ({})", bidx + 1, b.shot_type.code());
        let val = format!(
            "{} | {} | {} strokes",
            b.camera_move.label(),
            b.duration_text(),
            b.strokes.len()
        );
        tree.list_item(
            NID_BOARD_CARD_BASE + slot as u32,
            layout::board_card_rect(slot),
            &lbl,
            &val,
            doc.current_board == bidx,
        );
    }

    // 5. Center Storyboard Canvas Document & Status Bar (2 nodes)
    let canvas_val = format!(
        "B{}/{} [{} {} {}] | {} | TRT {} | {} strokes | Grid:{} Onion:{}",
        doc.current_board + 1,
        doc.boards.len(),
        cur.shot_type.code(),
        cur.camera_move.label(),
        cur.duration_text(),
        doc.aspect.label(),
        format_runtime_ds(doc.total_duration_ds()),
        cur.strokes.len(),
        if doc.rule_of_thirds { "ON" } else { "OFF" },
        if doc.onion_skin { "ON" } else { "OFF" },
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "Storyboard Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `StoryboardDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut StoryboardDocument,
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
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GIF if is_click => {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_EDL if is_click => {
            if let Err(e) = doc.export_edl_to_fs(fs) {
                doc.status = format!("EDL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_sheet_to_fs(fs) {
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
        NID_GRID if is_toggle => {
            doc.toggle_rule_of_thirds();
            SemanticOutcome::Ok
        }
        NID_ONION if is_toggle => {
            doc.toggle_onion_skin();
            SemanticOutcome::Ok
        }
        id if (NID_ASPECT_BASE..NID_ASPECT_BASE + AspectRatio::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_aspect(AspectRatio::from_index((id - NID_ASPECT_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_CLEAR_BOARD if is_click => {
            doc.clear_current_board();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_BRUSH_BASE..NID_BRUSH_BASE + BRUSH_SIZES.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_thickness_idx((id - NID_BRUSH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SHOT_BASE..NID_SHOT_BASE + ShotType::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_shot_type(ShotType::from_index((id - NID_SHOT_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_CAM_BASE..NID_CAM_BASE + CameraMove::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_camera_move(CameraMove::from_index((id - NID_CAM_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_DUR_DEC if is_click => {
            doc.adjust_duration_ds(-5);
            SemanticOutcome::Ok
        }
        NID_DUR_INC if is_click => {
            doc.adjust_duration_ds(5);
            SemanticOutcome::Ok
        }
        NID_DUR_VAL => match action {
            SemanticAction::SetValue(v) => {
                if let Some(ds) = StoryboardDocument::parse_duration_str(v) {
                    doc.set_duration_ds(ds);
                    SemanticOutcome::Ok
                } else {
                    doc.status = format!("Invalid duration '{v}'");
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_duration_ds(5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_ACTION_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_action_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Action;
                doc.status = String::from("Editing Action note");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIALOGUE_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_dialogue_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Dialogue;
                doc.status = String::from("Editing Dialogue note");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Project path set to {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                doc.status = String::from("Editing Project File Path");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_BOARD if is_click => {
            doc.prev_board();
            SemanticOutcome::Ok
        }
        NID_NEXT_BOARD if is_click => {
            doc.next_board();
            SemanticOutcome::Ok
        }
        NID_ADD_BOARD if is_click => {
            doc.add_board();
            SemanticOutcome::Ok
        }
        NID_DUP_BOARD if is_click => {
            doc.duplicate_board();
            SemanticOutcome::Ok
        }
        NID_MOVE_LEFT if is_click => {
            doc.move_board_left();
            SemanticOutcome::Ok
        }
        NID_MOVE_RIGHT if is_click => {
            doc.move_board_right();
            SemanticOutcome::Ok
        }
        NID_DEL_BOARD if is_click => {
            doc.delete_board();
            SemanticOutcome::Ok
        }
        NID_STRIP_LEFT if is_click => {
            doc.scroll_strip(-1);
            SemanticOutcome::Ok
        }
        NID_STRIP_RIGHT if is_click => {
            doc.scroll_strip(1);
            SemanticOutcome::Ok
        }
        id if (NID_BOARD_CARD_BASE..NID_BOARD_CARD_BASE + MAX_VISIBLE_BOARDS as u32).contains(&id)
            && is_click =>
        {
            let slot = (id - NID_BOARD_CARD_BASE) as usize;
            let idx = doc.strip_scroll + slot;
            if idx < doc.boards.len() {
                doc.select_board(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) => match doc.apply_canvas_command(cmd) {
                Ok(_) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Canvas cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Focus | SemanticAction::Select => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
