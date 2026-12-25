//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for SolidStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes, unique non-zero IDs, in-bounds rectangles, descriptive labels,
//! and 60+ interactive controls covering primitives, feature tree, parameters, materials, camera,
//! shading modes, STL/OBJ/PNG export & STL/OBJ import.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::engine::{fmt_1dp, AppState, FocusArea, InspectorTab, Layout, FILES_VISIBLE, PARTS_VISIBLE};
use crate::model::{ParamField, PrimitiveKind, MATERIALS, MAX_PARTS};
use crate::render3d::CameraPreset;

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

// Row 1: Action & Export/Import Toolbar (10..=19)
pub const NID_NEW: u32 = 10;
pub const NID_DEMO: u32 = 11;
pub const NID_UNDO: u32 = 12;
pub const NID_REDO: u32 = 13;
pub const NID_EXP_BIN_STL: u32 = 14;
pub const NID_EXP_ASC_STL: u32 = 15;
pub const NID_EXP_OBJ: u32 = 16;
pub const NID_EXP_PNG: u32 = 17;
pub const NID_IMP_STL: u32 = 18;
pub const NID_IMP_OBJ: u32 = 19;

// Row 2: Add Primitives (20..=26), Camera (30..=39), Shading (40..=43)
pub const NID_PRIM_BASE: u32 = 20; // 20..=26 (Box, Cyl, Sphere, Cone, Torus, HexPrism, Tube)
pub const NID_CAM_ISO: u32 = 30;
pub const NID_CAM_FRONT: u32 = 31;
pub const NID_CAM_TOP: u32 = 32;
pub const NID_CAM_RIGHT: u32 = 33;
pub const NID_CAM_RESET: u32 = 34;
pub const NID_ZOOM_OUT: u32 = 35;
pub const NID_ZOOM_IN: u32 = 36;
pub const NID_ORBIT_LEFT: u32 = 37;
pub const NID_ORBIT_RIGHT: u32 = 38;
pub const NID_ORBIT_UP: u32 = 39;
pub const NID_SHADE_BASE: u32 = 40; // 40..=43 (Shaded+Edges, Solid Phong, Wireframe, X-Ray)

// Left Feature Tree & Mass Properties (50..=75)
pub const NID_PART_LIST: u32 = 50;
pub const NID_PART_ITEM_BASE: u32 = 51; // 51..=58 (8 visible parts)
pub const NID_PART_DUP: u32 = 60;
pub const NID_PART_MIRROR_X: u32 = 61;
pub const NID_PART_ARRAY: u32 = 62;
pub const NID_PART_VIS: u32 = 63;
pub const NID_PART_MAT_CYCLE: u32 = 64;
pub const NID_PART_DELETE: u32 = 65;
pub const NID_MASS_PROPS: u32 = 66;

// Center 3D Viewport Document (70)
pub const NID_VIEWPORT: u32 = 70;

// Right Inspector Tabs & Persistent Filename (80..=82)
pub const NID_TAB_PARAMS: u32 = 80;
pub const NID_TAB_FILES: u32 = 81;
pub const NID_FILENAME: u32 = 82;

// Parameters Tab Controls (90..=119)
pub const NID_PARAM_DEC_BASE: u32 = 90; // 90..=98 (9 parameters -)
pub const NID_PARAM_INC_BASE: u32 = 100; // 100..=108 (9 parameters +)
pub const NID_MATERIAL_BASE: u32 = 110; // 110..=117 (8 engineering materials)

// Files Tab Controls (120..=135)
pub const NID_SCAN_FILES: u32 = 120;
pub const NID_FILE_LIST: u32 = 121;
pub const NID_FILE_ITEM_BASE: u32 = 122; // 122..=129 (8 visible files)

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

