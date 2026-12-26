//! CircuitSim — OS-Native Semantic UI tree builder (`60 <= 96` nodes, `57` labeled
//! interactive controls, strictly in-bounds and pairwise non-overlapping `Rect`s)
//! and `OP_SEMANTIC_ACT` router (`handle_semantic_act`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::CircuitDocument;
use crate::layout::{
    self, CANVAS_RECT, SCOPE_WAVE_RECT, STATUS_RECT, TELEMETRY_RECT,
};
use crate::model::{
    fmt_mv, fmt_ohm, fmt_ua, fmt_uw, hex_char, CompKind, FocusField, PresetKind, ToolMode,
};

// Stable unique non-zero semantic node IDs
pub const NID_PRESET_BASE: u32 = 10; // 10..=13 (4 presets)
pub const NID_RUN_PAUSE: u32 = 14;
pub const NID_STEP_CLOCK: u32 = 15;
pub const NID_RESET_PRESET: u32 = 16;
pub const NID_WIRE_MODE: u32 = 17;
pub const NID_ROTATE_COMP: u32 = 18;
pub const NID_DELETE_COMP: u32 = 19;
pub const NID_UNDO: u32 = 20;
pub const NID_REDO: u32 = 21;
pub const NID_EXPORT_CIR: u32 = 22;
pub const NID_EXPORT_SVG: u32 = 23;
pub const NID_EXPORT_PNG: u32 = 24;
pub const NID_EXPORT_PDF: u32 = 25;
pub const NID_SAVE_PROJ: u32 = 26;
pub const NID_LOAD_PROJ: u32 = 27;

pub const NID_PART_BASE: u32 = 30; // 30..=39 (10 component kinds)
pub const NID_SELECT_MODE: u32 = 40;
pub const NID_PLACE_MODE: u32 = 41;
pub const NID_ADD_PART_QUICK: u32 = 42;
pub const NID_TOGGLE_GRID: u32 = 43;
pub const NID_TOGGLE_PROBES: u32 = 44;
pub const NID_QUICK_INPUT_BASE: u32 = 45; // 45..=47 (3 quick input toggles)

pub const NID_SCOPE_TICK: u32 = 50;
pub const NID_SCOPE_CLEAR: u32 = 51;
pub const NID_SCOPE_CYCLE: u32 = 52;

pub const NID_PREV_COMP: u32 = 60;
pub const NID_NEXT_COMP: u32 = 61;
pub const NID_TOGGLE_COMP: u32 = 62;
pub const NID_PARAM_DEC: u32 = 63;
pub const NID_PARAM_NOMINAL: u32 = 64;
pub const NID_PARAM_INC: u32 = 65;
pub const NID_NUDGE_LEFT: u32 = 66;
pub const NID_NUDGE_RIGHT: u32 = 67;
pub const NID_NUDGE_UP: u32 = 68;
pub const NID_NUDGE_DOWN: u32 = 69;
pub const NID_WIRE_NEXT: u32 = 70;
pub const NID_PREV_WIRE: u32 = 71;
pub const NID_NEXT_WIRE: u32 = 72;
pub const NID_DEL_WIRE: u32 = 73;
pub const NID_PATH_INPUT: u32 = 74;
pub const NID_NEW_BLANK: u32 = 75;
pub const NID_EXPORT_ALL: u32 = 76;

pub const NID_CANVAS: u32 = 80;
pub const NID_TELEMETRY: u32 = 81;
pub const NID_SCOPE_WAVE: u32 = 82;
pub const NID_STATUS: u32 = 83;

