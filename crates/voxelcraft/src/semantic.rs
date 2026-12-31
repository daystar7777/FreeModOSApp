//! VoxelCraft — OS-Native Semantic Control v3 tree builder, command schema, and
//! `OP_SEMANTIC_ACT` router.
//! Exposes 62 labeled interactive controls (`66` total nodes, strictly `<= 96`),
//! `NID_APP_CTL = 1` root Command controller, `Role::Canvas` viewport, `Role::Slider`
//! Y-slice height control, hierarchical `Role::List` palette swatches, and zero floats.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor, Role, SemanticAction,
    SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    VoxelDocument, DEFAULT_MTL_PATH, DEFAULT_OBJ_PATH, DEFAULT_PNG_PATH, DEFAULT_VOX_PATH,
};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{FocusField, GRID_DIM, PALETTE_LEN, Pitch, Preset, Tool, Zoom};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved)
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
pub const NID_SLICE_SLIDER: u32 = 38;
pub const NID_PALETTE_LIST: u32 = 39;
pub const NID_SWATCH_BASE: u32 = 40; // 40..=55 (16 curated swatches, parent = NID_PALETTE_LIST)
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
pub const NID_IO_SUMMARY: u32 = 93;

/// Complete declarative Semantic Control v3 command surface for VoxelCraft.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "set",
        args: "<x> <y> <z> [1..16]",
        summary: "Place voxel at (x,y,z) honoring symmetry",
    },
    CommandSpec {
        verb: "erase",
        args: "<x> <y> <z>",
        summary: "Erase voxel at (x,y,z) honoring symmetry",
    },
    CommandSpec {
        verb: "paint",
        args: "<x> <y> <z> [1..16]",
        summary: "Repaint existing voxel at (x,y,z)",
    },
    CommandSpec {
        verb: "box",
        args: "<x0> <y0> <z0> <x1> <y1> <z1> [1..16]",
        summary: "Fill 3D box of voxels",
    },
    CommandSpec {
        verb: "layer",
        args: "<x> <y> <z> [1..16]",
        summary: "Flood-fill connected cells on Y slice",
    },
    CommandSpec {
        verb: "click",
        args: "<vx> <vy>",
        summary: "Apply active tool at viewport pixel",
    },
    CommandSpec {
        verb: "tool",
        args: "<attach|erase|paint|box|layer|pick>",
        summary: "Select active sculpting tool",
    },
    CommandSpec {
        verb: "swatch",
        args: "<1..16|name>",
        summary: "Select 16-color palette swatch",
    },
    CommandSpec {
        verb: "slice",
        args: "<0..15|+N|-N|inc|dec>",
        summary: "Set or adjust active Y-slice height",
    },
    CommandSpec {
        verb: "yaw",
        args: "<0..7|left|right|+N|-N>",
        summary: "Set or orbit camera yaw (45 deg steps)",
    },
    CommandSpec {
        verb: "pitch",
        args: "<low|iso|top|up|down>",
        summary: "Set camera pitch angle",
    },
    CommandSpec {
        verb: "zoom",
        args: "<1|2|in|out|toggle>",
        summary: "Set 3D viewport zoom (1x or 2x)",
    },
    CommandSpec {
        verb: "camera.reset",
        args: "",
        summary: "Reset camera to 45 deg Iso 1x",
    },
    CommandSpec {
        verb: "sym_x",
        args: "<on|off|toggle>",
        summary: "Toggle Mirror X symmetry",
    },
    CommandSpec {
        verb: "sym_z",
        args: "<on|off|toggle>",
        summary: "Toggle Mirror Z symmetry",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle ground grid overlay",
    },
    CommandSpec {
        verb: "slice_guide",
        args: "<on|off|toggle>",
        summary: "Toggle Y-slice guide plane",
    },
    CommandSpec {
        verb: "ao",
        args: "<on|off|toggle>",
        summary: "Toggle face AO and sun shading",
    },
    CommandSpec {
        verb: "rotate_y",
        args: "",
        summary: "Rotate voxel model 90 deg Y",
    },
    CommandSpec {
        verb: "flip",
        args: "<x|z>",
        summary: "Flip voxel model across X or Z",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear 16x16x16 voxel grid",
    },
    CommandSpec {
        verb: "preset",
        args: "<tower|mech|tree|blank|0..3>",
        summary: "Load showcase voxel preset",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last voxel edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE>",
        summary: "Set .voxel.json project path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .voxel.json project",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .voxel.json project",
    },
    CommandSpec {
        verb: "export_vox",
        args: "",
        summary: "Export MagicaVoxel v150 /home/model.vox",
    },
    CommandSpec {
        verb: "import_vox",
        args: "",
        summary: "Import /home/model.vox",
    },
    CommandSpec {
        verb: "export_obj",
        args: "",
        summary: "Export Wavefront /home/model.obj + .mtl",
    },
    CommandSpec {
        verb: "export_png",
        args: "",
        summary: "Export 400x350 render PNG",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh 3D voxel studio status",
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
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for VoxelCraft.
pub fn schema_json(doc: &VoxelDocument) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("voxelcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= 96` nodes, 62 interactive controls) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &VoxelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} vox | {} | Yaw {} {} {} | Y={}",
        doc.active_preset.name(),
        doc.cached_voxel_count,
        doc.tool.name(),
        doc.yaw_degrees(),
        doc.pitch.label(),
        doc.zoom.label(),
        doc.y_slice
    );
    tree.app_control(layout::app_control_rect(), "VoxelCraft Control", &ctl_summary);

    // 1. Top Toolbar (19 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.voxel.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.voxel.json)", true, false);
    tree.button(
        NID_EXPORT_VOX,
        layout::export_vox_rect(),
        "Export MagicaVoxel (.vox)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_OBJ,
        layout::export_obj_rect(),
        "Export Wavefront (.obj+.mtl)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PNG,
        layout::export_png_rect(),
        "Export Render PNG (.png)",
        true,
        false,
    );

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

    tree.button(
        NID_YAW_LEFT,
        layout::yaw_left_rect(),
        "Orbit Yaw Left 45 deg (Q)",
        true,
        false,
    );
    tree.button(
        NID_YAW_RIGHT,
        layout::yaw_right_rect(),
        "Orbit Yaw Right 45 deg (E)",
        true,
        false,
    );
    tree.button(
        NID_PITCH_LOW,
        layout::pitch_low_rect(),
        "Camera Pitch: Low",
        true,
        doc.pitch == Pitch::Low,
    );
    tree.button(
        NID_PITCH_ISO,
        layout::pitch_iso_rect(),
        "Camera Pitch: Iso",
        true,
        doc.pitch == Pitch::Iso,
    );
    tree.button(
        NID_PITCH_TOP,
        layout::pitch_top_rect(),
        "Camera Pitch: Top-Down",
        true,
        doc.pitch == Pitch::TopDown,
    );
    tree.button(NID_ZOOM_1X, layout::zoom_1x_rect(), "Zoom 1x", true, doc.zoom == Zoom::X1);
    tree.button(NID_ZOOM_2X, layout::zoom_2x_rect(), "Zoom 2x", true, doc.zoom == Zoom::X2);

    // 2. Left Tool, Y-Slice Slider & Palette Rail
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
    let slice_val = format!("Y={}", doc.y_slice);
    tree.slider(
        NID_SLICE_SLIDER,
        layout::slice_readout_rect(),
        "Y-Slice Height",
        &slice_val,
        true,
        false,
    );
    tree.button(
        NID_SLICE_INC,
        layout::slice_inc_rect(),
        "Increase Y-Slice Height (W)",
        (doc.y_slice as usize) + 1 < GRID_DIM,
        false,
    );

    let active_sw = doc.palette[doc.active_swatch];
    let pal_val = format!("#{} {}", doc.active_swatch + 1, active_sw.name);
    tree.list(
        NID_PALETTE_LIST,
        layout::active_swatch_bar_rect(),
        "Color Palette",
        &pal_val,
    );
    for i in 0..PALETTE_LEN {
        let sw = doc.palette[i];
        let lbl = format!("Swatch {}: {} (#{})", i + 1, sw.name, sw.hex_string());
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE;
        if doc.active_swatch == i {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_SWATCH_BASE + i as u32,
            NID_PALETTE_LIST,
            Role::Button,
            st,
            layout::swatch_rect(i),
            &lbl,
            "",
        );
    }

    tree.button(
        NID_ROTATE_MODEL,
        layout::rotate_model_rect(),
        "Rotate Model 90 deg Y",
        true,
        false,
    );
    tree.button(NID_FLIP_X, layout::flip_x_rect(), "Flip Model X", true, false);
    tree.button(NID_FLIP_Z, layout::flip_z_rect(), "Flip Model Z", true, false);
    tree.button(NID_CLEAR_GRID, layout::clear_grid_rect(), "Clear Voxel Grid", true, false);
    tree.button(NID_RESET_CAM, layout::reset_cam_rect(), "Reset 3D Camera", true, false);

    // 3. Right Inspector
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
    tree.button(
        NID_INSP_EXPORT_VOX,
        layout::insp_export_vox_rect(),
        "Export /home/model.vox",
        true,
        false,
    );
    tree.button(
        NID_INSP_IMPORT_VOX,
        layout::insp_import_vox_rect(),
        "Import /home/model.vox",
        true,
        false,
    );
    tree.button(
        NID_INSP_EXPORT_OBJ,
        layout::insp_export_obj_rect(),
        "Export /home/model.obj + .mtl",
        true,
        false,
    );
    tree.button(
        NID_INSP_EXPORT_PNG,
        layout::insp_export_png_rect(),
        "Export /home/voxel_render.png",
        true,
        false,
    );
    tree.button(
        NID_INSP_SAVE_JSON,
        layout::insp_save_json_rect(),
        "Save .voxel.json Project",
        true,
        false,
    );
    tree.button(
        NID_INSP_LOAD_JSON,
        layout::insp_load_json_rect(),
        "Load .voxel.json Project",
        true,
        false,
    );
    tree.label_val(
        NID_IO_SUMMARY,
        layout::io_status_card_rect(),
        "I/O Status",
        &doc.last_io_summary,
    );

    // 4. Center 3D Voxel Viewport (`Role::Canvas`) & Status Bar
    let vp_val = format!(
        "16x16x16 | {} vox | Tool:{} | Swatch:#{} | Yaw:{} | Y:{}",
        doc.cached_voxel_count,
        doc.tool.name(),
        doc.active_color_u8(),
        doc.yaw_degrees(),
        doc.y_slice
    );
    let mut vp_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_INVOKE | CAP_SET_VALUE;
    if doc.focus == FocusField::None {
        vp_st |= ST_FOCUSED;
    }
    tree.push(
        NID_VIEWPORT,
        Role::Canvas,
        vp_st,
        VIEWPORT_RECT,
        "3D Voxel Viewport (16x16x16)",
        &vp_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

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

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(!cur)
    } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
        Some(true)
    } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
        Some(false)
    } else {
        None
    }
}

