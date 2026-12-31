//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router for TextureStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes `NID_APP_CTL` (`id=1`), `Role::Canvas` (`NID_VIEWPORT_3D`, `NID_CANVAS_2D`),
//! `Role::Slider` (`NID_BRUSH_SLIDER`, `NID_VAL_SLIDER`), `Role::List` (`NID_MATERIALS_LIST`
//! with `parent_id` links), explicit `CAP_*` bits, and full zero-coordinate command control.

use alloc::{format, string::String};

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{AppState, FocusArea, Layout, ALBEDO_SWATCHES};
use crate::mesh3d::MeshKind;
use crate::pbr::{Channel, MaterialPreset};

// ============================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` is reserved!)
// ============================================================================

// Row 1 Toolbar (10..=25)
pub const NID_RESET_STARTER: u32 = 10;
pub const NID_NEW_BLANK: u32 = 11;
pub const NID_UNDO: u32 = 12;
pub const NID_REDO: u32 = 13;
pub const NID_MESH_BASE: u32 = 14; // 14=Sphere, 15=Cube, 16=Cylinder, 17=Torus
pub const NID_ORB_LEFT: u32 = 18;
pub const NID_ORB_RIGHT: u32 = 19;
pub const NID_LIT_LEFT: u32 = 20;
pub const NID_LIT_RIGHT: u32 = 21;
pub const NID_CAM_RESET: u32 = 22;
pub const NID_EXP_PBR: u32 = 23;
pub const NID_EXP_OBJ: u32 = 24;
pub const NID_EXP_ALL: u32 = 25;

// Row 2 Channel Switcher & Smart Generators (30..=41)
pub const NID_CHANNEL_BASE: u32 = 30; // 30..=34 (5 channels)
pub const NID_GEN_EDGE_WEAR: u32 = 35;
pub const NID_GEN_GRIME: u32 = 36;
pub const NID_GEN_PANEL_GRID: u32 = 37;
pub const NID_GEN_BAKE_NORMAL: u32 = 38;
pub const NID_NORM_STRENGTH: u32 = 39;
pub const NID_WRAP_MODE: u32 = 40;
pub const NID_UV_GRID: u32 = 41;

// Left Material & Brush Sidebar (49..=69)
pub const NID_MATERIALS_LIST: u32 = 49; // Role::List container for material items 50..=56
pub const NID_MATERIAL_BASE: u32 = 50; // 50..=56 (7 Material Brush Presets)
pub const NID_BRUSH_MINUS: u32 = 57;
pub const NID_BRUSH_PLUS: u32 = 58;
pub const NID_HARDNESS: u32 = 59;
pub const NID_TILE_2X2: u32 = 60;
pub const NID_VAL_MINUS: u32 = 61;
pub const NID_VAL_PLUS: u32 = 62;
pub const NID_EXPORT_PREFIX: u32 = 63;
pub const NID_MINIMAP_BASE: u32 = 64; // 64=Albedo, 65=Roughness, 66=Metallic, 67=Normal
pub const NID_BRUSH_SLIDER: u32 = 68;
pub const NID_VAL_SLIDER: u32 = 69;

// Center-Left 3D PBR Viewport Controls (70..=80)
pub const NID_VIEWPORT_3D: u32 = 70;
pub const NID_YAW_MINUS: u32 = 71;
pub const NID_YAW_PLUS: u32 = 72;
pub const NID_PITCH_MINUS: u32 = 73;
pub const NID_PITCH_PLUS: u32 = 74;
pub const NID_LIGHT_RIG: u32 = 75;
pub const NID_LIGHT_AZ_MINUS: u32 = 76;
pub const NID_LIGHT_AZ_PLUS: u32 = 77;
pub const NID_TURNTABLE: u32 = 78;
pub const NID_RESET_3D: u32 = 79;
pub const NID_CHECKER_3D: u32 = 80;

// Right 2D Seamless UV Paint Controls (85..=90)
pub const NID_CANVAS_2D: u32 = 85;
pub const NID_FILL_CHANNEL: u32 = 86;
pub const NID_INVERT_HEIGHT: u32 = 87;
pub const NID_SMOOTH_HEIGHT: u32 = 88;
pub const NID_SHARPEN_ALBEDO: u32 = 89;
pub const NID_SHIFT_WRAP_HALF: u32 = 90;

// Bottom Status Bar (95)
pub const NID_STATUS: u32 = 95;

