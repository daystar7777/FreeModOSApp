//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for TextureStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 58 labeled interactive controls (<= 96 `MAX_NODES`) covering 3D meshes, PBR channels,
//! Material presets, Brush controls, Wrap painting, Smart Generators, Camera/Light rotation,
//! Export Prefix, and full 4-map PBR PNG + Wavefront OBJ/MTL export.

use alloc::format;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::engine::{AppState, FocusArea, Layout};
use crate::mesh3d::MeshKind;
use crate::pbr::{Channel, MaterialPreset};

// ============================================================================
// Stable Semantic Node IDs (59 total nodes: 58 interactive + 1 status)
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

// Left Material & Brush Sidebar (50..=67)
pub const NID_MATERIAL_BASE: u32 = 50; // 50..=56 (7 Material Brush Presets)
pub const NID_BRUSH_MINUS: u32 = 57;
pub const NID_BRUSH_PLUS: u32 = 58;
pub const NID_HARDNESS: u32 = 59;
pub const NID_TILE_2X2: u32 = 60;
pub const NID_VAL_MINUS: u32 = 61;
pub const NID_VAL_PLUS: u32 = 62;
pub const NID_EXPORT_PREFIX: u32 = 63;
pub const NID_MINIMAP_BASE: u32 = 64; // 64=Albedo, 65=Roughness, 66=Metallic, 67=Normal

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

