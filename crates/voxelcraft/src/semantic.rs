//! VoxelCraft — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 60 labeled interactive controls (`62` total nodes, strictly `<= 96`) plus
//! direct 3D viewport sculpting commands on `NID_VIEWPORT`.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::VoxelDocument;
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{FocusField, GRID_DIM, PALETTE_LEN, Pitch, Preset, Tool, Zoom};

// Stable unique non-zero semantic node IDs
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_EXPORT_VOX: u32 = 12;
pub const NID_EXPORT_OBJ: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_SYM_X: u32 = 17;
pub const NID_SYM_Z: u32 = 18;
pub const NID_GRID: u32 = 19;
pub const NID_SLICE_GUIDE: u32 = 20;
pub const NID_AO_SHADING: u32 = 21;
pub const NID_YAW_LEFT: u32 = 22;
pub const NID_YAW_RIGHT: u32 = 23;
pub const NID_PITCH_LOW: u32 = 24;
pub const NID_PITCH_ISO: u32 = 25;
pub const NID_PITCH_TOP: u32 = 26;
pub const NID_ZOOM_1X: u32 = 27;
pub const NID_ZOOM_2X: u32 = 28;

pub const NID_TOOL_BASE: u32 = 30; // 30..=35 (6 voxel tools)
pub const NID_SLICE_DEC: u32 = 36;
pub const NID_SLICE_INC: u32 = 37;
pub const NID_SWATCH_BASE: u32 = 40; // 40..=55 (16 curated swatches)
pub const NID_ROTATE_MODEL: u32 = 56;
pub const NID_FLIP_X: u32 = 57;
pub const NID_FLIP_Z: u32 = 58;
pub const NID_CLEAR_GRID: u32 = 59;
pub const NID_RESET_CAM: u32 = 60;

pub const NID_PRESET_BASE: u32 = 64; // 64..=67 (4 showcase presets)
pub const NID_PATH_INPUT: u32 = 70;
pub const NID_INSP_EXPORT_VOX: u32 = 71;
pub const NID_INSP_IMPORT_VOX: u32 = 72;
pub const NID_INSP_EXPORT_OBJ: u32 = 73;
pub const NID_INSP_EXPORT_PNG: u32 = 74;
pub const NID_INSP_SAVE_JSON: u32 = 75;
pub const NID_INSP_LOAD_JSON: u32 = 76;

pub const NID_VIEWPORT: u32 = 90;
pub const NID_STATS: u32 = 91;
pub const NID_STATUS: u32 = 92;