/// Build the bounded (`60 <= 96` nodes, `57` interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &CircuitDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (18 interactive controls)
    for (i, preset) in PresetKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Preset: {}", preset.title());
        tree.tab(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            doc.preset == preset,
            false,
        );
    }
    let run_lbl = if doc.running { "Pause Clock (Space)" } else { "Run Clock (Space)" };
    tree.button(NID_RUN_PAUSE, layout::run_pause_rect(), run_lbl, true, doc.running);
    tree.button(NID_STEP_CLOCK, layout::step_clock_rect(), "Step Clock Tick (T)", true, false);
    tree.button(NID_RESET_PRESET, layout::reset_preset_rect(), "Reset Active Preset", true, false);

    tree.checkbox(
        NID_WIRE_MODE,
        layout::wire_mode_rect(),
        "Connect Wire Tool (W)",
        doc.tool == ToolMode::Wire,
        true,
    );
    tree.button(
        NID_ROTATE_COMP,
        layout::rotate_comp_rect(),
        "Rotate Selected Component (R)",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(
        NID_DELETE_COMP,
        layout::delete_comp_rect(),
        "Delete Selected Component (Del)",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.button(NID_EXPORT_CIR, layout::export_cir_rect(), "Export SPICE Netlist (.cir)", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Schematic SVG", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Schematic PNG", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Lab Sheet PDF", true, false);
    tree.button(NID_SAVE_PROJ, layout::save_proj_rect(), "Save Project (.circuit.json)", true, false);
    tree.button(NID_LOAD_PROJ, layout::load_proj_rect(), "Load Project (.circuit.json)", true, false);

    // 2. Left Component Palette & Quick Inputs Rail (18 interactive controls)
    for (i, kind) in CompKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Part: {}", kind.full_name());
        tree.button(
            NID_PART_BASE + i as u32,
            layout::part_rect(i),
            &lbl,
            true,
            doc.place_kind == kind,
        );
    }
    tree.button(
        NID_SELECT_MODE,
        layout::select_mode_rect(),
        "Select & Toggle Mode",
        true,
        doc.tool == ToolMode::Select,
    );
    tree.button(
        NID_PLACE_MODE,
        layout::place_mode_rect(),
        "Place Component on Canvas",
        true,
        doc.tool == ToolMode::Place,
    );
    let add_lbl = format!("Add {} to Grid", doc.place_kind.full_name());
    tree.button(NID_ADD_PART_QUICK, layout::add_part_quick_rect(), &add_lbl, true, false);
    tree.checkbox(NID_TOGGLE_GRID, layout::toggle_grid_rect(), "PCB Grid Overlay (G)", doc.show_grid, true);
    tree.checkbox(NID_TOGGLE_PROBES, layout::toggle_probes_rect(), "Voltage/Current Probes (V)", doc.show_probes, true);

    let input_ids = doc.input_ids();
    for i in 0..3 {
        if let Some(&cid) = input_ids.get(i) {
            if let Some(c) = doc.components.iter().find(|c| c.id == cid) {
                let lbl = format!("Toggle Input {} ({})", c.label, if c.switch_on { "1" } else { "0" });
                tree.checkbox(
                    NID_QUICK_INPUT_BASE + i as u32,
                    layout::quick_input_rect(i),
                    &lbl,
                    c.switch_on,
                    true,
                );
                continue;
            }
        }
        let fallback_lbl = format!("Clock Tick Sample #{}", i + 1);
        tree.button(
            NID_QUICK_INPUT_BASE + i as u32,
            layout::quick_input_rect(i),
            &fallback_lbl,
            true,
            false,
        );
    }

    // 3. Bottom Scope Strip Header (3 interactive controls)
    tree.button(NID_SCOPE_TICK, layout::scope_tick_rect(), "Scope Step Tick +1", true, false);
    tree.button(NID_SCOPE_CLEAR, layout::scope_clear_rect(), "Clear Scope History", true, false);
    tree.button(NID_SCOPE_CYCLE, layout::scope_cycle_rect(), "Cycle Circuit Test Vector", true, false);

    // 4. Right Inspector (17 interactive controls)
    tree.button(NID_PREV_COMP, layout::prev_comp_rect(), "Previous Component", !doc.components.is_empty(), false);
    tree.button(NID_NEXT_COMP, layout::next_comp_rect(), "Next Component", !doc.components.is_empty(), false);
    let toggle_lbl = match doc.selected_component() {
        Some(c) if matches!(c.kind, CompKind::Switch | CompKind::Clock) => {
            format!("Flip {} ({})", c.label, if c.switch_on { "1->0" } else { "0->1" })
        }
        Some(c) if c.kind == CompKind::Led => format!("Cycle {} Color ({})", c.label, c.led_color.name()),
        Some(c) if c.kind == CompKind::Resistor => {
            format!("Toggle {} GND ({})", c.label, if c.to_gnd { "ON" } else { "OFF" })
        }
        Some(c) => format!("Rotate {}", c.label),
        None => String::from("Toggle Component"),
    };
    tree.button(
        NID_TOGGLE_COMP,
        layout::toggle_comp_state_rect(),
        &toggle_lbl,
        doc.selected_comp.is_some(),
        false,
    );

    let (dec_lbl, nom_lbl, inc_lbl) = match doc.selected_component() {
        Some(c) if c.kind == CompKind::Resistor => (
            String::from("Decrease Resistance (Ohm)"),
            format!("Resistance: {} (Reset 1k)", fmt_ohm(c.resistance_ohm)),
            String::from("Increase Resistance (Ohm)"),
        ),
        Some(c) if c.kind == CompKind::DcSource => (
            String::from("Decrease Supply Voltage (mV)"),
            format!("Supply: {} (Reset 5V)", fmt_mv(c.voltage_mv)),
            String::from("Increase Supply Voltage (mV)"),
        ),
        Some(c) => (
            String::from("Decrease Parameter"),
            format!("{} ({})", c.label, c.kind.short_label()),
            String::from("Increase Parameter"),
        ),
        None => (
            String::from("Decrease Parameter"),
            String::from("Parameter Nominal"),
            String::from("Increase Parameter"),
        ),
    };
    tree.button(NID_PARAM_DEC, layout::param_dec_rect(), &dec_lbl, doc.selected_comp.is_some(), false);
    tree.button(NID_PARAM_NOMINAL, layout::param_nominal_rect(), &nom_lbl, doc.selected_comp.is_some(), false);
    tree.button(NID_PARAM_INC, layout::param_inc_rect(), &inc_lbl, doc.selected_comp.is_some(), false);

    tree.button(NID_NUDGE_LEFT, layout::nudge_left_rect(), "Nudge Component Left", doc.selected_comp.is_some(), false);
    tree.button(NID_NUDGE_RIGHT, layout::nudge_right_rect(), "Nudge Component Right", doc.selected_comp.is_some(), false);
    tree.button(NID_NUDGE_UP, layout::nudge_up_rect(), "Nudge Component Up", doc.selected_comp.is_some(), false);
    tree.button(NID_NUDGE_DOWN, layout::nudge_down_rect(), "Nudge Component Down", doc.selected_comp.is_some(), false);
    tree.button(
        NID_WIRE_NEXT,
        layout::wire_next_rect(),
        "Connect Selected to Next Free Input",
        doc.selected_comp.is_some() && doc.components.len() >= 2,
        false,
    );

    tree.button(NID_PREV_WIRE, layout::prev_wire_rect(), "Previous Wire", !doc.wires.is_empty(), false);
    tree.button(NID_NEXT_WIRE, layout::next_wire_rect(), "Next Wire", !doc.wires.is_empty(), false);
    tree.button(NID_DEL_WIRE, layout::del_wire_rect(), "Delete Selected Wire", doc.selected_wire.is_some(), false);

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path (.circuit.json)",
        &doc.file_path,
        doc.focus == FocusField::PathInput,
    );
    tree.button(NID_NEW_BLANK, layout::new_blank_rect(), "Clear Board (New Blank)", true, false);
    tree.button(NID_EXPORT_ALL, layout::export_all_rect(), "Export All (CIR+SVG+PNG+PDF)", true, false);

    // 5. Center Schematic Canvas (1 interactive document node)
    let canvas_val = format!(
        "{} | {} parts, {} wires | Out={} | {}",
        doc.preset.short_label(),
        doc.components.len(),
        doc.wires.len(),
        hex_char(doc.telemetry.hex_value),
        doc.telemetry.hex_subtitle
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "Interactive Circuit Schematic Canvas",
        &canvas_val,
        false,
    );

    // 6. Live Readout Panels & Status Bar (3 non-interactive readouts)
    let telem_val = format!(
        "HEX={} ({}) V={} I={} P={}",
        hex_char(doc.telemetry.hex_value),
        doc.telemetry.hex_subtitle,
        fmt_mv(doc.telemetry.vcc_mv),
        fmt_ua(doc.telemetry.total_current_ua),
        fmt_uw(doc.telemetry.total_power_uw)
    );
    tree.panel(NID_TELEMETRY, TELEMETRY_RECT, "7-Segment & Electrical Telemetry", &telem_val);

    let mut scope_summary = String::new();
    for (i, ch) in doc.scope.iter().take(4).enumerate() {
        if i > 0 { scope_summary.push(' '); }
        scope_summary.push_str(&format!("{}={}", ch.name, if ch.latest_high() { 1 } else { 0 }));
    }
    tree.panel(NID_SCOPE_WAVE, SCOPE_WAVE_RECT, "4-Channel Logic Timing Scope", &scope_summary);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (`invoke`, `toggle`, `select`, `focus`, `set_value`).
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CircuitDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 1. Presets (10..=13)
    if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&node_id) {
        let idx = (node_id - NID_PRESET_BASE) as usize;
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle) {
            doc.load_preset(PresetKind::from_index(idx));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    // 2. Part Palette (30..=39)
    if (NID_PART_BASE..NID_PART_BASE + 10).contains(&node_id) {
        let idx = (node_id - NID_PART_BASE) as usize;
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle) {
            let kind = CompKind::from_index(idx);
            doc.place_kind = kind;
            doc.tool = ToolMode::Place;
            doc.status = format!("Selected part {} — click canvas or Add to Grid", kind.full_name());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    // 3. Quick Input Switches (45..=47)
    if (NID_QUICK_INPUT_BASE..NID_QUICK_INPUT_BASE + 3).contains(&node_id) {
        let idx = (node_id - NID_QUICK_INPUT_BASE) as usize;
        if matches!(action, SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select) {
            doc.toggle_quick_input(idx);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_RUN_PAUSE => {
            doc.toggle_running();
            SemanticOutcome::Ok
        }
        NID_STEP_CLOCK | NID_SCOPE_TICK => {
            doc.step_clock();
            SemanticOutcome::Ok
        }
        NID_RESET_PRESET => {
            let p = doc.preset;
            doc.load_preset(p);
            SemanticOutcome::Ok
        }
        NID_WIRE_MODE => {
            doc.tool = if doc.tool == ToolMode::Wire { ToolMode::Select } else { ToolMode::Wire };
            doc.pending_wire = None;
            doc.status = if doc.tool == ToolMode::Wire {
                String::from("Wire mode ON — click output pin then input pin")
            } else {
                String::from("Select mode")
            };
            SemanticOutcome::Ok
        }
        NID_ROTATE_COMP => {
            doc.rotate_selected();
            SemanticOutcome::Ok
        }
        NID_DELETE_COMP => {
            doc.delete_selected_comp();
            SemanticOutcome::Ok
        }
        NID_UNDO => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_EXPORT_CIR => {
            if let Err(e) = doc.export_spice_to_fs(fs) {
                doc.status = format!("SPICE export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_PROJ => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_PROJ => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SELECT_MODE => {
            doc.tool = ToolMode::Select;
            doc.pending_wire = None;
            doc.status = String::from("Select mode — click switches to flip, drag parts to move");
            SemanticOutcome::Ok
        }
        NID_PLACE_MODE => {
            doc.tool = ToolMode::Place;
            doc.pending_wire = None;
            doc.status = format!("Place mode ({}) — click canvas to drop", doc.place_kind.full_name());
            SemanticOutcome::Ok
        }
        NID_ADD_PART_QUICK => {
            doc.place_part_quick();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_GRID => {
            doc.show_grid = !doc.show_grid;
            doc.status = format!("PCB Grid {}", if doc.show_grid { "ON" } else { "OFF" });
            SemanticOutcome::Ok
        }
        NID_TOGGLE_PROBES => {
            doc.show_probes = !doc.show_probes;
            doc.status = format!("Live V/I Probes {}", if doc.show_probes { "ON" } else { "OFF" });
            SemanticOutcome::Ok
        }
        NID_SCOPE_CLEAR => {
            doc.clear_scope();
            SemanticOutcome::Ok
        }
        NID_SCOPE_CYCLE => {
            doc.cycle_test_vector();
            SemanticOutcome::Ok
        }
        NID_PREV_COMP => {
            doc.select_prev_comp();
            SemanticOutcome::Ok
        }
        NID_NEXT_COMP => {
            doc.select_next_comp();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_COMP => {
            doc.toggle_selected_state();
            SemanticOutcome::Ok
        }
        NID_PARAM_DEC => {
            doc.adjust_selected_param(-1);
            SemanticOutcome::Ok
        }
        NID_PARAM_NOMINAL => {
            doc.set_selected_nominal();
            SemanticOutcome::Ok
        }
        NID_PARAM_INC => {
            doc.adjust_selected_param(1);
            SemanticOutcome::Ok
        }
        NID_NUDGE_LEFT => {
            doc.nudge_selected(-16, 0);
            SemanticOutcome::Ok
        }
        NID_NUDGE_RIGHT => {
            doc.nudge_selected(16, 0);
            SemanticOutcome::Ok
        }
        NID_NUDGE_UP => {
            doc.nudge_selected(0, -16);
            SemanticOutcome::Ok
        }
        NID_NUDGE_DOWN => {
            doc.nudge_selected(0, 16);
            SemanticOutcome::Ok
        }
        NID_WIRE_NEXT => {
            doc.wire_selected_to_next();
            SemanticOutcome::Ok
        }
        NID_PREV_WIRE => {
            doc.select_prev_wire();
            SemanticOutcome::Ok
        }
        NID_NEXT_WIRE => {
            doc.select_next_wire();
            SemanticOutcome::Ok
        }
        NID_DEL_WIRE => {
            doc.delete_selected_wire();
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::PathInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.focus = FocusField::PathInput;
                doc.status = format!("Path set to {}", doc.file_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW_BLANK => {
            doc.new_blank_circuit();
            SemanticOutcome::Ok
        }
        NID_EXPORT_ALL => {
            if let Err(e) = doc.export_all_to_fs(fs) {
                doc.status = format!("Batch export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_CANVAS => match action {
            SemanticAction::Invoke => {
                doc.cycle_test_vector();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                let c = cmd.trim();
                if let Some(rest) = c.strip_prefix("toggle:") {
                    if doc.toggle_switch_by_label(rest) {
                        return SemanticOutcome::Ok;
                    }
                    return SemanticOutcome::Unsupported;
                }
                if c.eq_ignore_ascii_case("step") {
                    doc.step_clock();
                    return SemanticOutcome::Ok;
                }
                if let Some(rest) = c.strip_prefix("preset:") {
                    if let Ok(idx) = rest.trim().parse::<usize>() {
                        doc.load_preset(PresetKind::from_index(idx));
                        return SemanticOutcome::Ok;
                    }
                }
                if let Some(rest) = c.strip_prefix("place:") {
                    let mut parts = rest.split(':');
                    if let Some(kstr) = parts.next() {
                        if let Some(kind) = CompKind::from_code(kstr) {
                            let (px, py) = parts
                                .next()
                                .and_then(|xy| {
                                    let mut it = xy.split(',');
                                    let x = it.next()?.trim().parse::<i32>().ok()?;
                                    let y = it.next()?.trim().parse::<i32>().ok()?;
                                    Some((x, y))
                                })
                                .unwrap_or((240, 180));
                            doc.place_component(kind, px, py);
                            return SemanticOutcome::Ok;
                        }
                    }
                }
                SemanticOutcome::Unsupported
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TELEMETRY | NID_SCOPE_WAVE | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