fn parse_tool_name(s: &str) -> Option<Tool> {
    let t = s.trim();
    if verb_eq(t, "attach") || verb_eq(t, "add") || verb_eq(t, "a") {
        Some(Tool::Attach)
    } else if verb_eq(t, "erase") || verb_eq(t, "del") || verb_eq(t, "x") {
        Some(Tool::Erase)
    } else if verb_eq(t, "paint") || verb_eq(t, "p") {
        Some(Tool::Paint)
    } else if verb_eq(t, "box") || verb_eq(t, "boxfill") || verb_eq(t, "b") {
        Some(Tool::BoxFill)
    } else if verb_eq(t, "layer") || verb_eq(t, "layerfill") || verb_eq(t, "l") {
        Some(Tool::LayerFill)
    } else if verb_eq(t, "pick") || verb_eq(t, "eyedropper") || verb_eq(t, "i") {
        Some(Tool::Eyedropper)
    } else {
        None
    }
}

fn parse_swatch_idx(doc: &VoxelDocument, arg: &str) -> Option<usize> {
    let s = arg.trim().strip_prefix('#').unwrap_or(arg.trim()).trim();
    if let Ok(n) = s.parse::<usize>() {
        if (1..=PALETTE_LEN).contains(&n) {
            return Some(n - 1);
        }
        return None;
    }
    for (i, sw) in doc.palette.iter().enumerate() {
        if sw.name.eq_ignore_ascii_case(s) {
            return Some(i);
        }
    }
    None
}

