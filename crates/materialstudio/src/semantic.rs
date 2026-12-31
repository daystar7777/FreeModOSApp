//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` router for MaterialStudio Pro.
//!
//! Exposes `NID_APP_CTL` (`id=1`), complete PBR node/channel/slider/preview/export
//! visual controls with `CAP_*` bits, `Role::Canvas` + `Role::Slider` + `parent_id`
//! hierarchy (`NID_GRAPH` -> live graph nodes), all 8 `SemanticAction` variants,
//! compact `schema_json` (`<= 8 KiB`), and Bounded Semantic Log v1 integration.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE,
    ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;
use studio_io::FsBackend;

use crate::engine::{now_ms, AppState, FocusArea, Layout, WIN_W};
use crate::graph::{NodeKind, ParamField, PresetKind, COLOR_PALETTES, NODE_W};
use crate::proc_eval::PbrChannel;

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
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

// Center Node Graph Canvas (50) & Selected Node Inspector (51..=69)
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

// Live Graph Nodes (80..=95, up to 16 visible nodes, parent_id = NID_GRAPH)
pub const NID_GRAPH_NODE_BASE: u32 = 80;
pub const MAX_SEMANTIC_GRAPH_NODES: usize = 16;

// Inspector Sliders (100..=107: 7 param sliders + 3D light yaw slider)
pub const NID_PARAM_SLIDER_BASE: u32 = 100; // 100..=106
pub const NID_LIGHT_SLIDER: u32 = 107;

// Status Bar (120)
pub const NID_STATUS: u32 = 120;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<0..5|steel|brick|wood|marble|carbon|armor>",
        summary: "Load PBR material preset",
    },
    CommandSpec {
        verb: "node.add",
        args: "<perlin|voronoi|brick|checker|wood|marble|gradient|blend|levels|blur|invert|ramp|normal>",
        summary: "Add generator or filter node",
    },
    CommandSpec {
        verb: "node.select",
        args: "<id|next|prev>",
        summary: "Select node by ID or cycle",
    },
    CommandSpec {
        verb: "node.move",
        args: "id=<N> x=<N> y=<N>",
        summary: "Move node on graph canvas",
    },
    CommandSpec {
        verb: "node.delete",
        args: "",
        summary: "Delete selected node",
    },
    CommandSpec {
        verb: "wire.connect",
        args: "<from> <to> [pin]",
        summary: "Connect output to input pin",
    },
    CommandSpec {
        verb: "wire.disconnect",
        args: "<to> [pin]",
        summary: "Disconnect input pin",
    },
    CommandSpec {
        verb: "wire.output",
        args: "",
        summary: "Wire selected node to PBR Output",
    },
    CommandSpec {
        verb: "wire.clear",
        args: "",
        summary: "Clear selected node wires",
    },
    CommandSpec {
        verb: "param",
        args: "<scale|octaves|seed|contrast|roughness|metallic|normal> <+N|-N|=N|N>",
        summary: "Adjust selected node param",
    },
    CommandSpec {
        verb: "mode",
        args: "[cycle|0..3]",
        summary: "Cycle or set node mode",
    },
    CommandSpec {
        verb: "palette",
        args: "[cycle|0..7]",
        summary: "Cycle or set ColorRamp palette",
    },
    CommandSpec {
        verb: "light",
        args: "<+N|-N|=N|N|reset>",
        summary: "Rotate 3D sphere light yaw",
    },
    CommandSpec {
        verb: "channel",
        args: "<albedo|roughness|metallic|normal|height>",
        summary: "Select 2D preview channel",
    },
    CommandSpec {
        verb: "tile",
        args: "<on|off|toggle>",
        summary: "Toggle 2x2 seamless tile check",
    },
    CommandSpec {
        verb: "res",
        args: "<128|256|toggle>",
        summary: "Set map resolution",
    },
    CommandSpec {
        verb: "layout",
        args: "",
        summary: "Auto-layout node graph",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last graph edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "name",
        args: "<stem>",
        summary: "Set material filename stem",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .mgraph.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .mgraph.json",
    },
    CommandSpec {
        verb: "export",
        args: "",
        summary: "Export 4-map PBR PNG pack",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh material status",
    },
];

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