/// Build the complete, deterministic OS-native `SemanticTree` for SolidStudio Pro (`<= 96` nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = state.scene.selected().is_some();
    let can_add = state.scene.parts.len() < MAX_PARTS;

    // 1. Top Toolbar Row 1 (10 controls)
    tree.button(NID_NEW, l.btn_new, "New Scene", true, false);
    tree.button(NID_DEMO, l.btn_demo, "Load Flange Assembly Demo", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.scene.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.scene.redo_len() > 0, false);
    tree.button(NID_EXP_BIN_STL, l.btn_exp_bin_stl, "Export Binary STL", !state.meshes.is_empty(), false);
    tree.button(NID_EXP_ASC_STL, l.btn_exp_asc_stl, "Export ASCII STL", !state.meshes.is_empty(), false);
    tree.button(NID_EXP_OBJ, l.btn_exp_obj, "Export Wavefront OBJ", !state.meshes.is_empty(), false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export Render PNG", true, false);
    tree.button(NID_IMP_STL, l.btn_imp_stl, "Import STL", can_add, false);
    tree.button(NID_IMP_OBJ, l.btn_imp_obj, "Import OBJ", can_add, false);

    // 2. Row 2: Add Primitives, Camera Views & Shading Modes (21 controls)
    for (i, &(kind, rect)) in l.prim_btns.iter().enumerate() {
        let lbl = format!("Add {}", kind.label());
        tree.button(NID_PRIM_BASE + i as u32, rect, &lbl, can_add, false);
    }
    tree.button(NID_CAM_ISO, l.btn_cam_iso, "Camera Isometric", true, false);
    tree.button(NID_CAM_FRONT, l.btn_cam_front, "Camera Front", true, false);
    tree.button(NID_CAM_TOP, l.btn_cam_top, "Camera Top", true, false);
    tree.button(NID_CAM_RIGHT, l.btn_cam_right, "Camera Right", true, false);
    tree.button(NID_CAM_RESET, l.btn_cam_reset, "Camera Reset", true, false);
    tree.button(NID_ZOOM_OUT, l.btn_zoom_out, "Camera Zoom Out", state.camera.distance < 420.0, false);
    tree.button(NID_ZOOM_IN, l.btn_zoom_in, "Camera Zoom In", state.camera.distance > 38.0, false);
    tree.button(NID_ORBIT_LEFT, l.btn_orbit_left, "Orbit Yaw Left", true, false);
    tree.button(NID_ORBIT_RIGHT, l.btn_orbit_right, "Orbit Yaw Right", true, false);
    tree.button(NID_ORBIT_UP, l.btn_orbit_up, "Orbit Pitch Up", true, false);

    for (i, &(mode, rect)) in l.shade_btns.iter().enumerate() {
        tree.button(
            NID_SHADE_BASE + i as u32,
            rect,
            mode.label(),
            true,
            state.shading == mode,
        );
    }

    // 3. Left Feature Tree & Mass Properties
    let list_val = format!("{}/{} visible", state.mass.visible_parts, state.mass.total_parts);
    tree.list(NID_PART_LIST, l.part_list_rect, "Feature Tree", &list_val);
    for slot in 0..PARTS_VISIBLE {
        let Some(idx) = state.part_index_for_slot(slot) else {
            break;
        };
        let p = &state.scene.parts[idx];
        let val = format!(
            "{} | {} | {}",
            p.kind.badge(),
            p.material().short,
            if p.visible { "Visible" } else { "Hidden" }
        );
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if state.scene.selected_idx == Some(idx) {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_PART_ITEM_BASE + slot as u32,
            Role::ListItem,
            st,
            l.part_rows[slot],
            &p.name,
            &val,
        );
    }

    tree.button(NID_PART_DUP, l.btn_dup, "Duplicate Part", has_sel && can_add, false);
    tree.button(NID_PART_MIRROR_X, l.btn_mirror_x, "Mirror X", has_sel && can_add, false);
    tree.button(NID_PART_ARRAY, l.btn_array, "Polar Array 4x", has_sel && can_add, false);
    tree.button(NID_PART_VIS, l.btn_vis, "Toggle Visibility", has_sel, false);
    tree.button(NID_PART_MAT_CYCLE, l.btn_mat_cycle, "Cycle Material", has_sel, false);
    tree.button(NID_PART_DELETE, l.btn_delete, "Delete Part", has_sel, false);

    {
        let sz = state.mass.bbox.size();
        let val = format!(
            "Vol {} mm3 | Area {} mm2 | {} tris | {}x{}x{} mm",
            state.mass.volume_mm3 as u64,
            state.mass.surface_area_mm2 as u64,
            state.mass.triangle_count,
            fmt_1dp(sz.x),
            fmt_1dp(sz.y),
            fmt_1dp(sz.z)
        );
        tree.label_val(NID_MASS_PROPS, l.mass_card, "Mass Properties", &val);
    }

    // 4. Center 3D Viewport Document
    {
        let sel_name = state
            .scene
            .selected()
            .map(|p| p.name.as_str())
            .unwrap_or("None");
        let val = format!(
            "{} | Yaw {} Pitch {} Dist {}mm | {} parts {} tris | Sel: {}",
            state.shading.label(),
            state.camera.yaw_deg as i32,
            state.camera.pitch_deg as i32,
            state.camera.distance as i32,
            state.mass.visible_parts,
            state.mass.triangle_count,
            sel_name
        );
        tree.document(
            NID_VIEWPORT,
            l.viewport,
            "3D CAD Viewport",
            &val,
            state.focus == FocusArea::Viewport,
        );
    }

    // 5. Right Inspector Tabs & Persistent Filename Box
    tree.tab(
        NID_TAB_PARAMS,
        l.tab_params,
        "Parameters",
        state.inspector_tab == InspectorTab::Parameters,
        false,
    );
    tree.tab(
        NID_TAB_FILES,
        l.tab_files,
        "Files (/home)",
        state.inspector_tab == InspectorTab::Files,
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
        InspectorTab::Parameters => {
            let sel = state.scene.selected();
            let dim_labels = sel
                .map(|p| p.kind.dim_labels())
                .unwrap_or(("Width", "Height", "Depth"));
            for (i, &(field, _, minus_r, plus_r)) in l.param_rows.iter().enumerate() {
                let pname = match field {
                    ParamField::DimA => dim_labels.0,
                    ParamField::DimB => dim_labels.1,
                    ParamField::DimC => dim_labels.2,
                    _ => field.short_name(),
                };
                let pval = sel
                    .map(|p| fmt_1dp(p.param_value(field)))
                    .unwrap_or_else(|| String::from("-"));
                let st = ST_VISIBLE | ST_INTERACTIVE | if has_sel { ST_ENABLED } else { 0 };
                tree.push(
                    NID_PARAM_DEC_BASE + i as u32,
                    Role::Button,
                    st,
                    minus_r,
                    &format!("{} -", pname),
                    &pval,
                );
                tree.push(
                    NID_PARAM_INC_BASE + i as u32,
                    Role::Button,
                    st,
                    plus_r,
                    &format!("{} +", pname),
                    &pval,
                );
            }

            let cur_mat = sel.map(|p| p.material_idx);
            for (i, &rect) in l.mat_swatches.iter().enumerate() {
                tree.button(
                    NID_MATERIAL_BASE + i as u32,
                    rect,
                    &format!("Material {}", MATERIALS[i].name),
                    has_sel,
                    cur_mat == Some(i),
                );
            }
        }
        InspectorTab::Files => {
            tree.button(NID_SCAN_FILES, l.btn_scan_files, "Scan /home", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.list(NID_FILE_LIST, l.file_list_rect, "Home CAD Files", &fl_val);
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
            SemanticAction::Invoke => { state.new_scene(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => { state.reset_demo(); SemanticOutcome::Ok }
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
        NID_EXP_BIN_STL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_stl_binary(fs) {
                    state.status = format!("Export Binary STL failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_ASC_STL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_stl_ascii(fs) {
                    state.status = format!("Export ASCII STL failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_OBJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_obj(fs) {
                    state.status = format!("Export OBJ failed: {}", e);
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
        NID_IMP_STL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.import_stl_current(fs) {
                    state.status = format!("Import STL failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IMP_OBJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.import_obj_current(fs) {
                    state.status = format!("Import OBJ failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRIM_BASE..NID_PRIM_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_PRIM_BASE) as usize;
                let kind: PrimitiveKind = l.prim_btns[idx].0;
                state.add_primitive(kind);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_ISO => match action {
            SemanticAction::Invoke => { state.set_camera_preset(CameraPreset::Iso); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_FRONT => match action {
            SemanticAction::Invoke => { state.set_camera_preset(CameraPreset::Front); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_TOP => match action {
            SemanticAction::Invoke => { state.set_camera_preset(CameraPreset::Top); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_RIGHT => match action {
            SemanticAction::Invoke => { state.set_camera_preset(CameraPreset::Right); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_RESET => match action {
            SemanticAction::Invoke => { state.set_camera_preset(CameraPreset::Reset); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => { state.zoom_camera(false); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => { state.zoom_camera(true); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ORBIT_LEFT => match action {
            SemanticAction::Invoke => { state.orbit_camera(-15.0, 0.0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ORBIT_RIGHT => match action {
            SemanticAction::Invoke => { state.orbit_camera(15.0, 0.0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ORBIT_UP => match action {
            SemanticAction::Invoke => { state.orbit_camera(0.0, 12.0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SHADE_BASE..NID_SHADE_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_SHADE_BASE) as usize;
                let mode = l.shade_btns[idx].0;
                state.set_shading(mode);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PART_ITEM_BASE..NID_PART_ITEM_BASE + PARTS_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_PART_ITEM_BASE) as usize;
            let Some(idx) = state.part_index_for_slot(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_part(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    state.toggle_part_visibility(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PART_DUP => match action {
            SemanticAction::Invoke => { state.duplicate_selected(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PART_MIRROR_X => match action {
            SemanticAction::Invoke => { state.mirror_selected_x(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PART_ARRAY => match action {
            SemanticAction::Invoke => { state.polar_array_selected(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PART_VIS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_selected_visibility();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PART_MAT_CYCLE => match action {
            SemanticAction::Invoke => { state.cycle_selected_material(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PART_DELETE => match action {
            SemanticAction::Invoke => { state.delete_selected(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Viewport;
                if state.execute_viewport_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_PARAMS => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Parameters;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_FILES => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.inspector_tab = InspectorTab::Files;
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
        id if state.inspector_tab == InspectorTab::Parameters
            && (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + 9).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let i = (id - NID_PARAM_DEC_BASE) as usize;
                    state.step_param(ParamField::ALL[i], -1);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Parameters
            && (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + 9).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke => {
                    let i = (id - NID_PARAM_INC_BASE) as usize;
                    state.step_param(ParamField::ALL[i], 1);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Parameters
            && (NID_MATERIAL_BASE..NID_MATERIAL_BASE + 8).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_MATERIAL_BASE) as usize;
                    state.set_selected_material(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SCAN_FILES if state.inspector_tab == InspectorTab::Files => match action {
            SemanticAction::Invoke => { state.refresh_home_files(fs); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.inspector_tab == InspectorTab::Files
            && (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) =>
        {
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            let Some(entry) = state.home_files.get(idx).cloned() else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Err(e) = state.open_cad_path(&entry.path, fs) {
                        state.status = format!("Import failed: {}", e);
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
