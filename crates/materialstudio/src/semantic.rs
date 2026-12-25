//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for MaterialStudio Pro.
//!
//! Exposes 55+ labeled interactive controls (strictly >= 38, strictly <= 96 `MAX_NODES`)
//! covering presets, all 7 generators, all 6 filters, node graph canvas & nodes, all 7 node
//! parameters (-/+), mode/palette, 3D PBR sphere light angle, 5 PBR channel previews,
//! 2x2 tile check, 4-map PNG pack export, and `.mgraph.json` save/load.

use alloc::format;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::engine::{AppState, FocusArea, Layout};
use crate::graph::{NodeKind, ParamField, PresetKind, NODE_W};
use crate::proc_eval::PbrChannel;

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

// Toolbar Row 1 (10..=17)
pub const NID_SAVE_MGRAPH: u32 = 10;
pub const NID_LOAD_MGRAPH: u32 = 11;
pub const NID_EXPORT_PBR: u32 = 12;
pub const NID_UNDO: u32 = 13;
pub const NID_REDO: u32 = 14;
pub const NID_AUTO_LAYOUT: u32 = 15;
pub const NID_TOGGLE_RES: u32 = 16;
pub const NID_FILENAME: u32 = 17;

// Presets & Graph Actions Row 2 (20..=27)
pub const NID_PRESET_BASE: u32 = 20; // 20..=25 (6 presets)
pub const NID_DEL_NODE: u32 = 26;
pub const NID_CLEAR_WIRES: u32 = 27;

// Left Add Node Palette (30..=44)
pub const NID_ADD_GEN_BASE: u32 = 30; // 30..=36 (7 generators)
pub const NID_ADD_FLT_BASE: u32 = 37; // 37..=42 (6 filters)
pub const NID_WIRE_TO_OUT: u32 = 43;
pub const NID_NEXT_NODE: u32 = 44;

// Center Node Graph Document (50) & Selected Node Inspector (51..=69)
pub const NID_GRAPH: u32 = 50;
pub const NID_SEL_INFO: u32 = 51;
pub const NID_CYCLE_MODE: u32 = 52;
pub const NID_CYCLE_PALETTE: u32 = 53;
pub const NID_PARAM_DEC_BASE: u32 = 54; // 54..=60 (7 params '-')
pub const NID_PARAM_INC_BASE: u32 = 61; // 61..=67 (7 params '+')
pub const NID_LIGHT_DEC: u32 = 68;
pub const NID_LIGHT_INC: u32 = 69;

// Right Preview Pane (70..=77)
pub const NID_SPHERE_PREVIEW: u32 = 70;
pub const NID_CHANNEL_BASE: u32 = 71; // 71..=75 (5 channels)
pub const NID_TILE_2X2: u32 = 76;
pub const NID_MAP2D_PREVIEW: u32 = 77;

// Live Graph Nodes (80..=95, up to 16 visible nodes in semantic tree)
pub const NID_GRAPH_NODE_BASE: u32 = 80;
pub const MAX_SEMANTIC_GRAPH_NODES: usize = 16;

// Status Bar (120)
pub const NID_STATUS: u32 = 120;