fn param_spec(field: ParamField) -> (i32, i32, i32) {
    // (step, min, max)
    match field {
        ParamField::Scale => (1, 1, 32),
        ParamField::Octaves => (1, 1, 6),
        ParamField::Seed => (7, 0, 999),
        ParamField::Contrast => (10, 0, 200),
        ParamField::Roughness => (5, 0, 100),
        ParamField::Metallic => (10, 0, 100),
        ParamField::NormalStrength => (10, 5, 200),
    }
}

fn parse_param_field(s: &str) -> Option<ParamField> {
    let t = s.trim();
    if verb_eq(t, "scale") {
        Some(ParamField::Scale)
    } else if verb_eq(t, "octaves") || verb_eq(t, "oct") {
        Some(ParamField::Octaves)
    } else if verb_eq(t, "seed") {
        Some(ParamField::Seed)
    } else if verb_eq(t, "contrast") {
        Some(ParamField::Contrast)
    } else if verb_eq(t, "roughness") || verb_eq(t, "rough") {
        Some(ParamField::Roughness)
    } else if verb_eq(t, "metallic") || verb_eq(t, "metal") {
        Some(ParamField::Metallic)
    } else if verb_eq(t, "normal") || verb_eq(t, "normal_strength") || verb_eq(t, "normalstr") {
        Some(ParamField::NormalStrength)
    } else {
        None
    }
}

fn parse_preset_arg(s: &str) -> Option<PresetKind> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return PresetKind::ALL.get(idx).copied();
    }
    if verb_eq(t, "steel") || verb_eq(t, "brushed_steel") || verb_eq(t, "metal") {
        Some(PresetKind::BrushedSteel)
    } else if verb_eq(t, "brick") || verb_eq(t, "red_brick") || verb_eq(t, "bricks") {
        Some(PresetKind::RedBrickWall)
    } else if verb_eq(t, "wood") || verb_eq(t, "oak") || verb_eq(t, "planks") {
        Some(PresetKind::OakWoodPlanks)
    } else if verb_eq(t, "marble") || verb_eq(t, "carrara") {
        Some(PresetKind::CarraraMarble)
    } else if verb_eq(t, "carbon") || verb_eq(t, "weave") {
        Some(PresetKind::CarbonFiberWeave)
    } else if verb_eq(t, "armor") || verb_eq(t, "scifi") || verb_eq(t, "voronoi") {
        Some(PresetKind::SciFiVoronoiArmor)
    } else {
        None
    }
}

fn parse_node_kind_arg(s: &str) -> Option<NodeKind> {
    let t = s.trim();
    if verb_eq(t, "perlin") || verb_eq(t, "perlinfbm") || verb_eq(t, "fbm") {
        Some(NodeKind::PerlinFbm)
    } else if verb_eq(t, "voronoi") || verb_eq(t, "cells") {
        Some(NodeKind::Voronoi)
    } else if verb_eq(t, "brick") || verb_eq(t, "brickwall") {
        Some(NodeKind::BrickWall)
    } else if verb_eq(t, "checker") || verb_eq(t, "tiles") || verb_eq(t, "checkertiles") {
        Some(NodeKind::CheckerTiles)
    } else if verb_eq(t, "wood") || verb_eq(t, "woodgrain") {
        Some(NodeKind::WoodGrain)
    } else if verb_eq(t, "marble") || verb_eq(t, "marbleveins") {
        Some(NodeKind::MarbleVeins)
    } else if verb_eq(t, "gradient") || verb_eq(t, "grad") {
        Some(NodeKind::Gradient)
    } else if verb_eq(t, "blend") || verb_eq(t, "mix") {
        Some(NodeKind::Blend)
    } else if verb_eq(t, "levels") || verb_eq(t, "level") {
        Some(NodeKind::Levels)
    } else if verb_eq(t, "blur") || verb_eq(t, "boxblur") {
        Some(NodeKind::BoxBlur)
    } else if verb_eq(t, "invert") || verb_eq(t, "inv") {
        Some(NodeKind::Invert)
    } else if verb_eq(t, "ramp") || verb_eq(t, "colorramp") {
        Some(NodeKind::ColorRamp)
    } else if verb_eq(t, "normal") || verb_eq(t, "heighttonormal") || verb_eq(t, "tonormal") {
        Some(NodeKind::HeightToNormal)
    } else {
        None
    }
}