/// Build the bounded (`<= 96` nodes, 60 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &VoxelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (19 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.voxel.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.voxel.json)", true, false);
    tree.button(NID_EXPORT_VOX, layout::export_vox_rect(), "Export MagicaVoxel (.vox)", true, false);
    tree.button(NID_EXPORT_OBJ, layout::export_obj_rect(), "Export Wavefront (.obj+.mtl)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Render PNG (.png)", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.checkbox(NID_SYM_X, layout::sym_x_rect(), "Mirror X Symmetry (M)", doc.sym_x, true);
    tree.checkbox(NID_SYM_Z, layout::sym_z_rect(), "Mirror Z Symmetry (N)", doc.sym_z, true);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Ground Grid Overlay", doc.show_grid, true);
    tree.checkbox(
        NID_SLICE_GUIDE,
        layout::slice_guide_rect(),
        "Y-Slice Guide Plane",
        doc.show_slice_guide,
        true,
    );
    tree.checkbox(
        NID_AO_SHADING,
        layout::ao_rect(),
        "Face AO & Sun Shading",
        doc.ao_shading,
        true,
    );

    tree.button(NID_YAW_LEFT, layout::yaw_left_rect(), "Orbit Yaw Left 45 deg (Q)", true, false);
    tree.button(NID_YAW_RIGHT, layout::yaw_right_rect(), "Orbit Yaw Right 45 deg (E)", true, false);
    tree.button(NID_PITCH_LOW, layout::pitch_low_rect(), "Camera Pitch: Low", true, doc.pitch == Pitch::Low);
    tree.button(NID_PITCH_ISO, layout::pitch_iso_rect(), "Camera Pitch: Iso", true, doc.pitch == Pitch::Iso);
    tree.button(NID_PITCH_TOP, layout::pitch_top_rect(), "Camera Pitch: Top-Down", true, doc.pitch == Pitch::TopDown);
    tree.button(NID_ZOOM_1X, layout::zoom_1x_rect(), "Zoom 1x", true, doc.zoom == Zoom::X1);
    tree.button(NID_ZOOM_2X, layout::zoom_2x_rect(), "Zoom 2x", true, doc.zoom == Zoom::X2);

    // 2. Left Tool & Palette Rail (29 interactive controls)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.button(
        NID_SLICE_DEC,
        layout::slice_dec_rect(),
        "Decrease Y-Slice Height (S)",
        doc.y_slice > 0,
        false,
    );
    tree.button(
        NID_SLICE_INC,
        layout::slice_inc_rect(),
        "Increase Y-Slice Height (W)",
        (doc.y_slice as usize) + 1 < GRID_DIM,
        false,
    );

    for i in 0..PALETTE_LEN {
        let sw = doc.palette[i];
        let lbl = format!("Swatch {}: {} (#{})", i + 1, sw.name, sw.hex_string());
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.active_swatch == i,
        );
    }

    tree.button(NID_ROTATE_MODEL, layout::rotate_model_rect(), "Rotate Model 90 deg Y", true, false);
    tree.button(NID_FLIP_X, layout::flip_x_rect(), "Flip Model X", true, false);
    tree.button(NID_FLIP_Z, layout::flip_z_rect(), "Flip Model Z", true, false);
    tree.button(NID_CLEAR_GRID, layout::clear_grid_rect(), "Clear Voxel Grid", true, false);
    tree.button(NID_RESET_CAM, layout::reset_cam_rect(), "Reset 3D Camera", true, false);

    // 3. Right Inspector (11 interactive controls + 1 scene stats label)
    let stats_val = format!(
        "{} vox | {} faces | Yaw {} | {} | {} | Y={}",
        doc.cached_voxel_count,
        doc.cached_exposed_faces,
        doc.yaw_degrees(),
        doc.pitch.label(),
        doc.zoom.label(),
        doc.y_slice
    );
    tree.label_val(NID_STATS, layout::stats_card_rect(), "Scene & Camera", &stats_val);

    for (i, preset) in Preset::ALL.iter().copied().enumerate() {
        let lbl = format!("Preset: {}", preset.name());
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.active_preset == preset,
        );
    }

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project Path (.voxel.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_INSP_EXPORT_VOX, layout::insp_export_vox_rect(), "Export /home/model.vox", true, false);
    tree.button(NID_INSP_IMPORT_VOX, layout::insp_import_vox_rect(), "Import /home/model.vox", true, false);
    tree.button(NID_INSP_EXPORT_OBJ, layout::insp_export_obj_rect(), "Export /home/model.obj + .mtl", true, false);
    tree.button(NID_INSP_EXPORT_PNG, layout::insp_export_png_rect(), "Export /home/voxel_render.png", true, false);
    tree.button(NID_INSP_SAVE_JSON, layout::insp_save_json_rect(), "Save .voxel.json Project", true, false);
    tree.button(NID_INSP_LOAD_JSON, layout::insp_load_json_rect(), "Load .voxel.json Project", true, false);

    // 4. Center 3D Voxel Viewport & Status Bar (1 interactive document + 1 status label)
    let vp_val = format!(
        "16x16x16 | {} vox | Tool:{} | Swatch:#{} | Yaw:{} | Y:{}",
        doc.cached_voxel_count,
        doc.tool.name(),
        doc.active_color_u8(),
        doc.yaw_degrees(),
        doc.y_slice
    );
    tree.document(
        NID_VIEWPORT,
        VIEWPORT_RECT,
        "3D Voxel Viewport (16x16x16)",
        &vp_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` command onto `VoxelDocument` + `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut VoxelDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(
        action,
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select
    );

    match node_id {
        NID_SAVE | NID_INSP_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD | NID_INSP_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_VOX | NID_INSP_EXPORT_VOX if is_click => {
            if let Err(e) = doc.export_vox_to_fs(fs) {
                doc.status = format!(".vox export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_INSP_IMPORT_VOX if is_click => {
            if let Err(e) = doc.import_vox_from_fs(fs) {
                doc.status = format!(".vox import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_OBJ | NID_INSP_EXPORT_OBJ if is_click => {
            if let Err(e) = doc.export_obj_to_fs(fs) {
                doc.status = format!(".obj export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG | NID_INSP_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG render failed: {e}");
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
        NID_SYM_Z if is_toggle => {
            doc.toggle_sym_z();
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_SLICE_GUIDE if is_toggle => {
            doc.toggle_slice_guide();
            SemanticOutcome::Ok
        }
        NID_AO_SHADING if is_toggle => {
            doc.toggle_ao_shading();
            SemanticOutcome::Ok
        }
        NID_YAW_LEFT if is_click => {
            doc.orbit_yaw(-1);
            SemanticOutcome::Ok
        }
        NID_YAW_RIGHT if is_click => {
            doc.orbit_yaw(1);
            SemanticOutcome::Ok
        }
        NID_PITCH_LOW if is_click => {
            doc.set_pitch(Pitch::Low);
            SemanticOutcome::Ok
        }
        NID_PITCH_ISO if is_click => {
            doc.set_pitch(Pitch::Iso);
            SemanticOutcome::Ok
        }
        NID_PITCH_TOP if is_click => {
            doc.set_pitch(Pitch::TopDown);
            SemanticOutcome::Ok
        }
        NID_ZOOM_1X if is_click => {
            doc.set_zoom(Zoom::X1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_2X if is_click => {
            doc.set_zoom(Zoom::X2);
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_SLICE_DEC if is_click => {
            doc.adjust_y_slice(-1);
            SemanticOutcome::Ok
        }
        NID_SLICE_INC if is_click => {
            doc.adjust_y_slice(1);
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_LEN as u32).contains(&id) && is_click => {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_ROTATE_MODEL if is_click => {
            doc.rotate_model_y();
            SemanticOutcome::Ok
        }
        NID_FLIP_X if is_click => {
            doc.flip_model_x();
            SemanticOutcome::Ok
        }
        NID_FLIP_Z if is_click => {
            doc.flip_model_z();
            SemanticOutcome::Ok
        }
        NID_CLEAR_GRID if is_click => {
            doc.clear_grid();
            SemanticOutcome::Ok
        }
        NID_RESET_CAM if is_click => {
            doc.reset_camera();
            SemanticOutcome::Ok
        }
        id if (NID_PRESET_BASE..NID_PRESET_BASE + Preset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.load_preset(Preset::ALL[(id - NID_PRESET_BASE) as usize]);
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.status = format!("Project path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_viewport_command(cmd) {
                Ok(()) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Viewport cmd error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Invoke => {
                let (cx, cy, cz) = doc.cursor_voxel;
                let col = doc.active_color_u8();
                doc.push_undo();
                doc.set_voxel_sym(cx, cy, cz, col);
                doc.status = format!("Placed voxel at ({cx},{cy},{cz}) #{col}");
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
