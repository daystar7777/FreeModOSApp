//! OS-Native Semantic UI v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` dispatcher for SolidStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Guarantees <= 96 semantic nodes, unique non-zero IDs, `NID_APP_CTL` (`id=1`),
//! valid `parent_id` links, `CAP_*` bits on every interactive node, in-bounds rects,
//! and complete Semantic Control v3 commands covering primitives, feature tree,
//! parametric transforms, materials, camera, shading, and STL/OBJ/PNG I/O.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{fmt_1dp, AppState, FocusArea, InspectorTab, Layout, FILES_VISIBLE, PARTS_VISIBLE};
use crate::model::{ParamField, PrimitiveKind, MATERIALS, MAX_PARTS};
use crate::render3d::{CameraPreset, ShadingMode};

// ============================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` is reserved)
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

// Left Feature Tree & Mass Properties (50..=66)
pub const NID_PART_LIST: u32 = 50;
pub const NID_PART_ITEM_BASE: u32 = 51; // 51..=58 (8 visible parts)
pub const NID_PART_DUP: u32 = 60;
pub const NID_PART_MIRROR_X: u32 = 61;
pub const NID_PART_ARRAY: u32 = 62;
pub const NID_PART_VIS: u32 = 63;
pub const NID_PART_MAT_CYCLE: u32 = 64;
pub const NID_PART_DELETE: u32 = 65;
pub const NID_MASS_PROPS: u32 = 66;

// Center 3D Viewport Canvas (70)
pub const NID_VIEWPORT: u32 = 70;

// Right Inspector Tabs & Persistent Filename (80..=82)
pub const NID_TAB_PARAMS: u32 = 80;
pub const NID_TAB_FILES: u32 = 81;
pub const NID_FILENAME: u32 = 82;

// Parameters Tab Controls (90..=117)
pub const NID_PARAM_DEC_BASE: u32 = 90; // 90..=98 (9 parameters -)
pub const NID_PARAM_INC_BASE: u32 = 100; // 100..=108 (9 parameters +)
pub const NID_MATERIAL_BASE: u32 = 110; // 110..=117 (8 engineering materials)

// Files Tab Controls (120..=129)
pub const NID_SCAN_FILES: u32 = 120;
pub const NID_FILE_LIST: u32 = 121;
pub const NID_FILE_ITEM_BASE: u32 = 122; // 122..=129 (8 visible files)

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