fn parse_channel_arg(s: &str) -> Option<PbrChannel> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return PbrChannel::ALL.get(idx).copied();
    }
    if verb_eq(t, "albedo") || verb_eq(t, "alb") || verb_eq(t, "color") {
        Some(PbrChannel::Albedo)
    } else if verb_eq(t, "roughness") || verb_eq(t, "rough") || verb_eq(t, "rgh") {
        Some(PbrChannel::Roughness)
    } else if verb_eq(t, "metallic") || verb_eq(t, "metal") || verb_eq(t, "met") {
        Some(PbrChannel::Metallic)
    } else if verb_eq(t, "normal") || verb_eq(t, "nrm") {
        Some(PbrChannel::Normal)
    } else if verb_eq(t, "height") || verb_eq(t, "hgt") {
        Some(PbrChannel::Height)
    } else {
        None
    }
}

fn adjust_param_str(state: &mut AppState, field: ParamField, raw: &str) -> SemanticOutcome {
    let Some(cur) = state.graph.selected().map(|n| n.params.get(field)) else {
        return SemanticOutcome::NotFound;
    };
    let (step, min, max) = param_spec(field);
    let trimmed = raw.trim();
    let next = if field == ParamField::Seed {
        if verb_eq(trimmed, "inc") {
            Some((cur + step).rem_euclid(1000))
        } else if verb_eq(trimmed, "dec") {
            Some((cur - step).rem_euclid(1000))
        } else {
            parse_adjust_delta(trimmed, cur, step, min, max)
        }
    } else {
        parse_adjust_delta(trimmed, cur, step, min, max)
    };
    let Some(v) = next else {
        return SemanticOutcome::Unsupported;
    };
    if state.set_param(field, v) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::NotFound
    }
}

fn adjust_light_str(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        state.set_light_yaw(32);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "dec") || verb_eq(s, "up") {
        state.step_light_yaw(-25);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "inc") || verb_eq(s, "down") {
        state.step_light_yaw(25);
        return SemanticOutcome::Ok;
    }
    let clean = s
        .strip_suffix("deg")
        .or_else(|| s.strip_suffix("DEG"))
        .unwrap_or(s)
        .trim();
    if let Some(rest) = clean.strip_prefix('+') {
        if let Ok(d) = rest.parse::<i32>() {
            state.step_light_yaw(d);
            return SemanticOutcome::Ok;
        }
    }
    if let Some(rest) = clean.strip_prefix('-') {
        if let Ok(d) = rest.parse::<i32>() {
            state.step_light_yaw(-d);
            return SemanticOutcome::Ok;
        }
    }
    let Some(v) = parse_adjust_delta(clean, state.light_yaw_deg, 25, 0, 359) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_light_yaw(v);
    SemanticOutcome::Ok
}