fn param_label(field: ParamField) -> &'static str {
    match field {
        ParamField::Scale => "Scale",
        ParamField::Octaves => "Octaves",
        ParamField::Seed => "Seed",
        ParamField::Contrast => "Contrast",
        ParamField::Roughness => "Roughness",
        ParamField::Metallic => "Metallic",
        ParamField::NormalStrength => "Normal Strength",
    }
}

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Row 1 Toolbar (8 interactive controls)
    tree.button(NID_SAVE_MGRAPH, l.btn_save, "Save .mgraph.json", true, false);
    tree.button(NID_LOAD_MGRAPH, l.btn_load, "Load .mgraph.json", true, false);
    tree.button(NID_EXPORT_PBR, l.btn_export, "Export PBR PNG Pack", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.history.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.history.redo_len() > 0, false);
    tree.button(NID_AUTO_LAYOUT, l.btn_layout, "Auto Layout Graph", true, false);
    {
        let res_val = format!("{}x{}", state.graph.map_size, state.graph.map_size);
        tree.push(
            NID_TOGGLE_RES,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_res,
            "Toggle Map Resolution",
            &res_val,
        );
    }
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Material Name",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 2. Row 2 Presets & Node Actions (8 interactive controls)
    for (i, &(preset, rect)) in l.preset_btns.iter().enumerate() {
        tree.button(
            NID_PRESET_BASE + i as u32,
            rect,
            preset.label(),
            true,
            state.active_preset == Some(preset),
        );
    }
    let can_delete = state
        .graph
        .selected()
        .map(|n| n.kind != NodeKind::PbrOutput)
        .unwrap_or(false);
    tree.button(NID_DEL_NODE, l.btn_del_node, "Delete Selected Node", can_delete, false);
    tree.button(NID_CLEAR_WIRES, l.btn_clear_wires, "Clear Selected Node Wires", true, false);

    // 3. Left Add Node Palette (15 interactive controls)
    for (i, &(kind, rect)) in l.gen_btns.iter().enumerate() {
        let lbl = format!("Add {} Generator", kind.label());
        tree.button(NID_ADD_GEN_BASE + i as u32, rect, &lbl, true, false);
    }
    for (i, &(kind, rect)) in l.filter_btns.iter().enumerate() {
        let lbl = format!("Add {} Filter", kind.label());
        tree.button(NID_ADD_FLT_BASE + i as u32, rect, &lbl, true, false);
    }
    tree.button(NID_WIRE_TO_OUT, l.btn_wire_out, "Wire Selected to PBR Output", true, false);
    tree.button(NID_NEXT_NODE, l.btn_next_node, "Select Next Node", !state.graph.nodes.is_empty(), false);

    // 4. Center Node Graph Canvas (1 interactive document)
    {
        let val = format!(
            "{} | {} nodes, {} wires | {}x{}",
            state.graph.preset_label,
            state.graph.nodes.len(),
            state.graph.edges.len(),
            state.graph.map_size,
            state.graph.map_size
        );
        tree.document(
            NID_GRAPH,
            l.graph_canvas,
            "Procedural Material Node Graph",
            &val,
            state.focus == FocusArea::Graph,
        );
    }

    // 5. Bottom Selected Node Inspector (18 interactive controls + 1 label)
    if let Some(sel) = state.graph.selected() {
        let info = format!("#{} {} ({})", sel.id, sel.name, sel.kind.label());
        tree.label_val(NID_SEL_INFO, l.sel_node_label, "Selected Node", &info);
        tree.push(
            NID_CYCLE_MODE,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_mode,
            "Cycle Node Mode",
            sel.kind.mode_label(sel.params.mode),
        );
        let pal_val = format!("#{:06X}", sel.params.color_b);
        tree.push(
            NID_CYCLE_PALETTE,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_palette,
            "Cycle ColorRamp Palette",
            &pal_val,
        );
        for (i, &(field, _, minus_r, plus_r)) in l.param_rows.iter().enumerate() {
            let v_str = format!("{}", sel.params.get(field));
            let name = param_label(field);
            tree.push(
                NID_PARAM_DEC_BASE + i as u32,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                minus_r,
                &format!("{} -", name),
                &v_str,
            );
            tree.push(
                NID_PARAM_INC_BASE + i as u32,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
                plus_r,
                &format!("{} +", name),
                &v_str,
            );
        }
    }
    {
        let yaw_s = format!("{} deg", state.light_yaw_deg);
        tree.push(
            NID_LIGHT_DEC,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_light_dec,
            "3D Light Rotate -",
            &yaw_s,
        );
        tree.push(
            NID_LIGHT_INC,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.btn_light_inc,
            "3D Light Rotate +",
            &yaw_s,
        );
    }

    // 6. Right Preview Pane (6 interactive controls + 2 preview panels)
    {
        let s_val = format!("Lit PBR Sphere | Light {} deg", state.light_yaw_deg);
        tree.panel(NID_SPHERE_PREVIEW, l.sphere_box, "3D PBR Sphere Preview", &s_val);
    }
    for (i, &(ch, rect)) in l.channel_btns.iter().enumerate() {
        let lbl = format!("Preview {} Map", ch.label());
        tree.button(
            NID_CHANNEL_BASE + i as u32,
            rect,
            &lbl,
            true,
            state.preview_channel == ch,
        );
    }
    tree.checkbox(
        NID_TILE_2X2,
        l.btn_tile_2x2,
        "2x2 Seamless Tile Check",
        state.tile_2x2,
        true,
    );
    {
        let m_val = format!(
            "{} {}x{} ({})",
            state.preview_channel.label(),
            state.maps.size,
            state.maps.size,
            if state.tile_2x2 { "2x2 Tiled" } else { "1x1" }
        );
        tree.panel(NID_MAP2D_PREVIEW, l.map2d_box, "2D Channel Map Preview", &m_val);
    }

    // 7. Live Graph Node Items (up to 16 nodes, guaranteed <= MAX_NODES=96 total!)
    for (i, n) in state
        .graph
        .nodes
        .iter()
        .take(MAX_SEMANTIC_GRAPH_NODES)
        .enumerate()
    {
        let rx = l.graph_canvas.left + n.x;
        let ry = l.graph_canvas.top + n.y;
        let nr = Rect::from_xywh(rx, ry, NODE_W, n.kind.height()).intersect(l.graph_canvas);
        if nr.width() > 0 && nr.height() > 0 {
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
            if n.id == state.graph.selected_node {
                st |= ST_SELECTED;
            }
            let lbl = format!("Node #{}: {}", n.id, n.name);
            let val = format!(
                "{} | sc={} oct={} seed={}",
                n.kind.short_label(),
                n.params.scale,
                n.params.octaves,
                n.params.seed
            );
            tree.push(NID_GRAPH_NODE_BASE + i as u32, Role::ListItem, st, nr, &lbl, &val);
        }
    }

    // 8. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_SAVE_MGRAPH => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_mgraph(fs) {
                    state.status = format!("Save failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_MGRAPH => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_mgraph(fs) {
                    state.status = format!("Load failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PBR => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pbr_png_pack(fs) {
                    state.status = format!("Export failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_AUTO_LAYOUT => match action {
            SemanticAction::Invoke => {
                state.auto_layout();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_RES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_resolution();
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
                state.status = format!("Material name set to '{}'", state.filename);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_PRESET_BASE) as usize;
                state.load_preset(PresetKind::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_NODE => match action {
            SemanticAction::Invoke => {
                state.delete_selected_node();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_WIRES => match action {
            SemanticAction::Invoke => {
                state.clear_selected_wires();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ADD_GEN_BASE..NID_ADD_GEN_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_ADD_GEN_BASE) as usize;
                state.add_node(NodeKind::GENERATORS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ADD_FLT_BASE..NID_ADD_FLT_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_ADD_FLT_BASE) as usize;
                state.add_node(NodeKind::FILTERS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WIRE_TO_OUT => match action {
            SemanticAction::Invoke => {
                state.wire_selected_to_output();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_NODE => match action {
            SemanticAction::Invoke => {
                state.select_next_node();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRAPH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Graph;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Graph;
                if state.execute_graph_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_MODE => match action {
            SemanticAction::Invoke => {
                state.cycle_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_PALETTE => match action {
            SemanticAction::Invoke => {
                state.cycle_palette();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_PARAM_DEC_BASE) as usize;
                let field = l.param_rows[idx].0;
                state.step_param(field, -1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_PARAM_INC_BASE) as usize;
                let field = l.param_rows[idx].0;
                state.step_param(field, 1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIGHT_DEC => match action {
            SemanticAction::Invoke => {
                state.step_light_yaw(-25);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LIGHT_INC => match action {
            SemanticAction::Invoke => {
                state.step_light_yaw(25);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CHANNEL_BASE..NID_CHANNEL_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_CHANNEL_BASE) as usize;
                state.set_channel(PbrChannel::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TILE_2X2 => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_tile_2x2();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GRAPH_NODE_BASE..NID_GRAPH_NODE_BASE + MAX_SEMANTIC_GRAPH_NODES as u32)
            .contains(&id) =>
        {
            let idx = (id - NID_GRAPH_NODE_BASE) as usize;
            let Some(node) = state.graph.nodes.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            let target_id = node.id;
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_node(target_id);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