/// Build the complete, deterministic OS-native `SemanticTree` for TextureStudio Pro.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Row 1 Toolbar
    tree.button(NID_RESET_STARTER, l.btn_reset_starter, "Load Sci-Fi Alloy Starter", true, false);
    tree.button(NID_NEW_BLANK, l.btn_blank, "New Blank PBR Maps", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.maps.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.maps.redo_len() > 0, false);
    for (i, &(mk, rect)) in l.mesh_btns.iter().enumerate() {
        let lbl = format!("Mesh {}", mk.label());
        tree.button(NID_MESH_BASE + i as u32, rect, &lbl, true, state.mesh == mk);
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
        tree.button(NID_CHANNEL_BASE + i as u32, rect, &lbl, true, state.channel == ch);
    }
    tree.button(NID_GEN_EDGE_WEAR, l.btn_gen_wear, "Smart Generator: Edge Wear", true, false);
    tree.button(NID_GEN_GRIME, l.btn_gen_grime, "Smart Generator: Grime Noise", true, false);
    tree.button(NID_GEN_PANEL_GRID, l.btn_gen_panels, "Smart Generator: Panel Grid", true, false);
    tree.button(NID_GEN_BAKE_NORMAL, l.btn_gen_bake, "Bake Height-to-Normal Sobel", true, false);
    tree.push(
        NID_NORM_STRENGTH,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_norm_str,
        "Normal Map Strength",
        &format!("{}x", state.maps.normal_strength),
    );
    tree.checkbox(NID_WRAP_MODE, l.btn_wrap, "Seamless Wrap Painting", state.wrap_mode, true);
    tree.checkbox(NID_UV_GRID, l.btn_uv_grid, "2D UV Grid Overlay", state.uv_grid, true);

    // 3. Left Material & Brush Sidebar
    for (i, &(mat, rect)) in l.material_btns.iter().enumerate() {
        let lbl = format!("Material: {}", mat.label());
        tree.button(
            NID_MATERIAL_BASE + i as u32,
            rect,
            &lbl,
            true,
            state.channel == Channel::AllPbr && state.material == mat,
        );
    }
    tree.push(
        NID_BRUSH_MINUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_brush_minus,
        "Brush Size -",
        &format!("{}px", state.brush_size),
    );
    tree.push(
        NID_BRUSH_PLUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_brush_plus,
        "Brush Size +",
        &format!("{}px", state.brush_size),
    );
    tree.checkbox(NID_HARDNESS, l.btn_hardness, "Hard Brush Tip", state.brush_hard, true);
    tree.checkbox(NID_TILE_2X2, l.btn_tile_2x2, "Tile 2x2 UV Preview", state.tile_2x2, true);
    tree.push(
        NID_VAL_MINUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_val_minus,
        "Channel Value -",
        &format!("{}", state.channel_value),
    );
    tree.push(
        NID_VAL_PLUS,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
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
        tree.button(NID_MINIMAP_BASE + i as u32, l.mini_maps[i], lbl, true, state.channel == ch);
    }

    // 4. Center-Left 3D PBR Preview Viewport
    let val_3d = format!(
        "Mesh: {} | Yaw {} Pitch {} | Light {} | Rig: {}",
        state.mesh.label(),
        state.cam.yaw_deg,
        state.cam.pitch_deg,
        state.cam.light_azim_deg,
        state.cam.rig.label()
    );
    tree.document(
        NID_VIEWPORT_3D,
        l.viewport_3d,
        "3D PBR Preview Viewport",
        &val_3d,
        state.focus == FocusArea::Viewport3D,
    );
    tree.button(NID_YAW_MINUS, l.btn_yaw_minus, "Orbit Yaw -15", true, false);
    tree.button(NID_YAW_PLUS, l.btn_yaw_plus, "Orbit Yaw +15", true, false);
    tree.button(NID_PITCH_MINUS, l.btn_pitch_minus, "Orbit Pitch -12", true, false);
    tree.button(NID_PITCH_PLUS, l.btn_pitch_plus, "Orbit Pitch +12", true, false);
    tree.push(
        NID_LIGHT_RIG,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
        l.btn_light_rig,
        "Studio Lighting Rig",
        state.cam.rig.label(),
    );
    tree.button(NID_LIGHT_AZ_MINUS, l.btn_light_az_minus, "Light Azimuth -20", true, false);
    tree.button(NID_LIGHT_AZ_PLUS, l.btn_light_az_plus, "Light Azimuth +20", true, false);
    tree.button(NID_TURNTABLE, l.btn_turntable, "Turntable Step +30", true, false);
    tree.button(NID_RESET_3D, l.btn_reset_3d, "Reset 3D View", true, false);
    tree.checkbox(NID_CHECKER_3D, l.btn_3d_checker, "3D UV Checker", state.cam.uv_checker, true);

    // 5. Right 2D Seamless UV Paint Canvas
    let val_2d = format!(
        "256x256 | Ch: {} | Mat: {} | Brush {}px {} | Wrap:{}",
        state.channel.short_label(),
        state.material.short_label(),
        state.brush_size,
        if state.brush_hard { "Hard" } else { "Soft" },
        if state.wrap_mode { "ON" } else { "OFF" }
    );
    tree.document(
        NID_CANVAS_2D,
        l.canvas_2d,
        "2D Seamless UV Paint Canvas",
        &val_2d,
        state.focus == FocusArea::Canvas2D,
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

/// Dispatch an incoming `OP_SEMANTIC_ACT` action directly against `AppState` and `FsBackend`.
pub fn handle_semantic_act(
    state: &mut AppState,
    _l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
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
        id if (NID_MATERIAL_BASE..NID_MATERIAL_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_MATERIAL_BASE) as usize;
                state.set_material(MaterialPreset::ALL[idx]);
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
        NID_VAL_MINUS => match action {
            SemanticAction::Invoke => { state.adjust_channel_value(-16); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VAL_PLUS => match action {
            SemanticAction::Invoke => { state.adjust_channel_value(16); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PREFIX => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::PrefixBox;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_export_prefix(v);
                state.status = format!("Export prefix set to '{}'", state.export_prefix);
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
            SemanticAction::Focus | SemanticAction::Invoke => {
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
            SemanticAction::Invoke => { state.cycle_light_rig(); SemanticOutcome::Ok }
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
            SemanticAction::Focus | SemanticAction::Invoke => {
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