fn handle_graph_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "next") || verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.select_next_node();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.select_prev_node();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "top") || verb_eq(s, "home") {
        state.auto_layout();
        return SemanticOutcome::Ok;
    }
    let (dx, dy) = if verb_eq(s, "left") {
        (-20, 0)
    } else if verb_eq(s, "right") {
        (20, 0)
    } else if verb_eq(s, "up") {
        (0, -20)
    } else if verb_eq(s, "down") {
        (0, 20)
    } else if parse_kv_arg(s, "dx").is_some() || parse_kv_arg(s, "dy").is_some() {
        let dx = match parse_kv_arg(s, "dx") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match parse_kv_arg(s, "dy") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        (dx, dy)
    } else {
        return SemanticOutcome::Unsupported;
    };
    let Some((id, nx, ny)) = state.graph.selected().map(|n| (n.id, n.x + dx, n.y + dy)) else {
        return SemanticOutcome::NotFound;
    };
    state.push_undo();
    state.graph.move_node(id, nx, ny);
    state.status = format!("Moved node #{} to ({},{})", id, nx, ny);
    SemanticOutcome::Ok
}

/// Merge entries recorded on a temporary domain logger back into the main `SemanticLogger`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for MaterialStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("materialstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {}N {}W | {}px | {} | yaw={} | {}",
        state.filename,
        state.graph.nodes.len(),
        state.graph.edges.len(),
        state.graph.map_size,
        state.preview_channel.short_label(),
        state.light_yaw_deg,
        state.status
    );
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W, 32),
        "MaterialStudio Control",
        &ctl_summary,
    );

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
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
            l.btn_res,
            "Toggle Resolution",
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
        if state.active_preset == Some(preset) {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_PRESET_BASE + i as u32,
            Role::Button,
            st,
            rect,
            preset.label(),
            "",
        );
    }
    let can_delete = state
        .graph
        .selected()
        .map(|n| n.kind != NodeKind::PbrOutput)
        .unwrap_or(false);
    tree.button(NID_DEL_NODE, l.btn_del_node, "Delete Selected Node", can_delete, false);
    tree.button(NID_CLEAR_WIRES, l.btn_clear_wires, "Clear Node Wires", true, false);

    // 3. Left Add Node Palette (15 interactive controls)
    for (i, &(kind, rect)) in l.gen_btns.iter().enumerate() {
        let lbl = format!("Add {}", kind.label());
        tree.button(NID_ADD_GEN_BASE + i as u32, rect, &lbl, true, false);
    }
    for (i, &(kind, rect)) in l.filter_btns.iter().enumerate() {
        let lbl = format!("Add {}", kind.label());
        tree.button(NID_ADD_FLT_BASE + i as u32, rect, &lbl, true, false);
    }
    tree.button(NID_WIRE_TO_OUT, l.btn_wire_out, "Wire to PBR Output", true, false);
    tree.button(
        NID_NEXT_NODE,
        l.btn_next_node,
        "Select Next Node",
        !state.graph.nodes.is_empty(),
        false,
    );

    // 4. Center Node Graph Canvas (Role::Canvas with CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL)
    {
        let val = format!(
            "{} | {} nodes, {} wires | {}x{}",
            state.graph.preset_label,
            state.graph.nodes.len(),
            state.graph.edges.len(),
            state.graph.map_size,
            state.graph.map_size
        );
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SET_VALUE
            | CAP_SCROLL;
        if state.focus == FocusArea::Graph {
            st |= ST_FOCUSED;
        }
        tree.push(
            NID_GRAPH,
            Role::Canvas,
            st,
            l.graph_canvas,
            "Node Graph Canvas",
            &val,
        );
    }

    // 5. Bottom Selected Node Inspector (label + mode/palette + 7 sliders + 7 -/+ pairs + light)
    if let Some(sel) = state.graph.selected() {
        let info = format!("#{} {} ({})", sel.id, sel.name, sel.kind.label());
        tree.label_val(NID_SEL_INFO, l.sel_node_label, "Selected Node", &info);
        tree.push(
            NID_CYCLE_MODE,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_mode,
            "Cycle Node Mode",
            sel.kind.mode_label(sel.params.mode),
        );
        let pal_val = format!("#{:06X}", sel.params.color_b);
        tree.push(
            NID_CYCLE_PALETTE,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_palette,
            "Cycle Palette",
            &pal_val,
        );
        for (i, &(field, row, minus_r, plus_r)) in l.param_rows.iter().enumerate() {
            let v_str = format!("{}", sel.params.get(field));
            let name = param_label(field);
            let slider_r = Rect::from_xywh(row.left, row.top, 150, row.height());
            tree.slider(
                NID_PARAM_SLIDER_BASE + i as u32,
                slider_r,
                name,
                &v_str,
                true,
                false,
            );
            tree.push(
                NID_PARAM_DEC_BASE + i as u32,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                minus_r,
                &format!("{} -", name),
                &v_str,
            );
            tree.push(
                NID_PARAM_INC_BASE + i as u32,
                Role::Button,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                plus_r,
                &format!("{} +", name),
                &v_str,
            );
        }
    }
    {
        let yaw_s = format!("{} deg", state.light_yaw_deg);
        let light_slider_r =
            Rect::from_xywh(l.light_row.left, l.light_row.top, 150, l.light_row.height());
        tree.slider(NID_LIGHT_SLIDER, light_slider_r, "Light Yaw", &yaw_s, true, false);
        tree.push(
            NID_LIGHT_DEC,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_light_dec,
            "Light Rotate -",
            &yaw_s,
        );
        tree.push(
            NID_LIGHT_INC,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            l.btn_light_inc,
            "Light Rotate +",
            &yaw_s,
        );
    }

    // 6. Right Preview Pane (3D sphere canvas, 5 channel buttons, 2x2 checkbox, 2D map canvas)
    {
        let s_val = format!("Lit PBR Sphere | Light {} deg", state.light_yaw_deg);
        tree.push(
            NID_SPHERE_PREVIEW,
            Role::Canvas,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SCROLL,
            l.sphere_box,
            "3D PBR Sphere",
            &s_val,
        );
    }
    for (i, &(ch, rect)) in l.channel_btns.iter().enumerate() {
        let lbl = format!("Channel {}", ch.label());
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
        if state.preview_channel == ch {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_CHANNEL_BASE + i as u32,
            Role::Button,
            st,
            rect,
            &lbl,
            "",
        );
    }
    tree.checkbox(
        NID_TILE_2X2,
        l.btn_tile_2x2,
        "2x2 Tile Check",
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
        tree.push(
            NID_MAP2D_PREVIEW,
            Role::Canvas,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_TOGGLE,
            l.map2d_box,
            "2D Channel Map",
            &m_val,
        );
    }

    // 7. Live Graph Node Items (parent_id = NID_GRAPH, up to 16 nodes)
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
            let lbl = format!("Node #{}: {}", n.id, n.name);
            let val = format!(
                "{} | sc={} oct={} seed={}",
                n.kind.short_label(),
                n.params.scale,
                n.params.octaves,
                n.params.seed
            );
            tree.list_item_in(
                NID_GRAPH_NODE_BASE + i as u32,
                NID_GRAPH,
                nr,
                &lbl,
                &val,
                n.id == state.graph.selected_node,
            );
        }
    }

    // 8. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