/// Complete declarative Semantic Control v3 command surface for TextureStudio (`NID_APP_CTL = 1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "mesh", args: "<sphere|cube|cyl|torus|next>", summary: "Switch 3D mesh" },
    CommandSpec { verb: "channel", args: "<all|albedo|rough|metal|height>", summary: "Select PBR channel" },
    CommandSpec { verb: "material", args: "<0..6|steel|rust|gold|rubber|neon|rivet|scratch>", summary: "Select material brush" },
    CommandSpec { verb: "brush.size", args: "<+N|-N|=N|min|max>", summary: "Adjust brush radius (2..40)" },
    CommandSpec { verb: "brush.hard", args: "<on|off|toggle>", summary: "Toggle hard/soft brush tip" },
    CommandSpec { verb: "channel.value", args: "<+N|-N|=N|min|max>", summary: "Set paint value (0..255)" },
    CommandSpec { verb: "color", args: "<#RRGGBB|0..7>", summary: "Set albedo hex or swatch" },
    CommandSpec { verb: "wrap", args: "<on|off|toggle>", summary: "Toggle seamless UV wrap" },
    CommandSpec { verb: "tile", args: "<on|off|toggle>", summary: "Toggle 2x2 tile preview" },
    CommandSpec { verb: "grid", args: "<on|off|toggle>", summary: "Toggle 2D UV grid" },
    CommandSpec { verb: "checker", args: "<on|off|toggle>", summary: "Toggle 3D UV checker" },
    CommandSpec { verb: "gen.wear", args: "", summary: "Run Edge Wear generator" },
    CommandSpec { verb: "gen.grime", args: "", summary: "Run Grime Noise generator" },
    CommandSpec { verb: "gen.panels", args: "", summary: "Run 4x4 Panel Grid generator" },
    CommandSpec { verb: "gen.bake", args: "", summary: "Bake Sobel Normal map" },
    CommandSpec { verb: "normal.strength", args: "<1..3|+1|-1|next>", summary: "Set Sobel strength (1x..3x)" },
    CommandSpec { verb: "stroke", args: "<x0>,<y0>,<x1>,<y1>", summary: "Paint UV brush stroke" },
    CommandSpec { verb: "stamp", args: "<x>,<y>", summary: "Stamp procedural rivet" },
    CommandSpec { verb: "fill", args: "", summary: "Fill active PBR channel" },
    CommandSpec { verb: "height.invert", args: "", summary: "Invert height & rebake" },
    CommandSpec { verb: "height.smooth", args: "", summary: "Smooth height & rebake" },
    CommandSpec { verb: "albedo.sharpen", args: "", summary: "Sharpen albedo detail" },
    CommandSpec { verb: "uv.shift", args: "", summary: "Shift UV wrap +128" },
    CommandSpec { verb: "orbit", args: "<yaw>,<pitch>|left|right|up|down|turntable", summary: "Orbit 3D camera" },
    CommandSpec { verb: "light", args: "<azim>,<elev>|left|right|rig", summary: "Rotate light or cycle rig" },
    CommandSpec { verb: "cam.reset", args: "", summary: "Reset 3D camera & light" },
    CommandSpec { verb: "preset.starter", args: "", summary: "Load Sci-Fi Alloy starter" },
    CommandSpec { verb: "preset.blank", args: "", summary: "New blank 256x256 PBR maps" },
    CommandSpec { verb: "undo", args: "", summary: "Undo texture edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo texture edit" },
    CommandSpec { verb: "export.prefix", args: "<name>", summary: "Set export filename prefix" },
    CommandSpec { verb: "export.pbr", args: "", summary: "Export 4-map PBR PNGs" },
    CommandSpec { verb: "export.obj", args: "", summary: "Export Wavefront OBJ+MTL" },
    CommandSpec { verb: "export.all", args: "", summary: "Export PBR PNGs + OBJ/MTL" },
    CommandSpec { verb: "help", args: "", summary: "Show command catalog" },
    CommandSpec { verb: "schema", args: "", summary: "Show Semantic v3 schema info" },
    CommandSpec { verb: "status", args: "", summary: "Show live PBR & log status" },
];