fn handle_slice_adjust(doc: &mut VoxelDocument, raw: &str) -> SemanticOutcome {
    let s = raw
        .trim()
        .strip_prefix("Y=")
        .or_else(|| raw.trim().strip_prefix("y="))
        .unwrap_or(raw.trim())
        .trim();
    let Some(next) = parse_adjust_delta(s, doc.y_slice as i32, 1, 0, (GRID_DIM - 1) as i32) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_y_slice(next as u8);
    SemanticOutcome::Ok
}

fn handle_viewport_scroll(doc: &mut VoxelDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        doc.orbit_yaw(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.orbit_yaw(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.adjust_y_slice(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.adjust_y_slice(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.set_zoom(Zoom::X2);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.set_zoom(Zoom::X1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        doc.reset_camera();
        return SemanticOutcome::Ok;
    }
    handle_slice_adjust(doc, s)
}

fn run_save_json(doc: &mut VoxelDocument, fs: &mut dyn FsBackend, node_id: u32) {
    let path = doc.file_path.clone();
    match doc.save_json_to_fs(fs) {
        Ok(len) => {
            doc.sem_log
                .log_file(0, LogActor::Agent, "json.save", &path, &format!("{len}B"));
        }
        Err(e) => {
            doc.status = format!("Save failed: {e}");
            doc.sem_log.log_error(0, node_id, "json.save", &path, &e);
        }
    }
}

fn run_load_json(doc: &mut VoxelDocument, fs: &dyn FsBackend, node_id: u32) {
    let path = doc.file_path.clone();
    match doc.load_json_from_fs(fs) {
        Ok(n) => {
            doc.sem_log
                .log_file(0, LogActor::Agent, "json.load", &path, &format!("{n} vox"));
        }
        Err(e) => {
            doc.status = format!("Load failed: {e}");
            doc.sem_log.log_error(0, node_id, "json.load", &path, &e);
        }
    }
}

fn run_export_vox(doc: &mut VoxelDocument, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.export_vox_to_fs(fs) {
        Ok(len) => {
            doc.sem_log.log_file(
                0,
                LogActor::Agent,
                "vox.export",
                DEFAULT_VOX_PATH,
                &format!("{len}B"),
            );
        }
        Err(e) => {
            doc.status = format!(".vox export failed: {e}");
            doc.sem_log
                .log_error(0, node_id, "vox.export", DEFAULT_VOX_PATH, &e);
        }
    }
}

fn run_import_vox(doc: &mut VoxelDocument, fs: &dyn FsBackend, node_id: u32) {
    match doc.import_vox_from_fs(fs) {
        Ok(n) => {
            doc.sem_log.log_file(
                0,
                LogActor::Agent,
                "vox.import",
                DEFAULT_VOX_PATH,
                &format!("{n} vox"),
            );
        }
        Err(e) => {
            doc.status = format!(".vox import failed: {e}");
            doc.sem_log
                .log_error(0, node_id, "vox.import", DEFAULT_VOX_PATH, &e);
        }
    }
}

fn run_export_obj(doc: &mut VoxelDocument, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.export_obj_to_fs(fs) {
        Ok((v, q)) => {
            doc.sem_log.log_file(
                0,
                LogActor::Agent,
                "obj.export",
                DEFAULT_OBJ_PATH,
                &format!("{v}v {q}q ({DEFAULT_MTL_PATH})"),
            );
        }
        Err(e) => {
            doc.status = format!(".obj export failed: {e}");
            doc.sem_log
                .log_error(0, node_id, "obj.export", DEFAULT_OBJ_PATH, &e);
        }
    }
}

fn run_export_png(doc: &mut VoxelDocument, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.export_png_to_fs(fs) {
        Ok(len) => {
            doc.sem_log.log_file(
                0,
                LogActor::Agent,
                "png.export",
                DEFAULT_PNG_PATH,
                &format!("{len}B"),
            );
        }
        Err(e) => {
            doc.status = format!("PNG render failed: {e}");
            doc.sem_log
                .log_error(0, node_id, "png.export", DEFAULT_PNG_PATH, &e);
        }
    }
}

/// Execute a Semantic Control v3 command string against `VoxelDocument` + `FsBackend`.
pub fn execute_command(
    doc: &mut VoxelDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    // Core 3D voxel sculpting commands (compat with `exec_viewport_command`)
    if verb_eq(verb, "set")
        || verb_eq(verb, "attach")
        || verb_eq(verb, "erase")
        || verb_eq(verb, "paint")
        || verb_eq(verb, "box")
        || verb_eq(verb, "layer")
        || verb_eq(verb, "click")
    {
        return match doc.exec_viewport_command(raw.trim()) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Viewport cmd error: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tool") {
        let Some(t) = parse_tool_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_tool(t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swatch") || verb_eq(verb, "color") {
        let Some(idx) = parse_swatch_idx(doc, args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_swatch(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "slice") {
        return handle_slice_adjust(doc, args);
    }

    if verb_eq(verb, "yaw") {
        let a = args.trim();
        if verb_eq(a, "left") {
            doc.orbit_yaw(-1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "right") {
            doc.orbit_yaw(1);
            return SemanticOutcome::Ok;
        }
        if let Some(next) = parse_adjust_delta(a, doc.yaw_idx as i32, 1, -64, 64) {
            doc.set_yaw(next.rem_euclid(8) as u8);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "pitch") {
        let a = args.trim();
        if verb_eq(a, "low") || a == "0" {
            doc.set_pitch(Pitch::Low);
        } else if verb_eq(a, "iso") || a == "1" {
            doc.set_pitch(Pitch::Iso);
        } else if verb_eq(a, "top") || verb_eq(a, "topdown") || a == "2" {
            doc.set_pitch(Pitch::TopDown);
        } else if verb_eq(a, "up") {
            doc.set_pitch(doc.pitch.up());
        } else if verb_eq(a, "down") {
            doc.set_pitch(doc.pitch.down());
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        let a = args.trim();
        if verb_eq(a, "1") || verb_eq(a, "1x") || verb_eq(a, "out") {
            doc.set_zoom(Zoom::X1);
        } else if verb_eq(a, "2") || verb_eq(a, "2x") || verb_eq(a, "in") {
            doc.set_zoom(Zoom::X2);
        } else if a.is_empty() || verb_eq(a, "toggle") {
            let next = if doc.zoom == Zoom::X1 { Zoom::X2 } else { Zoom::X1 };
            doc.set_zoom(next);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "camera.reset") || verb_eq(verb, "reset_cam") {
        doc.reset_camera();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sym_x") {
        let Some(v) = parse_bool_toggle(args, doc.sym_x) else {
            return SemanticOutcome::Unsupported;
        };
        if v != doc.sym_x {
            doc.toggle_sym_x();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sym_z") {
        let Some(v) = parse_bool_toggle(args, doc.sym_z) else {
            return SemanticOutcome::Unsupported;
        };
        if v != doc.sym_z {
            doc.toggle_sym_z();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(v) = parse_bool_toggle(args, doc.show_grid) else {
            return SemanticOutcome::Unsupported;
        };
        if v != doc.show_grid {
            doc.toggle_grid();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "slice_guide") {
        let Some(v) = parse_bool_toggle(args, doc.show_slice_guide) else {
            return SemanticOutcome::Unsupported;
        };
        if v != doc.show_slice_guide {
            doc.toggle_slice_guide();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ao") {
        let Some(v) = parse_bool_toggle(args, doc.ao_shading) else {
            return SemanticOutcome::Unsupported;
        };
        if v != doc.ao_shading {
            doc.toggle_ao_shading();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rotate_y") {
        doc.rotate_model_y();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "flip") {
        let a = args.trim();
        if verb_eq(a, "x") {
            doc.flip_model_x();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "z") {
            doc.flip_model_z();
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "clear") {
        doc.clear_grid();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preset") {
        let a = args.trim();
        let p = if verb_eq(a, "tower") || verb_eq(a, "castle") || a == "0" {
            Preset::CastleTower
        } else if verb_eq(a, "mech") || verb_eq(a, "cyber") || a == "1" {
            Preset::CyberMech
        } else if verb_eq(a, "tree") || verb_eq(a, "float") || a == "2" {
            Preset::FloatingTree
        } else if verb_eq(a, "blank") || verb_eq(a, "empty") || a == "3" {
            Preset::BlankGrid
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.load_preset(p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Project path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        run_save_json(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        run_load_json(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_vox") {
        run_export_vox(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "import_vox") {
        run_import_vox(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_obj") {
        run_export_obj(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_png") {
        run_export_png(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: set erase paint box layer tool swatch slice yaw pitch zoom sym_x sym_z preset save export_vox export_obj export_png",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.ensure_rendered();
        doc.status = format!(
            "{} | {} vox ({}f) | tool:{} | #{} | Yaw {} {} {} | Y={}",
            doc.active_preset.name(),
            doc.cached_voxel_count,
            doc.cached_exposed_faces,
            doc.tool.name(),
            doc.active_color_u8(),
            doc.yaw_degrees(),
            doc.pitch.label(),
            doc.zoom.label(),
            doc.y_slice
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` command onto `VoxelDocument` + `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut VoxelDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(
        action,
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select
    );

    match node_id {
        NID_SAVE | NID_INSP_SAVE_JSON if is_click => {
            run_save_json(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_LOAD | NID_INSP_LOAD_JSON if is_click => {
            run_load_json(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_EXPORT_VOX | NID_INSP_EXPORT_VOX if is_click => {
            run_export_vox(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_INSP_IMPORT_VOX if is_click => {
            run_import_vox(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_EXPORT_OBJ | NID_INSP_EXPORT_OBJ if is_click => {
            run_export_obj(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG | NID_INSP_EXPORT_PNG if is_click => {
            run_export_png(doc, fs, node_id);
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
        NID_YAW_LEFT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.orbit_yaw(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => execute_command(doc, fs, &format!("yaw {arg}")),
            _ => SemanticOutcome::Unsupported,
        },
        NID_YAW_RIGHT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.orbit_yaw(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => execute_command(doc, fs, &format!("yaw {arg}")),
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_SLICE_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_y_slice(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_slice_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLICE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_slice_adjust(doc, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLICE_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_y_slice(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_slice_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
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
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_viewport_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_slice_adjust(doc, arg),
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
        NID_PALETTE_LIST | NID_STATS | NID_STATUS | NID_IO_SUMMARY => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        CAP_ADJUST, SCHEMA_JSON_MAX,
    };
    use crate::layout::{WIN_H, WIN_W};
    use studio_io::MemoryFs;

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => {
                                    return Err(format!("bad escape {:?} at {}", other, self.i))
                                }
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn v3_tree_roles_hierarchy_and_all_eight_actions() {
        let mut doc = VoxelDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(NID_VIEWPORT).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_SLICE_SLIDER).unwrap().role, Role::Slider);
        assert_ne!(tree.find(NID_SLICE_SLIDER).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(tree.find(NID_PALETTE_LIST).unwrap().role, Role::List);
        assert_eq!(tree.find(NID_SWATCH_BASE).unwrap().parent_id, NID_PALETTE_LIST);

        // Adjust Y-slice slider
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SLICE_SLIDER, SemanticAction::Adjust("+3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.y_slice, 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SLICE_SLIDER, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.y_slice, 0);

        // Scroll on 3D viewport (orbit yaw, y-slice, zoom, reset)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.yaw_idx, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.y_slice, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("zoom_in")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom, Zoom::X2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Scroll("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.yaw_idx, doc.pitch, doc.zoom), (1, Pitch::Iso, Zoom::X1));

        // Focus on path input and viewport
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.focus, FocusField::FilePath);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VIEWPORT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.focus, FocusField::None);

        // Commands via NID_APP_CTL (Command & SetValue fallback) + NID_VIEWPORT
        for cmd in [
            "clear",
            "tool attach",
            "swatch 14",
            "slice =5",
            "set 4 5 4 14",
            "paint 4 5 4 15",
            "box 1 0 1 3 1 3 2",
            "layer 2 0 2 9",
            "erase 4 5 4",
            "yaw right",
            "yaw left",
            "pitch top",
            "pitch low",
            "pitch iso",
            "zoom 2x",
            "zoom 1x",
            "camera.reset",
            "sym_x on",
            "sym_z on",
            "sym_x off",
            "sym_z off",
            "grid toggle",
            "grid on",
            "slice_guide toggle",
            "slice_guide on",
            "ao off",
            "ao on",
            "rotate_y",
            "flip x",
            "flip z",
            "undo",
            "redo",
            "preset mech",
            "preset tree",
            "preset tower",
            "path /home/v3_cube.voxel.json",
            "save",
            "load",
            "export_vox",
            "import_vox",
            "export_obj",
            "export_png",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {:?}",
                cmd
            );
        }

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("preset blank")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.grid.voxel_count(), 0);

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "tool laser",
            "swatch 99",
            "slice bogus",
            "yaw sideways",
            "pitch upside_down",
            "zoom 9x",
            "sym_x maybe",
            "flip y",
            "preset volcano",
            "set 99 99 99",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = VoxelDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        let mut logger = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("voxelcraft"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            23,
            Some(SemanticAction::SetValue("slice 9")),
            &mut logger,
            3000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        doc.sem_log = logger;

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.y_slice, 9);
        assert_eq!(doc.sem_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(doc.sem_log.last().unwrap().verb, "command");
        assert_eq!(doc.sem_log.last().unwrap().target, "VoxelCraft Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = VoxelDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"voxelcraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&VoxelDocument::new())"
        );
    }
}
