//! RefBoard — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 55 nodes (54 labeled interactive controls, strictly `<= 96` max nodes),
//! full keyboard/text `SetValue` support for sticky notes and paths, and canvas
//! automation commands on `NID_CANVAS`.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{scale_step_down, scale_step_up, RefBoardDoc};
use crate::layout::{self, CANVAS_RECT, STATUS_RECT};
use crate::model::{FocusField, Tool, MAX_CARD_SCALE, MIN_CARD_SCALE, PALETTE_SLOTS, ZOOM_STEPS};

// Stable unique non-zero semantic node IDs
pub const NID_ADD_IMG: u32 = 10;
pub const NID_ADD_NOTE: u32 = 11;
pub const NID_ADD_STUDY: u32 = 12;
pub const NID_SAVE: u32 = 13;
pub const NID_LOAD: u32 = 14;
pub const NID_EXPORT_PNG: u32 = 15;
pub const NID_EXPORT_GPL: u32 = 16;
pub const NID_EXPORT_HEX: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_REDO: u32 = 19;
pub const NID_TOOL_SELECT: u32 = 20;
pub const NID_TOOL_EYEDROPPER: u32 = 21;
pub const NID_GRAY_GLOBAL: u32 = 22;
pub const NID_ARRANGE_GRID: u32 = 23;
pub const NID_ARRANGE_ROW: u32 = 24;
pub const NID_FOCUS_SEL: u32 = 25;
pub const NID_CENTER_CANVAS: u32 = 26;
pub const NID_ZOOM_OUT: u32 = 27;
pub const NID_ZOOM_CYCLE: u32 = 28;
pub const NID_ZOOM_IN: u32 = 29;

pub const NID_CARD_SCALE_DOWN: u32 = 30;
pub const NID_CARD_SCALE_RESET: u32 = 31;
pub const NID_CARD_SCALE_UP: u32 = 32;
pub const NID_CARD_FLIP_H: u32 = 33;
pub const NID_CARD_FLIP_V: u32 = 34;
pub const NID_CARD_GRAY: u32 = 35;
pub const NID_CARD_FRONT: u32 = 36;
pub const NID_CARD_LOCK: u32 = 37;
pub const NID_CARD_DELETE: u32 = 38;
pub const NID_ZOOM_PRESET_BASE: u32 = 40; // 40..=44 (50%, 75%, 100%, 125%, 150%)

pub const NID_NOTE_INPUT: u32 = 50;
pub const NID_PIN_COLOR: u32 = 51;
pub const NID_RESET_SHOWCASE: u32 = 52;
pub const NID_CARD_ITEM_BASE: u32 = 54; // 54..=58 (up to 5 visible card rows)
pub const NID_PATH_INPUT: u32 = 60;

pub const NID_EXTRACT_PALETTE: u32 = 62;
pub const NID_SORT_PALETTE: u32 = 63;
pub const NID_PALETTE_SLOT_BASE: u32 = 64; // 64..=71 (8 palette swatches)

pub const NID_CANVAS: u32 = 80;
pub const NID_STATUS: u32 = 81;