fn push_select_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for TextureStudio.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("texturestudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete, deterministic OS-native Semantic Control v3 tree for TextureStudio Pro.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let ctl_summary = format!(
        "mesh={} ch={} mat={} brush={}px wrap={} rig={}",
        state.mesh.short_label(),
        state.channel.short_label(),
        state.material.short_label(),
        state.brush_size,
        if state.wrap_mode { "ON" } else { "OFF" },
        state.cam.rig.label()
    );
    tree.app_control(l.app_ctl_rect, "TextureStudio Control", &ctl_summary);

    // 1. Row 1 Toolbar
    tree.button(NID_RESET_STARTER, l.btn_reset_starter, "Load Sci-Fi Alloy Starter", true, false);
    tree.button(NID_NEW_BLANK, l.btn_blank, "New Blank PBR Maps", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.maps.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.maps.redo_len() > 0, false);
    for (i, &(mk, rect)) in l.mesh_btns.iter().enumerate() {
        let lbl = format!("Mesh {}", mk.label());
        push_select_button(&mut tree, NID_MESH_BASE + i as u32, rect, &lbl, state.mesh == mk);
    }
    tree.button(NID_ORB_LEFT, l.btn_orb_left, "Orbit Left", true, false);
    tree.button(NID_ORB_RIGHT, l.btn_orb_right, "Orbit Right", true, false);
    tree.button(NID_LIT_LEFT, l.btn_lit_left, "Rotate Light Left", true, false);
    tree.button(NID_LIT_RIGHT, l.btn_lit_right, "Rotate Light Right", true, false);
    tree.button(NID_CAM_RESET, l.btn_cam_reset, "Reset Camera & Light", true, false);
    tree.button(NID_EXP_PBR, l.btn_exp_pbr, "Export 4-Map PBR PNGs", true, false);
    tree.button(NID_EXP_OBJ, l.btn_exp_obj, "Export OBJ + MTL", true, false);
    tree.button(NID_EXP_ALL, l.btn_exp_all, "Export Full PBR + OBJ Pack", true, false);

    // 2. Row 2 Channels & Smart Generators
    for (i, &(ch, rect)) in l.channel_btns.iter().enumerate() {
        let lbl = format!("Channel: {}", ch.label());
        push_select_button(&mut tree, NID_CHANNEL_BASE + i as u32, rect, &lbl, state.channel == ch);
    }
    tree.button(NID_GEN_EDGE_WEAR, l.btn_gen_wear, "Smart Generator: Edge Wear", true, false);
    tree.button(NID_GEN_GRIME, l.btn_gen_grime, "Smart Generator: Grime Noise", true, false);
    tree.button(NID_GEN_PANEL_GRID, l.btn_gen_panels, "Smart Generator: Panel Grid", true, false);
    tree.button(NID_GEN_BAKE_NORMAL, l.btn_gen_bake, "Bake Height-to-Normal Sobel", true, false);
    tree.push(
        NID_NORM_STRENGTH,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        l.btn_norm_str,
        "Normal Map Strength",
        &format!("{}x", state.maps.normal_strength),
    );
    tree.checkbox(NID_WRAP_MODE, l.btn_wrap, "Seamless Wrap Painting", state.wrap_mode, true);
    tree.checkbox(NID_UV_GRID, l.btn_uv_grid, "2D UV Grid Overlay", state.uv_grid, true);

    // 3. Left Material List (`parent_id`), Brush & Value Sliders, Export Prefix, Mini-Maps
    tree.list(
        NID_MATERIALS_LIST,
        l.materials_list_rect,
        "Material Brushes",
        state.material.label(),
    );
    for (i, &(mat, rect)) in l.material_btns.iter().enumerate() {
        let lbl = format!("Material: {}", mat.label());
        tree.list_item_in(
            NID_MATERIAL_BASE + i as u32,
            NID_MATERIALS_LIST,
            rect,
            &lbl,
            mat.short_label(),
            state.channel == Channel::AllPbr && state.material == mat,
        );
    }
    tree.slider(
        NID_BRUSH_SLIDER,
        l.brush_slider_rect,
        "Brush Size",
        &format!("{}px", state.brush_size),
        true,
        false,
    );
    tree.push(
        NID_BRUSH_MINUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
        l.btn_brush_minus,
        "Brush Size -",
        &format!("{}px", state.brush_size),
    );
    tree.push(
        NID_BRUSH_PLUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
        l.btn_brush_plus,
        "Brush Size +",
        &format!("{}px", state.brush_size),
    );
    tree.checkbox(NID_HARDNESS, l.btn_hardness, "Hard Brush Tip", state.brush_hard, true);
    tree.checkbox(NID_TILE_2X2, l.btn_tile_2x2, "Tile 2x2 UV Preview", state.tile_2x2, true);
    tree.slider(
        NID_VAL_SLIDER,
        l.val_slider_rect,
        "Channel Paint Value",
        &format!("{}", state.channel_value),
        true,
        false,
    );
    tree.push(
        NID_VAL_MINUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
        l.btn_val_minus,
        "Channel Value -",
        &format!("{}", state.channel_value),
    );
    tree.push(
        NID_VAL_PLUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
        l.btn_val_plus,
        "Channel Value +",
        &format!("{}", state.channel_value),
    );
    tree.textbox(
        NID_EXPORT_PREFIX,
        l.prefix_box,
        "Export Filename Prefix",
        &state.export_prefix,
        state.focus == FocusArea::PrefixBox,
    );
    let mini_meta = [
        ("Inspect Albedo Map", Channel::Albedo),
        ("Inspect Roughness Map", Channel::Roughness),
        ("Inspect Metallic Map", Channel::Metallic),
        ("Inspect Normal Map", Channel::HeightNormal),
    ];
    for (i, &(lbl, ch)) in mini_meta.iter().enumerate() {
        push_select_button(&mut tree, NID_MINIMAP_BASE + i as u32, l.mini_maps[i], lbl, state.channel == ch);
    }

    // 4. Center-Left 3D PBR Preview Viewport (`Role::Canvas`)
    let val_3d = format!(
        "Mesh: {} | Yaw {} Pitch {} | Light {} | Rig: {}",
        state.mesh.label(),
        state.cam.yaw_deg,
        state.cam.pitch_deg,
        state.cam.light_azim_deg,
        state.cam.rig.label()
    );
    let mut st_3d = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if state.focus == FocusArea::Viewport3D {
        st_3d |= ST_FOCUSED;
    }
    tree.push(
        NID_VIEWPORT_3D,
        Role::Canvas,
        st_3d,
        l.viewport_3d,
        "3D PBR Preview Viewport",
        &val_3d,
    );
    tree.button(NID_YAW_MINUS, l.btn_yaw_minus, "Orbit Yaw -15", true, false);
    tree.button(NID_YAW_PLUS, l.btn_yaw_plus, "Orbit Yaw +15", true, false);
    tree.button(NID_PITCH_MINUS, l.btn_pitch_minus, "Orbit Pitch -12", true, false);
    tree.button(NID_PITCH_PLUS, l.btn_pitch_plus, "Orbit Pitch +12", true, false);
    tree.push(
        NID_LIGHT_RIG,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT,
        l.btn_light_rig,
        "Studio Lighting Rig",
        state.cam.rig.label(),
    );
    tree.button(NID_LIGHT_AZ_MINUS, l.btn_light_az_minus, "Light Azimuth -20", true, false);
    tree.button(NID_LIGHT_AZ_PLUS, l.btn_light_az_plus, "Light Azimuth +20", true, false);
    tree.button(NID_TURNTABLE, l.btn_turntable, "Turntable Step +30", true, false);
    tree.button(NID_RESET_3D, l.btn_reset_3d, "Reset 3D View", true, false);
    tree.checkbox(NID_CHECKER_3D, l.btn_3d_checker, "3D UV Checker", state.cam.uv_checker, true);

    // 5. Right 2D Seamless UV Paint Canvas (`Role::Canvas`)
    let val_2d = format!(
        "256x256 | Ch: {} | Mat: {} | Brush {}px {} | Wrap:{}",
        state.channel.short_label(),
        state.material.short_label(),
        state.brush_size,
        if state.brush_hard { "Hard" } else { "Soft" },
        if state.wrap_mode { "ON" } else { "OFF" }
    );
    let mut st_2d = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if state.focus == FocusArea::Canvas2D {
        st_2d |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS_2D,
        Role::Canvas,
        st_2d,
        l.canvas_2d,
        "2D Seamless UV Paint Canvas",
        &val_2d,
    );
    tree.button(NID_FILL_CHANNEL, l.btn_fill_ch, "Fill Active Channel", true, false);
    tree.button(NID_INVERT_HEIGHT, l.btn_inv_h, "Invert Height Map", true, false);
    tree.button(NID_SMOOTH_HEIGHT, l.btn_smooth_h, "Smooth Height Map", true, false);
    tree.button(NID_SHARPEN_ALBEDO, l.btn_sharpen, "Sharpen Albedo", true, false);
    tree.button(NID_SHIFT_WRAP_HALF, l.btn_shift_half, "Shift UV Wrap +128", true, false);

    // 6. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