/// Complete declarative Semantic Control v3 command surface for SolidStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "scene.new",
        args: "",
        summary: "Create blank CAD scene",
    },
    CommandSpec {
        verb: "scene.demo",
        args: "",
        summary: "Load Flange Assembly demo",
    },
    CommandSpec {
        verb: "add",
        args: "<box|cyl|sphere|cone|torus|hex|tube>",
        summary: "Add 3D solid primitive",
    },
    CommandSpec {
        verb: "select",
        args: "<idx|name>",
        summary: "Select part in feature tree",
    },
    CommandSpec {
        verb: "part.scroll",
        args: "<up|down|top|bottom|+N|-N|=N>",
        summary: "Scroll feature tree list",
    },
    CommandSpec {
        verb: "param",
        args: "<dima|dimb|dimc|x|y|z|rx|ry|rz> <val|+N|-N|inc|dec>",
        summary: "Set or step selected part parameter",
    },
    CommandSpec {
        verb: "move",
        args: "[x=<N>] [y=<N>] [z=<N>]",
        summary: "Set selected part XYZ position (mm)",
    },
    CommandSpec {
        verb: "rotate",
        args: "[x=<N>] [y=<N>] [z=<N>]",
        summary: "Set selected part XYZ rotation (deg)",
    },
    CommandSpec {
        verb: "scale",
        args: "[a=<N>] [b=<N>] [c=<N>]",
        summary: "Set selected part dimensions (mm)",
    },
    CommandSpec {
        verb: "material",
        args: "<0..7|name|next>",
        summary: "Assign or cycle part material",
    },
    CommandSpec {
        verb: "visibility",
        args: "<on|off|toggle> [idx]",
        summary: "Show or hide part",
    },
    CommandSpec {
        verb: "duplicate",
        args: "",
        summary: "Duplicate selected part",
    },
    CommandSpec {
        verb: "mirror",
        args: "",
        summary: "Mirror selected part across X",
    },
    CommandSpec {
        verb: "array",
        args: "[count=<2..8>]",
        summary: "Create polar array of selected part",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selected part",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last CAD edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone CAD edit",
    },
    CommandSpec {
        verb: "camera",
        args: "<iso|front|top|right|reset>",
        summary: "Apply 3D camera view preset",
    },
    CommandSpec {
        verb: "orbit",
        args: "<yaw>,<pitch> | dyaw=<N> dpitch=<N>",
        summary: "Orbit or set camera yaw/pitch",
    },
    CommandSpec {
        verb: "zoom",
        args: "<in|out|+N|-N|=N>",
        summary: "Adjust camera distance (mm)",
    },
    CommandSpec {
        verb: "shade",
        args: "<edges|solid|wire|xray>",
        summary: "Switch 3D shading mode",
    },
    CommandSpec {
        verb: "tab",
        args: "<params|files>",
        summary: "Switch inspector tab",
    },
    CommandSpec {
        verb: "filename",
        args: "<NAME>",
        summary: "Set export/import base filename",
    },
    CommandSpec {
        verb: "export",
        args: "<stl|stl_ascii|obj|png> [name=<F>]",
        summary: "Export 3D mesh or render PNG",
    },
    CommandSpec {
        verb: "import",
        args: "<stl|obj|path=<P>>",
        summary: "Import STL or OBJ mesh",
    },
    CommandSpec {
        verb: "files.scan",
        args: "",
        summary: "Rescan /home for STL/OBJ files",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List SolidStudio commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh assembly status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SolidStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    app_semantic::format_schema_json("solidstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

fn format_status_summary(state: &AppState) -> String {
    let sel = state
        .scene
        .selected()
        .map(|p| p.name.as_str())
        .unwrap_or("None");
    format!(
        "{} | {} parts ({} vis) | {} tris | Vol {} mm3 | Sel: {}",
        state.shading.short_label(),
        state.mass.total_parts,
        state.mass.visible_parts,
        state.mass.triangle_count,
        state.mass.volume_mm3 as u64,
        sel
    )
}

/// Build the complete, deterministic OS-native Semantic Control v3 `SemanticTree` (`<= 96` nodes).
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = state.scene.selected().is_some();
    let can_add = state.scene.parts.len() < MAX_PARTS;

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, `Role::Command`)
    let ctl_summary = format_status_summary(state);
    tree.app_control(l.app_control, "SolidStudio Control", &ctl_summary);

    // 1. Top Toolbar Row 1 (10 controls)
    tree.button(NID_NEW, l.btn_new, "New Scene", true, false);
    tree.button(NID_DEMO, l.btn_demo, "Load Flange Assembly Demo", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.scene.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.scene.redo_len() > 0, false);
    tree.button(
        NID_EXP_BIN_STL,
        l.btn_exp_bin_stl,
        "Export Binary STL",
        !state.meshes.is_empty(),
        false,
    );
    tree.button(
        NID_EXP_ASC_STL,
        l.btn_exp_asc_stl,
        "Export ASCII STL",
        !state.meshes.is_empty(),
        false,
    );
    tree.button(
        NID_EXP_OBJ,
        l.btn_exp_obj,
        "Export Wavefront OBJ",
        !state.meshes.is_empty(),
        false,
    );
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
    tree.button(
        NID_ZOOM_OUT,
        l.btn_zoom_out,
        "Camera Zoom Out",
        state.camera.distance < 420.0,
        false,
    );
    tree.button(
        NID_ZOOM_IN,
        l.btn_zoom_in,
        "Camera Zoom In",
        state.camera.distance > 38.0,
        false,
    );
    tree.button(NID_ORBIT_LEFT, l.btn_orbit_left, "Orbit Yaw Left", true, false);
    tree.button(NID_ORBIT_RIGHT, l.btn_orbit_right, "Orbit Yaw Right", true, false);
    tree.button(NID_ORBIT_UP, l.btn_orbit_up, "Orbit Pitch Up", true, false);

    for (i, &(mode, rect)) in l.shade_btns.iter().enumerate() {
        tree.push(
            NID_SHADE_BASE + i as u32,
            Role::Button,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_INVOKE
                | CAP_SELECT
                | if state.shading == mode { ST_SELECTED } else { 0 },
            rect,
            mode.label(),
            "",
        );
    }

    // 3. Left Feature Tree (`Role::ScrollArea` container + parented `ListItem`s) & Mass Properties
    let list_val = format!(
        "{}/{} visible (off {})",
        state.mass.visible_parts, state.mass.total_parts, state.part_scroll
    );
    tree.push(
        NID_PART_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        l.part_list_rect,
        "Feature Tree",
        &list_val,
    );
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
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SELECT
            | CAP_INVOKE
            | CAP_TOGGLE;
        if state.scene.selected_idx == Some(idx) {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_PART_ITEM_BASE + slot as u32,
            NID_PART_LIST,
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
    tree.push(
        NID_PART_VIS,
        Role::Button,
        ST_VISIBLE
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | if has_sel { ST_ENABLED } else { 0 },
        l.btn_vis,
        "Toggle Visibility",
        "",
    );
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

    // 4. Center 3D Viewport Canvas (`Role::Canvas`, CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_SET_VALUE)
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
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_ADJUST
            | CAP_SET_VALUE;
        if state.focus == FocusArea::Viewport {
            st |= ST_FOCUSED;
        }
        tree.push(NID_VIEWPORT, Role::Canvas, st, l.viewport, "3D CAD Viewport", &val);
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
                let st = ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | CAP_ADJUST
                    | CAP_SET_VALUE
                    | if has_sel { ST_ENABLED } else { 0 };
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
                tree.push(
                    NID_MATERIAL_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE
                        | ST_INTERACTIVE
                        | CAP_INVOKE
                        | CAP_SELECT
                        | if has_sel { ST_ENABLED } else { 0 }
                        | if cur_mat == Some(i) { ST_SELECTED } else { 0 },
                    rect,
                    &format!("Material {}", MATERIALS[i].name),
                    "",
                );
            }
        }
        InspectorTab::Files => {
            tree.button(NID_SCAN_FILES, l.btn_scan_files, "Scan /home", true, false);
            let fl_val = format!("{} files", state.home_files.len());
            tree.scrollarea(NID_FILE_LIST, l.file_list_rect, "Home CAD Files", &fl_val);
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

fn parse_primitive(s: &str) -> Option<PrimitiveKind> {
    let t = s.trim();
    if verb_eq(t, "box") || verb_eq(t, "cube") {
        Some(PrimitiveKind::Box)
    } else if verb_eq(t, "cyl") || verb_eq(t, "cylinder") {
        Some(PrimitiveKind::Cylinder)
    } else if verb_eq(t, "sph") || verb_eq(t, "sphere") {
        Some(PrimitiveKind::Sphere)
    } else if verb_eq(t, "cone") || verb_eq(t, "frustum") {
        Some(PrimitiveKind::Cone)
    } else if verb_eq(t, "torus") || verb_eq(t, "ring") {
        Some(PrimitiveKind::Torus)
    } else if verb_eq(t, "hex") || verb_eq(t, "hexprism") || verb_eq(t, "prism") {
        Some(PrimitiveKind::HexPrism)
    } else if verb_eq(t, "tube") || verb_eq(t, "pipe") {
        Some(PrimitiveKind::Tube)
    } else {
        None
    }
}

fn parse_param_field(s: &str) -> Option<ParamField> {
    let t = s.trim();
    if verb_eq(t, "dima") || verb_eq(t, "a") || verb_eq(t, "width") || verb_eq(t, "w") || verb_eq(t, "radius") || verb_eq(t, "r") {
        Some(ParamField::DimA)
    } else if verb_eq(t, "dimb") || verb_eq(t, "b") || verb_eq(t, "height") || verb_eq(t, "h") {
        Some(ParamField::DimB)
    } else if verb_eq(t, "dimc") || verb_eq(t, "c") || verb_eq(t, "depth") || verb_eq(t, "d") || verb_eq(t, "segs") {
        Some(ParamField::DimC)
    } else if verb_eq(t, "x") || verb_eq(t, "posx") || verb_eq(t, "pos_x") {
        Some(ParamField::PosX)
    } else if verb_eq(t, "y") || verb_eq(t, "posy") || verb_eq(t, "pos_y") {
        Some(ParamField::PosY)
    } else if verb_eq(t, "z") || verb_eq(t, "posz") || verb_eq(t, "pos_z") {
        Some(ParamField::PosZ)
    } else if verb_eq(t, "rx") || verb_eq(t, "rotx") || verb_eq(t, "rot_x") {
        Some(ParamField::RotX)
    } else if verb_eq(t, "ry") || verb_eq(t, "roty") || verb_eq(t, "rot_y") {
        Some(ParamField::RotY)
    } else if verb_eq(t, "rz") || verb_eq(t, "rotz") || verb_eq(t, "rot_z") {
        Some(ParamField::RotZ)
    } else {
        None
    }
}

fn parse_material_idx(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < MATERIALS.len()).then_some(idx);
    }
    MATERIALS.iter().position(|m| {
        m.short.eq_ignore_ascii_case(t)
            || m.name.eq_ignore_ascii_case(t)
            || m.name.to_ascii_lowercase().contains(&t.to_ascii_lowercase())
    })
}