/// Execute a Semantic Control v3 command string against MaterialStudio state.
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

    if verb_eq(verb, "preset") {
        let Some(preset) = parse_preset_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.load_preset(preset);
        state.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "preset",
            preset.label(),
            &format!("{} nodes", state.graph.nodes.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "node.add") || verb_eq(verb, "add") {
        let Some(kind) = parse_node_kind_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        if let Some(id) = state.add_node(kind) {
            state.sem_log.log_cmd(
                now_ms(),
                LogActor::Agent,
                0,
                "node.add",
                kind.label(),
                &format!("id={}", id),
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "node.select") || verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "next") {
            state.select_next_node();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            state.select_prev_node();
            return SemanticOutcome::Ok;
        }
        let id_str = parse_kv_arg(a, "id").unwrap_or(a);
        let Ok(id) = id_str.parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        if state.graph.find_node(id).is_some() {
            state.select_node(id);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "node.move") || verb_eq(verb, "move") {
        let (id, x, y) = if parse_kv_arg(args, "x").is_some() || parse_kv_arg(args, "y").is_some() {
            let id = match parse_kv_arg(args, "id") {
                Some(v) => v.parse::<u32>().ok(),
                None => Some(state.graph.selected_node),
            };
            let x = parse_kv_arg(args, "x").and_then(|v| v.parse::<i32>().ok());
            let y = parse_kv_arg(args, "y").and_then(|v| v.parse::<i32>().ok());
            (id, x, y)
        } else {
            let mut parts = args.split_whitespace();
            (
                parts.next().and_then(|s| s.parse::<u32>().ok()),
                parts.next().and_then(|s| s.parse::<i32>().ok()),
                parts.next().and_then(|s| s.parse::<i32>().ok()),
            )
        };
        let (Some(id), Some(x), Some(y)) = (id, x, y) else {
            return SemanticOutcome::Unsupported;
        };
        if state.graph.find_node(id).is_none() {
            return SemanticOutcome::NotFound;
        }
        state.push_undo();
        state.graph.move_node(id, x, y);
        state.status = format!("Moved node #{} to ({},{})", id, x, y);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "node.delete") || verb_eq(verb, "delete") {
        state.delete_selected_node();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wire.connect") || verb_eq(verb, "connect") {
        let (from, to, pin) = if parse_kv_arg(args, "from").is_some() {
            (
                parse_kv_arg(args, "from").and_then(|v| v.parse::<u32>().ok()),
                parse_kv_arg(args, "to").and_then(|v| v.parse::<u32>().ok()),
                parse_kv_arg(args, "pin")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(0),
            )
        } else {
            let mut parts = args.split_whitespace();
            (
                parts.next().and_then(|s| s.parse::<u32>().ok()),
                parts.next().and_then(|s| s.parse::<u32>().ok()),
                parts
                    .next()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0),
            )
        };
        let (Some(f), Some(t)) = (from, to) else {
            return SemanticOutcome::Unsupported;
        };
        return if state.connect_pins(f, t, pin) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "wire.disconnect") || verb_eq(verb, "disconnect") {
        let (to, pin) = if parse_kv_arg(args, "to").is_some() {
            (
                parse_kv_arg(args, "to").and_then(|v| v.parse::<u32>().ok()),
                parse_kv_arg(args, "pin")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(0),
            )
        } else {
            let mut parts = args.split_whitespace();
            (
                parts.next().and_then(|s| s.parse::<u32>().ok()),
                parts
                    .next()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0),
            )
        };
        let Some(t) = to else {
            return SemanticOutcome::Unsupported;
        };
        state.push_undo();
        if state.graph.disconnect_input(t, pin) {
            state.reevaluate();
            state.status = format!("Disconnected #{} pin {}", t, pin);
            return SemanticOutcome::Ok;
        }
        let _ = state.history.undo(&mut state.graph);
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "wire.output") {
        state.wire_selected_to_output();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wire.clear") {
        state.clear_selected_wires();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "param") {
        let (field_s, val_s) = parse_command_line(args);
        let Some(field) = parse_param_field(field_s) else {
            return SemanticOutcome::Unsupported;
        };
        if val_s.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        return adjust_param_str(state, field, val_s);
    }

    if verb_eq(verb, "mode") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") || verb_eq(a, "next") {
            state.cycle_mode();
            return SemanticOutcome::Ok;
        }
        let Ok(m) = a.parse::<u8>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.set_mode(m) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "palette") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") || verb_eq(a, "next") {
            state.cycle_palette();
            return SemanticOutcome::Ok;
        }
        if let Ok(idx) = a.parse::<usize>() {
            if idx < COLOR_PALETTES.len() && state.set_palette(idx) {
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "light") {
        return adjust_light_str(state, args);
    }

    if verb_eq(verb, "channel") {
        let Some(ch) = parse_channel_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_channel(ch);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tile") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_tile_2x2();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            state.set_tile_2x2(true);
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            state.set_tile_2x2(false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "res") || verb_eq(verb, "resolution") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_resolution();
        } else if a == "128" || verb_eq(a, "128x128") {
            state.set_resolution(128);
        } else if a == "256" || verb_eq(a, "256x256") {
            state.set_resolution(256);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layout") || verb_eq(verb, "auto_layout") {
        state.auto_layout();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "name") {
        let stem = parse_kv_arg(args, "stem").unwrap_or(args).trim();
        if stem.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_filename(stem);
        state.status = format!("Material name set to '{}'", state.filename);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        if let Err(e) = state.save_mgraph_as(fs, LogActor::Agent) {
            state.status = format!("Save failed: {}", e);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        if let Err(e) = state.load_mgraph_as(fs, LogActor::Agent) {
            state.status = format!("Load failed: {}", e);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") || verb_eq(verb, "export_pbr") {
        if let Err(e) = state.export_pbr_png_pack_as(fs, LogActor::Agent) {
            state.status = format!("Export failed: {}", e);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: preset node.* wire.* param mode palette light channel tile res layout undo/redo name save load export",
        );
        state.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "help",
            "materialstudio",
            "listed commands",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        let msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        state.status = msg.clone();
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "schema", "materialstudio", &msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let sel = state
            .graph
            .selected()
            .map(|n| format!("#{} {}", n.id, n.name))
            .unwrap_or_else(|| String::from("none"));
        let msg = format!(
            "{} | {}N {}W | {}px | sel:{} | ch:{} | tile:{} | yaw:{}",
            state.filename,
            state.graph.nodes.len(),
            state.graph.edges.len(),
            state.graph.map_size,
            sel,
            state.preview_channel.short_label(),
            if state.tile_2x2 { "2x2" } else { "1x1" },
            state.light_yaw_deg
        );
        state.status = msg.clone();
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "materialstudio", &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_SAVE_MGRAPH => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_mgraph_as(fs, LogActor::Agent) {
                    state.status = format!("Save failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_MGRAPH => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_mgraph_as(fs, LogActor::Agent) {
                    state.status = format!("Load failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PBR => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pbr_png_pack_as(fs, LogActor::Agent) {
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
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Graph;
                if state.execute_graph_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_command(state, l, fs, cmd)
                }
            }
            SemanticAction::Scroll(arg) => {
                state.focus = FocusArea::Graph;
                handle_graph_scroll(state, arg)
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
        id if (NID_PARAM_SLIDER_BASE..NID_PARAM_SLIDER_BASE + 7).contains(&id) => {
            let idx = (id - NID_PARAM_SLIDER_BASE) as usize;
            let field = l.param_rows[idx].0;
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    adjust_param_str(state, field, arg)
                }
                SemanticAction::Focus => {
                    state.focus = FocusArea::Graph;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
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
        NID_LIGHT_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                adjust_light_str(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
        NID_SPHERE_PREVIEW => match action {
            SemanticAction::Adjust(arg) | SemanticAction::Scroll(arg) => {
                adjust_light_str(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
        NID_MAP2D_PREVIEW => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_tile_2x2();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                let cur = PbrChannel::ALL
                    .iter()
                    .position(|&c| c == state.preview_channel)
                    .unwrap_or(0);
                let len = PbrChannel::ALL.len();
                let next = if verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "next") {
                    (cur + 1) % len
                } else if verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "prev") {
                    (cur + len - 1) % len
                } else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_channel(PbrChannel::ALL[next]);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
                SemanticAction::Scroll(arg) => handle_graph_scroll(state, arg),
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