fn parse_toggle_arg(arg: &str, current: bool) -> Option<bool> {
    let t = arg.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("toggle") {
        Some(!current)
    } else if t.eq_ignore_ascii_case("on") || t.eq_ignore_ascii_case("true") || t == "1" {
        Some(true)
    } else if t.eq_ignore_ascii_case("off") || t.eq_ignore_ascii_case("false") || t == "0" {
        Some(false)
    } else {
        None
    }
}

fn adjust_brush_slider(state: &mut AppState, arg: &str) -> bool {
    let cleaned = arg.trim().trim_end_matches("px");
    if let Some(val) = parse_adjust_delta(cleaned, state.brush_size, 2, 2, 40) {
        state.set_brush_size(val);
        true
    } else {
        false
    }
}

fn adjust_val_slider(state: &mut AppState, arg: &str) -> bool {
    if let Some(val) = parse_adjust_delta(arg.trim(), state.channel_value as i32, 16, 0, 255) {
        state.set_channel_value(val as u8);
        true
    } else {
        false
    }
}

fn adjust_normal_strength(state: &mut AppState, arg: &str) -> bool {
    let t = arg.trim().trim_end_matches('x');
    if t.is_empty() || t.eq_ignore_ascii_case("next") {
        state.cycle_normal_strength();
        return true;
    }
    if let Some(val) = parse_adjust_delta(t, state.maps.normal_strength as i32, 1, 1, 3) {
        state.set_normal_strength(val as u8);
        true
    } else {
        false
    }
}