fn parse_camera_preset(s: &str) -> Option<CameraPreset> {
    let t = s.trim();
    if verb_eq(t, "iso") || verb_eq(t, "isometric") {
        Some(CameraPreset::Iso)
    } else if verb_eq(t, "front") {
        Some(CameraPreset::Front)
    } else if verb_eq(t, "top") {
        Some(CameraPreset::Top)
    } else if verb_eq(t, "right") {
        Some(CameraPreset::Right)
    } else if verb_eq(t, "reset") {
        Some(CameraPreset::Reset)
    } else {
        None
    }
}

fn parse_shading(s: &str) -> Option<ShadingMode> {
    let t = s.trim();
    if verb_eq(t, "edges") || verb_eq(t, "edge") || verb_eq(t, "shaded") {
        Some(ShadingMode::ShadedEdges)
    } else if verb_eq(t, "solid") || verb_eq(t, "phong") {
        Some(ShadingMode::SolidPhong)
    } else if verb_eq(t, "wire") || verb_eq(t, "wireframe") {
        Some(ShadingMode::Wireframe)
    } else if verb_eq(t, "xray") || verb_eq(t, "x-ray") {
        Some(ShadingMode::XRay)
    } else {
        None
    }
}

fn handle_scroll_parts(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.scene.parts.len().saturating_sub(PARTS_VISIBLE);
    let next = if verb_eq(s, "up") {
        state.part_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (state.part_scroll + 1).min(max_s)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.part_scroll.saturating_sub(PARTS_VISIBLE)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (state.part_scroll + PARTS_VISIBLE).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) =
        parse_adjust_delta(s, state.part_scroll as i32, 1, 0, max_s as i32)
    {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.part_scroll = next;
    state.status = format!("Feature Tree scroll {}/{}", state.part_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_scroll_files(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
    let next = if verb_eq(s, "up") {
        state.file_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (state.file_scroll + 1).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) =
        parse_adjust_delta(s, state.file_scroll as i32, 1, 0, max_s as i32)
    {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.file_scroll = next;
    state.status = format!("Files list scroll {}/{}", state.file_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_viewport_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        state.orbit_camera(-15.0, 0.0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        state.orbit_camera(15.0, 0.0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        state.orbit_camera(0.0, 12.0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        state.orbit_camera(0.0, -12.0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        state.zoom_camera(true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        state.zoom_camera(false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        state.set_camera_preset(CameraPreset::Reset);
        return SemanticOutcome::Ok;
    }
    let dx = parse_kv_arg(s, "dx");
    let dy = parse_kv_arg(s, "dy");
    if dx.is_some() || dy.is_some() {
        let yaw = match dx {
            Some(v) => match v.parse::<f32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        let pitch = match dy {
            Some(v) => match v.parse::<f32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        state.orbit_camera(yaw, pitch);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_zoom_adjust(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") {
        state.zoom_camera(true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        state.zoom_camera(false);
        return SemanticOutcome::Ok;
    }
    let cur = state.camera.distance as i32;
    let Some(next) = parse_adjust_delta(s, cur, 20, 38, 420) else {
        return SemanticOutcome::Unsupported;
    };
    state.camera.distance = next as f32;
    state.rerender_only();
    state.status = format!("Camera distance: {} mm", next);
    SemanticOutcome::Ok
}

fn handle_param_adjust(state: &mut AppState, field: ParamField, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || state.scene.selected().is_none() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "inc") {
        state.step_param(field, 1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "dec") {
        state.step_param(field, -1);
        return SemanticOutcome::Ok;
    }
    let cur = state.scene.selected().unwrap().param_value(field);
    if let Some(rest) = s.strip_prefix('+') {
        let Ok(d) = rest.parse::<f32>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.set_param(field, cur + d) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if let Some(rest) = s.strip_prefix('-') {
        let Ok(d) = rest.parse::<f32>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.set_param(field, cur - d) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    let clean = s.strip_prefix('=').unwrap_or(s).trim();
    let Ok(val) = clean.parse::<f32>() else {
        return SemanticOutcome::Unsupported;
    };
    if state.set_param(field, val) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Execute a Semantic Control v3 command string against `AppState` and `FsBackend`.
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

    if verb_eq(verb, "scene.new") || verb_eq(verb, "new") {
        state.new_scene();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "scene.new", "scene", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scene.demo") || verb_eq(verb, "demo") {
        state.reset_demo();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "scene.demo", "scene", "flange_demo");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add") {
        let Some(kind) = parse_primitive(args) else {
            return SemanticOutcome::Unsupported;
        };
        let before = state.scene.parts.len();
        state.add_primitive(kind);
        if state.scene.parts.len() > before {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "add", kind.label(), &state.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let found = if let Ok(idx) = a.parse::<usize>() {
            (idx < state.scene.parts.len()).then_some(idx)
        } else {
            let low = a.to_ascii_lowercase();
            state
                .scene
                .parts
                .iter()
                .position(|p| p.name.to_ascii_lowercase().contains(&low))
        };
        let Some(idx) = found else {
            return SemanticOutcome::Unsupported;
        };
        state.select_part(idx);
        let nm = state.scene.parts[idx].name.clone();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "select", &nm, &format!("idx={}", idx));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "part.scroll") {
        let out = handle_scroll_parts(state, args);
        if out == SemanticOutcome::Ok {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "part.scroll", "Feature Tree", args.trim());
        }
        return out;
    }

    if verb_eq(verb, "param") {
        let (field_s, val_s) = parse_command_line(args);
        let Some(field) = parse_param_field(field_s) else {
            return SemanticOutcome::Unsupported;
        };
        let out = handle_param_adjust(state, field, val_s);
        if out == SemanticOutcome::Ok {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "param", field.short_name(), val_s.trim());
        }
        return out;
    }

    if verb_eq(verb, "move") {
        if state.scene.selected().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let mut any = false;
        for (k, field) in [
            ("x", ParamField::PosX),
            ("y", ParamField::PosY),
            ("z", ParamField::PosZ),
        ] {
            if let Some(vs) = parse_kv_arg(args, k) {
                let Ok(v) = vs.parse::<f32>() else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_param(field, v);
                any = true;
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "move", "part", args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rotate") {
        if state.scene.selected().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let mut any = false;
        for (k, field) in [
            ("x", ParamField::RotX),
            ("y", ParamField::RotY),
            ("z", ParamField::RotZ),
        ] {
            if let Some(vs) = parse_kv_arg(args, k) {
                let Ok(v) = vs.parse::<f32>() else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_param(field, v);
                any = true;
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "rotate", "part", args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scale") {
        if state.scene.selected().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let mut any = false;
        for (k, field) in [
            ("a", ParamField::DimA),
            ("b", ParamField::DimB),
            ("c", ParamField::DimC),
        ] {
            if let Some(vs) = parse_kv_arg(args, k) {
                let Ok(v) = vs.parse::<f32>() else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_param(field, v);
                any = true;
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "scale", "part", args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "material") {
        if state.scene.selected().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            state.cycle_selected_material();
        } else if let Some(idx) = parse_material_idx(a) {
            state.set_selected_material(idx);
        } else {
            return SemanticOutcome::Unsupported;
        }
        let mat = state.scene.selected().unwrap().material().name;
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "material", mat, "applied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "visibility") || verb_eq(verb, "vis") {
        let (mode_s, idx_s) = parse_command_line(args);
        let idx = if !idx_s.is_empty() {
            let Ok(i) = idx_s.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if i >= state.scene.parts.len() {
                return SemanticOutcome::Unsupported;
            }
            i
        } else if let Some(i) = state.scene.selected_idx {
            i
        } else {
            return SemanticOutcome::Unsupported;
        };
        let cur = state.scene.parts[idx].visible;
        let want = if mode_s.is_empty() || verb_eq(mode_s, "toggle") {
            !cur
        } else if verb_eq(mode_s, "on") || verb_eq(mode_s, "show") || mode_s == "1" {
            true
        } else if verb_eq(mode_s, "off") || verb_eq(mode_s, "hide") || mode_s == "0" {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want != cur {
            state.toggle_part_visibility(idx);
        }
        let nm = state.scene.parts[idx].name.clone();
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "visibility",
            &nm,
            if want { "visible" } else { "hidden" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        let before = state.scene.parts.len();
        state.duplicate_selected();
        if state.scene.parts.len() > before {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "duplicate", "part", &state.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "mirror") {
        let before = state.scene.parts.len();
        state.mirror_selected_x();
        if state.scene.parts.len() > before {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "mirror", "part", &state.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "array") {
        let count = parse_kv_arg(args, "count")
            .or_else(|| (!args.is_empty()).then_some(args.trim()))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(4);
        let added = state.polar_array_selected_count(count);
        if added > 0 {
            state.sem_log.log_cmd(
                0,
                LogActor::Agent,
                0,
                "array",
                "Polar Array",
                &format!("added {}", added),
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        let before = state.scene.parts.len();
        state.delete_selected();
        if state.scene.parts.len() < before {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "delete", "part", &state.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "undo", "scene", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "redo", "scene", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "camera") || verb_eq(verb, "view") {
        let Some(preset) = parse_camera_preset(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_camera_preset(preset);
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "camera", args.trim(), &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "orbit") {
        let dyaw = parse_kv_arg(args, "dyaw");
        let dpitch = parse_kv_arg(args, "dpitch");
        if dyaw.is_some() || dpitch.is_some() {
            let y = match dyaw {
                Some(v) => match v.parse::<f32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0.0,
            };
            let p = match dpitch {
                Some(v) => match v.parse::<f32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0.0,
            };
            state.orbit_camera(y, p);
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "orbit", "camera", args.trim());
            return SemanticOutcome::Ok;
        }
        let nums: Vec<f32> = args
            .split(|c: char| c == ',' || c == ' ')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() >= 2 {
            state.camera.yaw_deg = nums[0];
            state.camera.pitch_deg = nums[1].clamp(-85.0, 85.0);
            state.rerender_only();
            state.status = format!("Camera orbit set ({}, {})", nums[0] as i32, nums[1] as i32);
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "orbit", "camera", args.trim());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "zoom") {
        let out = handle_zoom_adjust(state, args);
        if out == SemanticOutcome::Ok {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "zoom", "camera", args.trim());
        }
        return out;
    }

    if verb_eq(verb, "shade") {
        let Some(mode) = parse_shading(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_shading(mode);
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "shade", mode.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "params") || verb_eq(a, "parameters") {
            state.inspector_tab = InspectorTab::Parameters;
            state.status = String::from("Tab: Parameters");
        } else if verb_eq(a, "files") {
            state.inspector_tab = InspectorTab::Files;
            state.refresh_home_files(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "tab", a, "switched");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filename") {
        let a = args.trim().trim_matches('"');
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_filename(a);
        state.status = format!("Filename set to {}", state.filename);
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "filename", &state.filename.clone(), "updated");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (fmt_s, rest) = parse_command_line(args);
        if let Some(name) = parse_kv_arg(rest, "name").or_else(|| parse_kv_arg(args, "name")) {
            state.set_filename(name);
        }
        let res = if verb_eq(fmt_s, "stl") || verb_eq(fmt_s, "stl_bin") || verb_eq(fmt_s, "bin_stl") {
            state.export_stl_binary(fs)
        } else if verb_eq(fmt_s, "stl_ascii") || verb_eq(fmt_s, "ascii_stl") {
            state.export_stl_ascii(fs)
        } else if verb_eq(fmt_s, "obj") {
            state.export_obj(fs)
        } else if verb_eq(fmt_s, "png") {
            state.export_png(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        match res {
            Ok(path) => {
                state
                    .sem_log
                    .log_cmd(0, LogActor::Agent, 0, "export", fmt_s, &path);
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                state.status = format!("Export {} failed: {}", fmt_s, e);
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "import") {
        if let Some(path) = parse_kv_arg(args, "path") {
            match state.open_cad_path(path, fs) {
                Ok(tris) => {
                    state.sem_log.log_cmd(
                        0,
                        LogActor::Agent,
                        0,
                        "import",
                        path,
                        &format!("{} tris", tris),
                    );
                }
                Err(e) => {
                    state.status = format!("Import failed: {}", e);
                }
            }
            return SemanticOutcome::Ok;
        }
        let a = args.trim();
        let res = if verb_eq(a, "stl") {
            state.import_stl_current(fs)
        } else if verb_eq(a, "obj") {
            state.import_obj_current(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        match res {
            Ok(tris) => {
                state
                    .sem_log
                    .log_cmd(0, LogActor::Agent, 0, "import", a, &format!("{} tris", tris));
            }
            Err(e) => {
                state.status = format!("Import {} failed: {}", a, e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "files.scan") {
        state.refresh_home_files(fs);
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "files.scan",
            "/home",
            &format!("{} files", state.home_files.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::from("Commands: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        state.status = verbs;
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "help",
            "solidstudio",
            &format!("{} commands", COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        let msg = format!(
            "Schema v3: solidstudio v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        state.status = msg.clone();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "schema", "solidstudio", &msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let summary = format_status_summary(state);
        state.status = summary.clone();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "status", "solidstudio", &summary);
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
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`), supporting Command + SetValue fallback.
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.status = format_status_summary(state);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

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
        NID_PART_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_scroll_parts(state, arg)
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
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
            SemanticAction::Scroll(arg) => {
                state.focus = FocusArea::Viewport;
                handle_viewport_scroll(state, arg)
            }
            SemanticAction::Adjust(arg) => {
                state.focus = FocusArea::Viewport;
                handle_zoom_adjust(state, arg)
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Viewport;
                if state.execute_viewport_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_command(state, l, fs, cmd)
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
            let i = (id - NID_PARAM_DEC_BASE) as usize;
            let field = ParamField::ALL[i];
            match action {
                SemanticAction::Invoke => {
                    state.step_param(field, -1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    handle_param_adjust(state, field, arg)
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.inspector_tab == InspectorTab::Parameters
            && (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + 9).contains(&id) =>
        {
            let i = (id - NID_PARAM_INC_BASE) as usize;
            let field = ParamField::ALL[i];
            match action {
                SemanticAction::Invoke => {
                    state.step_param(field, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    handle_param_adjust(state, field, arg)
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
        NID_FILE_LIST if state.inspector_tab == InspectorTab::Files => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_scroll_files(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