/// Build the bounded (`<= 96` nodes, ~55 controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &RefBoardDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (20 interactive controls)
    tree.button(NID_ADD_IMG, layout::add_img_rect(), "Import Image from /home", true, false);
    tree.button(NID_ADD_NOTE, layout::add_note_rect(), "Add Sticky Note Card", true, false);
    tree.button(NID_ADD_STUDY, layout::add_study_rect(), "Add Built-in Study Card", true, false);
    tree.button(NID_SAVE, layout::save_rect(), "Save Board (.refboard.json)", true, false);
    tree.button(NID_LOAD, layout::load_rect(), "Load Board (.refboard.json)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Flattened Moodboard PNG", true, false);
    tree.button(NID_EXPORT_GPL, layout::export_gpl_rect(), "Export GIMP Palette (.gpl)", true, false);
    tree.button(NID_EXPORT_HEX, layout::export_hex_rect(), "Export Hex Palette (.hex)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(
        NID_TOOL_SELECT,
        layout::tool_select_rect(),
        "Tool: Select & Pan",
        true,
        doc.tool == Tool::Select,
    );
    tree.button(
        NID_TOOL_EYEDROPPER,
        layout::tool_pick_rect(),
        "Tool: Eyedropper Sampler (I)",
        true,
        doc.tool == Tool::Eyedropper,
    );
    tree.checkbox(
        NID_GRAY_GLOBAL,
        layout::global_gray_rect(),
        "Global Grayscale Value-Check (Shift+G)",
        doc.global_grayscale,
        true,
    );
    tree.button(NID_ARRANGE_GRID, layout::arrange_grid_rect(), "Auto-Arrange: Pack Grid", !doc.cards.is_empty(), false);
    tree.button(NID_ARRANGE_ROW, layout::arrange_row_rect(), "Auto-Arrange: Row Strip", !doc.cards.is_empty(), false);
    tree.button(NID_FOCUS_SEL, layout::focus_sel_rect(), "Focus Selected Card (F)", doc.selected_card().is_some(), false);
    tree.button(NID_CENTER_CANVAS, layout::center_canvas_rect(), "Center Canvas (Home)", true, false);
    tree.button(
        NID_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        doc.zoom_pct > ZOOM_STEPS[0],
        false,
    );
    let zoom_lbl = format!("Canvas Zoom: {}%", doc.zoom_pct);
    tree.button(NID_ZOOM_CYCLE, layout::zoom_cycle_rect(), &zoom_lbl, true, false);
    tree.button(
        NID_ZOOM_IN,
        layout::zoom_in_rect(),
        "Zoom In",
        doc.zoom_pct < ZOOM_STEPS[ZOOM_STEPS.len() - 1],
        false,
    );

    // 2. Right Inspector — Selected Card Controls & Zoom Presets (14 interactive controls)
    let sel = doc.selected_card();
    let has_sel = sel.is_some();
    let unlocked = sel.map(|c| !c.locked).unwrap_or(false);
    let cur_scale = sel.map(|c| c.scale_pct).unwrap_or(100);
    let flip_h = sel.map(|c| c.flip_h).unwrap_or(false);
    let flip_v = sel.map(|c| c.flip_v).unwrap_or(false);
    let card_gray = sel.map(|c| c.grayscale).unwrap_or(false);
    let card_locked = sel.map(|c| c.locked).unwrap_or(false);

    tree.button(
        NID_CARD_SCALE_DOWN,
        layout::card_scale_down_rect(),
        "Scale Selected Card Down (-)",
        unlocked && cur_scale > MIN_CARD_SCALE,
        false,
    );
    let scale_lbl = format!("Card Scale Reset ({cur_scale}%)");
    tree.button(NID_CARD_SCALE_RESET, layout::card_scale_reset_rect(), &scale_lbl, unlocked, cur_scale == 100);
    tree.button(
        NID_CARD_SCALE_UP,
        layout::card_scale_up_rect(),
        "Scale Selected Card Up (+)",
        unlocked && cur_scale < MAX_CARD_SCALE,
        false,
    );
    tree.checkbox(NID_CARD_FLIP_H, layout::card_flip_h_rect(), "Flip Card Horizontal (H)", flip_h, unlocked);
    tree.checkbox(NID_CARD_FLIP_V, layout::card_flip_v_rect(), "Flip Card Vertical (V)", flip_v, unlocked);
    tree.checkbox(NID_CARD_GRAY, layout::card_gray_rect(), "Card Grayscale Value-Check (G)", card_gray, unlocked);
    tree.button(NID_CARD_FRONT, layout::card_front_rect(), "Bring Card to Front (B)", has_sel, false);
    tree.checkbox(NID_CARD_LOCK, layout::card_lock_rect(), "Lock Selected Card (L)", card_locked, has_sel);
    tree.button(NID_CARD_DELETE, layout::card_delete_rect(), "Delete Selected Card (Del)", unlocked, false);

    for (i, &pct) in ZOOM_STEPS.iter().enumerate() {
        let lbl = format!("Zoom {pct}%");
        tree.button(
            NID_ZOOM_PRESET_BASE + i as u32,
            layout::zoom_preset_rect(i),
            &lbl,
            true,
            doc.zoom_pct == pct,
        );
    }

    // 3. Right Inspector — Sticky Note Editor, Sample Pin, Card List, Path Input
    tree.textbox(
        NID_NOTE_INPUT,
        layout::note_input_rect(),
        "Sticky Note Text",
        doc.active_note_text(),
        doc.focus == FocusField::NoteText,
    );
    let pin_lbl = format!(
        "Pin Sampled #{:02X}{:02X}{:02X} to Slot {}",
        doc.sampled_rgb.0,
        doc.sampled_rgb.1,
        doc.sampled_rgb.2,
        doc.active_swatch + 1
    );
    tree.button(NID_PIN_COLOR, layout::pin_color_rect(), &pin_lbl, true, false);
    tree.button(
        NID_RESET_SHOWCASE,
        layout::reset_showcase_rect(),
        "Reload 5-Card Showcase Board",
        true,
        false,
    );

    let vis_indices = doc.visible_card_list_indices();
    for (row, &ci) in vis_indices.iter().enumerate() {
        let card = &doc.cards[ci];
        let val = if let Some(txt) = card.note_text() {
            format!("Note {}% | {}", card.scale_pct, txt)
        } else {
            format!(
                "{}x{} {}%{}{}{}{}",
                card.base_w,
                card.base_h,
                card.scale_pct,
                if card.flip_h { " H" } else { "" },
                if card.flip_v { " V" } else { "" },
                if card.grayscale { " G" } else { "" },
                if card.locked { " [L]" } else { "" },
            )
        };
        tree.list_item(
            NID_CARD_ITEM_BASE + row as u32,
            layout::card_list_item_rect(row),
            &card.title,
            &val,
            doc.selected_id == Some(card.id),
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Board / Image File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom 8-Color Board Palette Bar (10 interactive controls)
    tree.button(
        NID_EXTRACT_PALETTE,
        layout::extract_palette_rect(),
        "Auto-Extract 8-Color Board Palette",
        true,
        false,
    );
    tree.button(
        NID_SORT_PALETTE,
        layout::sort_palette_rect(),
        "Sort Palette by Luminance Value",
        true,
        false,
    );
    for i in 0..PALETTE_SLOTS {
        let sw = &doc.palette[i];
        let lbl = format!("Palette Slot {}: {}", i + 1, sw.hex_upper());
        tree.button(
            NID_PALETTE_SLOT_BASE + i as u32,
            layout::palette_slot_rect(i),
            &lbl,
            true,
            doc.active_swatch == i,
        );
    }

    // 5. Infinite Reference Canvas Document & Status Bar
    let sel_name = sel.map(|c| c.title.as_str()).unwrap_or("None");
    let canvas_val = format!(
        "{} cards | Zoom {}% | Cam ({},{}) | GrayAll:{} | Tool:{} | Sel:{}",
        doc.cards.len(),
        doc.zoom_pct,
        doc.cam_x,
        doc.cam_y,
        if doc.global_grayscale { "ON" } else { "OFF" },
        doc.tool.name(),
        sel_name,
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "Infinite Reference Moodboard Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `RefBoardDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut RefBoardDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_ADD_IMG if is_click => {
            if let Err(e) = doc.add_image_from_fs(fs, None) {
                doc.status = format!("Import image: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_ADD_NOTE if is_click => {
            doc.add_sticky_note(None);
            SemanticOutcome::Ok
        }
        NID_ADD_STUDY if is_click => {
            doc.add_study_card(None);
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_board_json(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_board_json(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_moodboard_png(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GPL if is_click => {
            if let Err(e) = doc.export_palette_gpl_to_fs(fs) {
                doc.status = format!("GPL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_HEX if is_click => {
            if let Err(e) = doc.export_palette_hex_to_fs(fs) {
                doc.status = format!("HEX export failed: {e}");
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
        NID_TOOL_SELECT if is_click => {
            doc.set_tool(Tool::Select);
            SemanticOutcome::Ok
        }
        NID_TOOL_EYEDROPPER if is_click => {
            doc.set_tool(Tool::Eyedropper);
            SemanticOutcome::Ok
        }
        NID_GRAY_GLOBAL if is_toggle => {
            doc.toggle_global_grayscale();
            SemanticOutcome::Ok
        }
        NID_ARRANGE_GRID if is_click => {
            doc.arrange_pack_grid();
            SemanticOutcome::Ok
        }
        NID_ARRANGE_ROW if is_click => {
            doc.arrange_row_strip();
            SemanticOutcome::Ok
        }
        NID_FOCUS_SEL if is_click => {
            doc.focus_selected();
            SemanticOutcome::Ok
        }
        NID_CENTER_CANVAS if is_click => {
            doc.center_canvas();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.zoom_step(-1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_CYCLE if is_click => {
            doc.cycle_zoom();
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN if is_click => {
            doc.zoom_step(1);
            SemanticOutcome::Ok
        }
        NID_CARD_SCALE_DOWN if is_click => {
            doc.scale_selected_by(scale_step_down());
            SemanticOutcome::Ok
        }
        NID_CARD_SCALE_RESET if is_click => {
            doc.reset_selected_scale();
            SemanticOutcome::Ok
        }
        NID_CARD_SCALE_UP if is_click => {
            doc.scale_selected_by(scale_step_up());
            SemanticOutcome::Ok
        }
        NID_CARD_FLIP_H if is_toggle => {
            doc.toggle_flip_h();
            SemanticOutcome::Ok
        }
        NID_CARD_FLIP_V if is_toggle => {
            doc.toggle_flip_v();
            SemanticOutcome::Ok
        }
        NID_CARD_GRAY if is_toggle => {
            doc.toggle_card_grayscale();
            SemanticOutcome::Ok
        }
        NID_CARD_FRONT if is_click => {
            doc.bring_selected_to_front();
            SemanticOutcome::Ok
        }
        NID_CARD_LOCK if is_toggle => {
            doc.toggle_card_lock();
            SemanticOutcome::Ok
        }
        NID_CARD_DELETE if is_click => {
            doc.delete_selected_card();
            SemanticOutcome::Ok
        }
        n if (NID_ZOOM_PRESET_BASE..NID_ZOOM_PRESET_BASE + ZOOM_STEPS.len() as u32).contains(&n)
            && is_click =>
        {
            let idx = (n - NID_ZOOM_PRESET_BASE) as usize;
            doc.set_zoom_pct(ZOOM_STEPS[idx]);
            SemanticOutcome::Ok
        }
        NID_NOTE_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.set_active_note_text(val);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::NoteText;
                doc.status = String::from("Editing sticky note text");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PIN_COLOR if is_click => {
            doc.pin_sampled_to_active_slot();
            SemanticOutcome::Ok
        }
        NID_RESET_SHOWCASE if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        n if (NID_CARD_ITEM_BASE..NID_CARD_ITEM_BASE + layout::MAX_VISIBLE_CARD_LIST as u32)
            .contains(&n) =>
        {
            let row = (n - NID_CARD_ITEM_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    if doc.select_visible_list_row(row) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::SetValue(val) => {
                    if doc.select_visible_list_row(row) {
                        if doc.selected_card().map(|c| c.is_note()).unwrap_or(false) {
                            doc.set_active_note_text(val);
                            SemanticOutcome::Ok
                        } else {
                            SemanticOutcome::Unsupported
                        }
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                doc.status = String::from("Editing file path");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXTRACT_PALETTE if is_click => {
            doc.auto_extract_palette();
            SemanticOutcome::Ok
        }
        NID_SORT_PALETTE if is_click => {
            doc.sort_palette_by_luma();
            SemanticOutcome::Ok
        }
        n if (NID_PALETTE_SLOT_BASE..NID_PALETTE_SLOT_BASE + PALETTE_SLOTS as u32).contains(&n)
            && is_click =>
        {
            let idx = (n - NID_PALETTE_SLOT_BASE) as usize;
            doc.select_swatch(idx);
            SemanticOutcome::Ok
        }
        NID_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => apply_canvas_command(doc, cmd),
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

/// Optional zero-coordinate automation commands via `SetValue` on `NID_CANVAS`:
/// - `pan <dx> <dy>`
/// - `move <x> <y>`
/// - `pick <screen_x> <screen_y>`
/// - `zoom <50|75|100|125|150>`
/// - `note <text>`
fn apply_canvas_command(doc: &mut RefBoardDoc, cmd: &str) -> SemanticOutcome {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix("note ") {
        doc.set_active_note_text(rest);
        return SemanticOutcome::Ok;
    }
    let mut parts = trimmed.split_whitespace();
    let Some(op) = parts.next() else {
        return SemanticOutcome::Unsupported;
    };
    match op {
        "pan" => {
            let (Some(dx), Some(dy)) = (
                parts.next().and_then(|s| s.parse::<i32>().ok()),
                parts.next().and_then(|s| s.parse::<i32>().ok()),
            ) else {
                return SemanticOutcome::Unsupported;
            };
            doc.pan_by(dx, dy);
            SemanticOutcome::Ok
        }
        "move" => {
            let (Some(x), Some(y)) = (
                parts.next().and_then(|s| s.parse::<i32>().ok()),
                parts.next().and_then(|s| s.parse::<i32>().ok()),
            ) else {
                return SemanticOutcome::Unsupported;
            };
            doc.move_selected_to(x, y);
            SemanticOutcome::Ok
        }
        "pick" => {
            let (Some(sx), Some(sy)) = (
                parts.next().and_then(|s| s.parse::<i32>().ok()),
                parts.next().and_then(|s| s.parse::<i32>().ok()),
            ) else {
                return SemanticOutcome::Unsupported;
            };
            doc.sample_pixel_at_screen(sx, sy);
            SemanticOutcome::Ok
        }
        "zoom" => {
            let Some(pct) = parts.next().and_then(|s| s.parse::<i32>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_zoom_pct(pct);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}