fn scroll_3d_viewport(state: &mut AppState, dir: &str) -> bool {
    let d = dir.trim();
    if d.eq_ignore_ascii_case("left") || d.eq_ignore_ascii_case("dec") {
        state.orbit(-15, 0);
        true
    } else if d.eq_ignore_ascii_case("right") || d.eq_ignore_ascii_case("inc") {
        state.orbit(15, 0);
        true
    } else if d.eq_ignore_ascii_case("up") {
        state.orbit(0, 12);
        true
    } else if d.eq_ignore_ascii_case("down") {
        state.orbit(0, -12);
        true
    } else if d.eq_ignore_ascii_case("turntable") {
        state.orbit(30, 0);
        true
    } else if let Some(val) = parse_adjust_delta(d, state.cam.yaw_deg, 15, -360, 720) {
        let dyaw = val - state.cam.yaw_deg;
        state.orbit(dyaw, 0);
        true
    } else {
        false
    }
}

/// Execute a declarative command verb on `NID_APP_CTL`.
pub fn handle_app_command(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    let ts = state.clock_ms();
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "mesh") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("next") {
            state.cycle_mesh();
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "mesh", state.mesh.label(), "cycled");
            return SemanticOutcome::Ok;
        }
        let mk = if a.eq_ignore_ascii_case("sphere") || a == "0" {
            MeshKind::Sphere
        } else if a.eq_ignore_ascii_case("cube") || a == "1" {
            MeshKind::Cube
        } else if a.eq_ignore_ascii_case("cylinder") || a.eq_ignore_ascii_case("cyl") || a == "2" {
            MeshKind::Cylinder
        } else if a.eq_ignore_ascii_case("torus") || a == "3" {
            MeshKind::Torus
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_mesh(mk);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "mesh", mk.label(), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "channel") {
        let a = args.trim();
        let ch = if a.eq_ignore_ascii_case("all") || a.eq_ignore_ascii_case("pbr") || a == "0" {
            Channel::AllPbr
        } else if a.eq_ignore_ascii_case("albedo") || a.eq_ignore_ascii_case("alb") || a == "1" {
            Channel::Albedo
        } else if a.eq_ignore_ascii_case("roughness") || a.eq_ignore_ascii_case("rough") || a == "2" {
            Channel::Roughness
        } else if a.eq_ignore_ascii_case("metallic") || a.eq_ignore_ascii_case("metal") || a == "3" {
            Channel::Metallic
        } else if a.eq_ignore_ascii_case("height") || a.eq_ignore_ascii_case("normal") || a == "4" {
            Channel::HeightNormal
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_channel(ch);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "channel", ch.short_label(), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "material") || verb_eq(verb, "mat") {
        let a = args.trim();
        let mat = if let Ok(idx) = a.parse::<usize>() {
            if idx >= MaterialPreset::ALL.len() {
                return SemanticOutcome::Unsupported;
            }
            MaterialPreset::ALL[idx]
        } else if a.eq_ignore_ascii_case("steel") {
            MaterialPreset::PaintedSteel
        } else if a.eq_ignore_ascii_case("rust") {
            MaterialPreset::RustyIron
        } else if a.eq_ignore_ascii_case("gold") {
            MaterialPreset::GoldFoil
        } else if a.eq_ignore_ascii_case("rubber") {
            MaterialPreset::MatteRubber
        } else if a.eq_ignore_ascii_case("neon") {
            MaterialPreset::NeonEmission
        } else if a.eq_ignore_ascii_case("rivet") {
            MaterialPreset::RivetStamp
        } else if a.eq_ignore_ascii_case("scratch") {
            MaterialPreset::ScratchEraser
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.set_material(mat);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "material", mat.short_label(), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "brush.size") || verb_eq(verb, "brush") {
        if adjust_brush_slider(state, args) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "brush.size", "brush", &format!("{}px", state.brush_size));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "brush.hard") {
        let Some(target) = parse_toggle_arg(args, state.brush_hard) else {
            return SemanticOutcome::Unsupported;
        };
        if state.brush_hard != target {
            state.toggle_hardness();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "brush.hard", "brush", if state.brush_hard { "hard" } else { "soft" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "channel.value") || verb_eq(verb, "val") {
        if adjust_val_slider(state, args) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "channel.value", "value", &format!("{}", state.channel_value));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "color") {
        let a = args.trim();
        if let Ok(idx) = a.parse::<usize>() {
            if let Some(&col) = ALBEDO_SWATCHES.get(idx) {
                state.custom_albedo = col;
                state.channel = Channel::Albedo;
                state.status = format!("Selected Albedo swatch #{}", idx + 1);
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "color", &format!("swatch#{idx}"), "selected");
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        if state.execute_uv_command(&format!("color {a}")) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "color", a, "applied");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "wrap") {
        let Some(target) = parse_toggle_arg(args, state.wrap_mode) else {
            return SemanticOutcome::Unsupported;
        };
        if state.wrap_mode != target {
            state.toggle_wrap();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "wrap", "uv", if state.wrap_mode { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tile") {
        let Some(target) = parse_toggle_arg(args, state.tile_2x2) else {
            return SemanticOutcome::Unsupported;
        };
        if state.tile_2x2 != target {
            state.toggle_tile_2x2();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "tile", "2x2", if state.tile_2x2 { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(target) = parse_toggle_arg(args, state.uv_grid) else {
            return SemanticOutcome::Unsupported;
        };
        if state.uv_grid != target {
            state.toggle_uv_grid();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "grid", "uv", if state.uv_grid { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "checker") {
        let Some(target) = parse_toggle_arg(args, state.cam.uv_checker) else {
            return SemanticOutcome::Unsupported;
        };
        if state.cam.uv_checker != target {
            state.toggle_3d_checker();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "checker", "3d", if state.cam.uv_checker { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "gen.wear") {
        state.run_edge_wear();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "gen.wear", "pbr", "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "gen.grime") {
        state.run_grime_noise();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "gen.grime", "pbr", "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "gen.panels") {
        state.run_panel_grid();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "gen.panels", "pbr", "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "gen.bake") {
        state.run_bake_normal();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "gen.bake", "normal", "baked");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "normal.strength") {
        if adjust_normal_strength(state, args) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "normal.strength", "sobel", &format!("{}x", state.maps.normal_strength));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "stroke") {
        if state.execute_uv_command(&format!("stroke {}", args.trim())) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "stroke", "canvas_2d", args.trim());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "stamp") {
        if state.execute_uv_command(&format!("stamp {}", args.trim())) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "stamp", "rivet", args.trim());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "fill") {
        state.fill_active_channel();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "fill", state.channel.short_label(), "filled");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "height.invert") {
        state.invert_height();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "height.invert", "height", "inverted");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "height.smooth") {
        state.smooth_height();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "height.smooth", "height", "smoothed");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "albedo.sharpen") {
        state.sharpen_albedo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "albedo.sharpen", "albedo", "sharpened");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "uv.shift") {
        state.shift_wrap_half();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "uv.shift", "uv", "+128,+128");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "orbit") {
        let a = args.trim();
        if state.execute_3d_command(&format!("orbit {a}")) || scroll_3d_viewport(state, a) {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "orbit", "3d", &format!("{},{}", state.cam.yaw_deg, state.cam.pitch_deg));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "light") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("left") {
            state.rotate_light(-20, 0);
        } else if a.eq_ignore_ascii_case("right") {
            state.rotate_light(20, 0);
        } else if a.eq_ignore_ascii_case("rig") {
            state.cycle_light_rig();
        } else if !state.execute_3d_command(&format!("light {a}")) {
            return SemanticOutcome::Unsupported;
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "light", "3d", &format!("az={} rig={}", state.cam.light_azim_deg, state.cam.rig.label()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cam.reset") {
        state.reset_camera();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cam.reset", "3d", "reset");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "preset.starter") {
        state.reset_starter();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset.starter", "pbr", "scifi_alloy");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "preset.blank") {
        state.new_blank();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset.blank", "pbr", "blank");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        state.undo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "maps", &format!("rem={}", state.maps.undo_len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        state.redo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "maps", &format!("rem={}", state.maps.redo_len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.prefix") {
        let p = parse_kv_arg(args, "name").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_export_prefix(p);
        state.status = format!("Export prefix set to '{}'", state.export_prefix);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.prefix", &state.export_prefix.clone(), "updated");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.pbr") {
        if let Err(e) = state.export_pbr_pngs(fs) {
            state.status = format!("Export PBR failed: {}", e);
        } else {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.pbr", &state.sanitized_prefix(), "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.obj") {
        if let Err(e) = state.export_obj_mtl(fs) {
            state.status = format!("Export OBJ/MTL failed: {}", e);
        } else {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.obj", &state.sanitized_prefix(), "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.all") {
        if let Err(e) = state.export_full_pack(fs) {
            state.status = format!("Export Pack failed: {}", e);
        } else {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.all", &state.sanitized_prefix(), "exported");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.status = format!(
            "TextureStudio commands ({}): mesh, channel, material, brush.size, gen.*, stroke, stamp, orbit, light, export.*, schema, status",
            COMMANDS.len()
        );
        state.sem_log.log_state(ts, "cmd.help", "texturestudio", "listed commands");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(state, l);
        state.status = format!(
            "Schema v3: texturestudio v{} ({} cmds, {} bytes JSON)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            json.len()
        );
        state.sem_log.log_state(ts, "cmd.schema", "texturestudio", &format!("{}B", json.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let tail = state.sem_log.summary_text();
        state.status = format!(
            "TextureStudio: {} | {} | {} | brush={}px | wrap={} | log: {}",
            state.mesh.label(),
            state.channel.short_label(),
            state.material.short_label(),
            state.brush_size,
            if state.wrap_mode { "ON" } else { "OFF" },
            if tail.is_empty() { "clean" } else { &tail }
        );
        state.sem_log.log_state(ts, "cmd.status", "texturestudio", "reported status");
        return SemanticOutcome::Ok;
    }

    state.status = format!("Unknown command '{}' (try 'help')", verb);
    state.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Command(cmd) => {
            if node_id == NID_APP_CTL {
                return handle_app_command(state, l, fs, cmd);
            }
            if node_id == NID_VIEWPORT_3D {
                state.focus = FocusArea::Viewport3D;
                return if state.execute_3d_command(cmd) || handle_app_command(state, l, fs, cmd) == SemanticOutcome::Ok {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                };
            }
            if node_id == NID_CANVAS_2D {
                state.focus = FocusArea::Canvas2D;
                return if state.execute_uv_command(cmd) || handle_app_command(state, l, fs, cmd) == SemanticOutcome::Ok {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                };
            }
            return SemanticOutcome::Unsupported;
        }
        SemanticAction::SetValue(val) if node_id == NID_APP_CTL => {
            return handle_app_command(state, l, fs, val);
        }
        SemanticAction::Focus => {
            return match node_id {
                NID_APP_CTL | NID_MATERIALS_LIST | NID_BRUSH_SLIDER | NID_VAL_SLIDER => {
                    SemanticOutcome::Ok
                }
                NID_EXPORT_PREFIX => {
                    state.focus = FocusArea::PrefixBox;
                    SemanticOutcome::Ok
                }
                NID_VIEWPORT_3D => {
                    state.focus = FocusArea::Viewport3D;
                    SemanticOutcome::Ok
                }
                NID_CANVAS_2D => {
                    state.focus = FocusArea::Canvas2D;
                    SemanticOutcome::Ok
                }
                NID_RESET_STARTER..=NID_EXP_ALL
                | NID_CHANNEL_BASE..=NID_UV_GRID
                | NID_MATERIAL_BASE..=67
                | NID_YAW_MINUS..=NID_CHECKER_3D
                | NID_FILL_CHANNEL..=NID_SHIFT_WRAP_HALF => SemanticOutcome::Ok,
                _ => SemanticOutcome::NotFound,
            };
        }
        SemanticAction::Scroll(dir) => {
            return match node_id {
                NID_VIEWPORT_3D | NID_APP_CTL => {
                    if scroll_3d_viewport(state, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_CANVAS_2D => {
                    let d = dir.trim();
                    if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("in") || d.eq_ignore_ascii_case("right") {
                        state.adjust_brush_size(2);
                        SemanticOutcome::Ok
                    } else if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("out") || d.eq_ignore_ascii_case("left") {
                        state.adjust_brush_size(-2);
                        SemanticOutcome::Ok
                    } else if adjust_brush_slider(state, d) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        SemanticAction::Adjust(delta) => {
            return match node_id {
                NID_BRUSH_SLIDER | NID_BRUSH_MINUS | NID_BRUSH_PLUS | NID_CANVAS_2D => {
                    if adjust_brush_slider(state, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_VAL_SLIDER | NID_VAL_MINUS | NID_VAL_PLUS => {
                    if adjust_val_slider(state, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_NORM_STRENGTH => {
                    if adjust_normal_strength(state, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_VIEWPORT_3D => {
                    if scroll_3d_viewport(state, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Invoke | SemanticAction::Select => handle_app_command(state, l, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_STARTER => match action {
            SemanticAction::Invoke => { state.reset_starter(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW_BLANK => match action {
            SemanticAction::Invoke => { state.new_blank(); SemanticOutcome::Ok }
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
        id if (NID_MESH_BASE..NID_MESH_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_MESH_BASE) as usize;
                state.set_mesh(MeshKind::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ORB_LEFT | NID_YAW_MINUS => match action {
            SemanticAction::Invoke => { state.orbit(-15, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ORB_RIGHT | NID_YAW_PLUS => match action {
            SemanticAction::Invoke => { state.orbit(15, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PITCH_MINUS => match action {
            SemanticAction::Invoke => { state.orbit(0, -12); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PITCH_PLUS => match action {
            SemanticAction::Invoke => { state.orbit(0, 12); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIT_LEFT | NID_LIGHT_AZ_MINUS => match action {
            SemanticAction::Invoke => { state.rotate_light(-20, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIT_RIGHT | NID_LIGHT_AZ_PLUS => match action {
            SemanticAction::Invoke => { state.rotate_light(20, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAM_RESET | NID_RESET_3D => match action {
            SemanticAction::Invoke => { state.reset_camera(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PBR => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pbr_pngs(fs) {
                    state.status = format!("Export PBR failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_OBJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_obj_mtl(fs) {
                    state.status = format!("Export OBJ/MTL failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_ALL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_full_pack(fs) {
                    state.status = format!("Export Pack failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CHANNEL_BASE..NID_CHANNEL_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_CHANNEL_BASE) as usize;
                state.set_channel(Channel::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GEN_EDGE_WEAR => match action {
            SemanticAction::Invoke => { state.run_edge_wear(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GEN_GRIME => match action {
            SemanticAction::Invoke => { state.run_grime_noise(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GEN_PANEL_GRID => match action {
            SemanticAction::Invoke => { state.run_panel_grid(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GEN_BAKE_NORMAL => match action {
            SemanticAction::Invoke => { state.run_bake_normal(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NORM_STRENGTH => match action {
            SemanticAction::Invoke => { state.cycle_normal_strength(); SemanticOutcome::Ok }
            SemanticAction::SetValue(arg) => {
                if adjust_normal_strength(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WRAP_MODE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => { state.toggle_wrap(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UV_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => { state.toggle_uv_grid(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_MATERIALS_LIST => match action {
            SemanticAction::Invoke | SemanticAction::Select => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MATERIAL_BASE..NID_MATERIAL_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_MATERIAL_BASE) as usize;
                state.set_material(MaterialPreset::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRUSH_SLIDER => match action {
            SemanticAction::SetValue(v) => {
                if adjust_brush_slider(state, v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                state.adjust_brush_size(2);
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
        NID_TILE_2X2 => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => { state.toggle_tile_2x2(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VAL_SLIDER => match action {
            SemanticAction::SetValue(v) => {
                if adjust_val_slider(state, v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                state.adjust_channel_value(16);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VAL_MINUS => match action {
            SemanticAction::Invoke => { state.adjust_channel_value(-16); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VAL_PLUS => match action {
            SemanticAction::Invoke => { state.adjust_channel_value(16); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PREFIX => match action {
            SemanticAction::SetValue(v) => {
                state.set_export_prefix(v);
                state.status = format!("Export prefix set to '{}'", state.export_prefix);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusArea::PrefixBox;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MINIMAP_BASE..NID_MINIMAP_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let ch = match id - NID_MINIMAP_BASE {
                    0 => Channel::Albedo,
                    1 => Channel::Roughness,
                    2 => Channel::Metallic,
                    _ => Channel::HeightNormal,
                };
                state.set_channel(ch);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEWPORT_3D => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusArea::Viewport3D;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Viewport3D;
                if state.execute_3d_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIGHT_RIG => match action {
            SemanticAction::Invoke | SemanticAction::Select => { state.cycle_light_rig(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TURNTABLE => match action {
            SemanticAction::Invoke => { state.orbit(30, 0); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHECKER_3D => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => { state.toggle_3d_checker(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS_2D => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focus = FocusArea::Canvas2D;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Canvas2D;
                if state.execute_uv_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILL_CHANNEL => match action {
            SemanticAction::Invoke => { state.fill_active_channel(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INVERT_HEIGHT => match action {
            SemanticAction::Invoke => { state.invert_height(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SMOOTH_HEIGHT => match action {
            SemanticAction::Invoke => { state.smooth_height(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHARPEN_ALBEDO => match action {
            SemanticAction::Invoke => { state.sharpen_albedo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHIFT_WRAP_HALF => match action {
            SemanticAction::Invoke => { state.shift_wrap_half(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
