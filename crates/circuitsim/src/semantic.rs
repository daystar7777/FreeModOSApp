//! CircuitSim — OS-Native Semantic Control v3 tree builder (`61 <= 96` nodes,
//! strictly in-bounds and pairwise non-overlapping `Rect`s), command schema, and
//! `OP_SEMANTIC_ACT` router (`handle_semantic_act`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::CircuitDocument;
use crate::layout::{self, CANVAS_RECT, SCOPE_WAVE_RECT, STATUS_RECT, TELEMETRY_RECT};
use crate::model::{
    fmt_mv, fmt_ohm, fmt_ua, fmt_uw, hex_char, CompKind, FocusField, LedColor, PresetKind,
    ToolMode,
};
use crate::sim::record_scope_tick;

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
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

/// Complete declarative Semantic Control v3 command surface for CircuitSim.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<half|full|latch|divider|0..3>",
        summary: "Load a curated circuit preset",
    },
    CommandSpec {
        verb: "run",
        args: "[on|off|toggle]",
        summary: "Start, pause, or toggle continuous clock simulation",
    },
    CommandSpec {
        verb: "step",
        args: "[count]",
        summary: "Step simulation clock tick(s) and sample scope",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reload active preset to initial settled state",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear board to a blank schematic",
    },
    CommandSpec {
        verb: "tool",
        args: "<select|place|wire>",
        summary: "Select active schematic canvas tool mode",
    },
    CommandSpec {
        verb: "part",
        args: "<SW|CLK|5V|RES|LED|AND|OR|XOR|NOT|NAND>",
        summary: "Select active component kind in palette",
    },
    CommandSpec {
        verb: "place",
        args: "<kind> [x=<N> y=<N>]",
        summary: "Place a gate or component on the schematic canvas",
    },
    CommandSpec {
        verb: "wire",
        args: "<from[:pin] to[:pin] | next>",
        summary: "Connect two component pins or auto-wire to next input",
    },
    CommandSpec {
        verb: "select",
        args: "<id|label|next|prev>",
        summary: "Select component by ID, label, or cycle selection",
    },
    CommandSpec {
        verb: "toggle",
        args: "[label|idx]",
        summary: "Toggle input switch, clock, or selected component state",
    },
    CommandSpec {
        verb: "rotate",
        args: "",
        summary: "Rotate selected component 90 degrees",
    },
    CommandSpec {
        verb: "move",
        args: "dx=<N> dy=<N>",
        summary: "Nudge selected component on the 16px grid",
    },
    CommandSpec {
        verb: "param",
        args: "<+N|-N|=N|inc|dec|nominal>",
        summary: "Adjust selected resistor (Ohm) or DC supply (mV)",
    },
    CommandSpec {
        verb: "delete",
        args: "[comp|wire]",
        summary: "Delete selected component or selected wire",
    },
    CommandSpec {
        verb: "wire.select",
        args: "<next|prev|id>",
        summary: "Select a wire on the schematic",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last schematic edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone schematic edit",
    },
    CommandSpec {
        verb: "grid",
        args: "[on|off|toggle]",
        summary: "Toggle PCB grid overlay",
    },
    CommandSpec {
        verb: "probes",
        args: "[on|off|toggle]",
        summary: "Toggle live voltage/current probes",
    },
    CommandSpec {
        verb: "scope",
        args: "<tick|clear|cycle>",
        summary: "Step, clear, or cycle test vector on logic scope",
    },
    CommandSpec {
        verb: "path",
        args: "<filepath>",
        summary: "Set .circuit.json project file path",
    },
    CommandSpec {
        verb: "save",
        args: "[filepath]",
        summary: "Save schematic project to .circuit.json",
    },
    CommandSpec {
        verb: "load",
        args: "[filepath]",
        summary: "Load schematic project from .circuit.json",
    },
    CommandSpec {
        verb: "export",
        args: "<cir|svg|png|pdf|all>",
        summary: "Export SPICE netlist, SVG, PNG, Lab PDF, or all",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available CircuitSim commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full circuit telemetry and status summary",
    },
];

#[cfg(target_os = "none")]
#[inline]
fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
fn now_ms() -> u64 {
    0
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `CircuitDocument.sem_log`).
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CircuitSim.
pub fn schema_json(doc: &CircuitDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("circuitsim", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`61 <= 96` nodes, pairwise non-overlapping) OS-Native Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &CircuitDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} parts {} wires | {} | HEX={} | {}",
        doc.preset.short_label(),
        doc.components.len(),
        doc.wires.len(),
        if doc.running { "RUN" } else { "PAUSED" },
        hex_char(doc.telemetry.hex_value),
        doc.status
    );
    tree.app_control(layout::APP_CONTROL_RECT, "CircuitSim Control", &ctl_summary);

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
    let run_lbl = if doc.running {
        "Pause Clock (Space)"
    } else {
        "Run Clock (Space)"
    };
    {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
        if doc.running {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_RUN_PAUSE,
            Role::Button,
            st,
            layout::run_pause_rect(),
            run_lbl,
            "",
        );
    }
    tree.button(
        NID_STEP_CLOCK,
        layout::step_clock_rect(),
        "Step Clock Tick (T)",
        true,
        false,
    );
    tree.button(
        NID_RESET_PRESET,
        layout::reset_preset_rect(),
        "Reset Active Preset",
        true,
        false,
    );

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
    tree.button(
        NID_UNDO,
        layout::undo_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );

    tree.button(
        NID_EXPORT_CIR,
        layout::export_cir_rect(),
        "Export SPICE Netlist (.cir)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_SVG,
        layout::export_svg_rect(),
        "Export Schematic SVG",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PNG,
        layout::export_png_rect(),
        "Export Schematic PNG",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export A4 Lab Sheet PDF",
        true,
        false,
    );
    tree.button(
        NID_SAVE_PROJ,
        layout::save_proj_rect(),
        "Save Project (.circuit.json)",
        true,
        false,
    );
    tree.button(
        NID_LOAD_PROJ,
        layout::load_proj_rect(),
        "Load Project (.circuit.json)",
        true,
        false,
    );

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
    tree.button(
        NID_ADD_PART_QUICK,
        layout::add_part_quick_rect(),
        &add_lbl,
        true,
        false,
    );
    tree.checkbox(
        NID_TOGGLE_GRID,
        layout::toggle_grid_rect(),
        "PCB Grid Overlay (G)",
        doc.show_grid,
        true,
    );
    tree.checkbox(
        NID_TOGGLE_PROBES,
        layout::toggle_probes_rect(),
        "Voltage/Current Probes (V)",
        doc.show_probes,
        true,
    );

    let input_ids = doc.input_ids();
    for i in 0..3 {
        if let Some(&cid) = input_ids.get(i) {
            if let Some(c) = doc.components.iter().find(|c| c.id == cid) {
                let lbl = format!(
                    "Toggle Input {} ({})",
                    c.label,
                    if c.switch_on { "1" } else { "0" }
                );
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
    tree.button(
        NID_SCOPE_TICK,
        layout::scope_tick_rect(),
        "Scope Step Tick +1",
        true,
        false,
    );
    tree.button(
        NID_SCOPE_CLEAR,
        layout::scope_clear_rect(),
        "Clear Scope History",
        true,
        false,
    );
    tree.button(
        NID_SCOPE_CYCLE,
        layout::scope_cycle_rect(),
        "Cycle Circuit Test Vector",
        true,
        false,
    );

    // 4. Right Inspector (17 interactive controls)
    tree.button(
        NID_PREV_COMP,
        layout::prev_comp_rect(),
        "Previous Component",
        !doc.components.is_empty(),
        false,
    );
    tree.button(
        NID_NEXT_COMP,
        layout::next_comp_rect(),
        "Next Component",
        !doc.components.is_empty(),
        false,
    );
    let toggle_lbl = match doc.selected_component() {
        Some(c) if matches!(c.kind, CompKind::Switch | CompKind::Clock) => {
            format!(
                "Flip {} ({})",
                c.label,
                if c.switch_on { "1->0" } else { "0->1" }
            )
        }
        Some(c) if c.kind == CompKind::Led => {
            format!("Cycle {} Color ({})", c.label, c.led_color.name())
        }
        Some(c) if c.kind == CompKind::Resistor => {
            format!(
                "Toggle {} GND ({})",
                c.label,
                if c.to_gnd { "ON" } else { "OFF" }
            )
        }
        Some(c) => format!("Rotate {}", c.label),
        None => String::from("Toggle Component"),
    };
    {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
        if doc.selected_comp.is_some() {
            st |= ST_ENABLED;
        }
        tree.push(
            NID_TOGGLE_COMP,
            Role::Button,
            st,
            layout::toggle_comp_state_rect(),
            &toggle_lbl,
            "",
        );
    }

    let (dec_lbl, nom_lbl, nom_val, inc_lbl) = match doc.selected_component() {
        Some(c) if c.kind == CompKind::Resistor => (
            String::from("Decrease Resistance (Ohm)"),
            String::from("Resistance (Reset 1k)"),
            fmt_ohm(c.resistance_ohm),
            String::from("Increase Resistance (Ohm)"),
        ),
        Some(c) if c.kind == CompKind::DcSource => (
            String::from("Decrease Supply Voltage (mV)"),
            String::from("Supply Voltage (Reset 5V)"),
            fmt_mv(c.voltage_mv),
            String::from("Increase Supply Voltage (mV)"),
        ),
        Some(c) => (
            String::from("Decrease Parameter"),
            format!("Parameter: {}", c.label),
            String::from(c.kind.short_label()),
            String::from("Increase Parameter"),
        ),
        None => (
            String::from("Decrease Parameter"),
            String::from("Parameter Nominal"),
            String::from("None"),
            String::from("Increase Parameter"),
        ),
    };
    tree.button(
        NID_PARAM_DEC,
        layout::param_dec_rect(),
        &dec_lbl,
        doc.selected_comp.is_some(),
        false,
    );
    {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE;
        if doc.selected_comp.is_some() {
            st |= ST_ENABLED;
        }
        tree.push(
            NID_PARAM_NOMINAL,
            Role::Slider,
            st,
            layout::param_nominal_rect(),
            &nom_lbl,
            &nom_val,
        );
    }
    tree.button(
        NID_PARAM_INC,
        layout::param_inc_rect(),
        &inc_lbl,
        doc.selected_comp.is_some(),
        false,
    );

    tree.button(
        NID_NUDGE_LEFT,
        layout::nudge_left_rect(),
        "Nudge Component Left",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(
        NID_NUDGE_RIGHT,
        layout::nudge_right_rect(),
        "Nudge Component Right",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(
        NID_NUDGE_UP,
        layout::nudge_up_rect(),
        "Nudge Component Up",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(
        NID_NUDGE_DOWN,
        layout::nudge_down_rect(),
        "Nudge Component Down",
        doc.selected_comp.is_some(),
        false,
    );
    tree.button(
        NID_WIRE_NEXT,
        layout::wire_next_rect(),
        "Connect Selected to Next Free Input",
        doc.selected_comp.is_some() && doc.components.len() >= 2,
        false,
    );

    tree.button(
        NID_PREV_WIRE,
        layout::prev_wire_rect(),
        "Previous Wire",
        !doc.wires.is_empty(),
        false,
    );
    tree.button(
        NID_NEXT_WIRE,
        layout::next_wire_rect(),
        "Next Wire",
        !doc.wires.is_empty(),
        false,
    );
    tree.button(
        NID_DEL_WIRE,
        layout::del_wire_rect(),
        "Delete Selected Wire",
        doc.selected_wire.is_some(),
        false,
    );

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path (.circuit.json)",
        &doc.file_path,
        doc.focus == FocusField::PathInput,
    );
    tree.button(
        NID_NEW_BLANK,
        layout::new_blank_rect(),
        "Clear Board (New Blank)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_ALL,
        layout::export_all_rect(),
        "Export All (CIR+SVG+PNG+PDF)",
        true,
        false,
    );

    // 5. Center Schematic Canvas (Role::Canvas with CAP_COMMAND | CAP_SCROLL | CAP_SET_VALUE | CAP_INVOKE)
    let canvas_val = format!(
        "{} | {} parts, {} wires | Out={} | {}",
        doc.preset.short_label(),
        doc.components.len(),
        doc.wires.len(),
        hex_char(doc.telemetry.hex_value),
        doc.telemetry.hex_subtitle
    );
    {
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_SET_VALUE
            | CAP_INVOKE;
        if doc.focus == FocusField::None {
            st |= ST_FOCUSED;
        }
        tree.push(
            NID_CANVAS,
            Role::Canvas,
            st,
            CANVAS_RECT,
            "Interactive Circuit Schematic Canvas",
            &canvas_val,
        );
    }

    // 6. Live Readout Panels, Logic Scope ScrollArea & Status Bar
    let telem_val = format!(
        "HEX={} ({}) V={} I={} P={}",
        hex_char(doc.telemetry.hex_value),
        doc.telemetry.hex_subtitle,
        fmt_mv(doc.telemetry.vcc_mv),
        fmt_ua(doc.telemetry.total_current_ua),
        fmt_uw(doc.telemetry.total_power_uw)
    );
    tree.panel(
        NID_TELEMETRY,
        TELEMETRY_RECT,
        "7-Segment & Electrical Telemetry",
        &telem_val,
    );

    let mut scope_summary = String::new();
    for (i, ch) in doc.scope.iter().take(4).enumerate() {
        if i > 0 {
            scope_summary.push(' ');
        }
        scope_summary.push_str(&format!("{}={}", ch.name, if ch.latest_high() { 1 } else { 0 }));
    }
    tree.scrollarea(
        NID_SCOPE_WAVE,
        SCOPE_WAVE_RECT,
        "4-Channel Logic Timing Scope",
        &scope_summary,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_comp_kind(arg: &str) -> Option<CompKind> {
    let s = arg.trim();
    if let Some(k) = CompKind::from_code(s) {
        return Some(k);
    }
    if verb_eq(s, "switch") || verb_eq(s, "sw") {
        Some(CompKind::Switch)
    } else if verb_eq(s, "clock") || verb_eq(s, "clk") {
        Some(CompKind::Clock)
    } else if verb_eq(s, "dcsource") || verb_eq(s, "vdc") || verb_eq(s, "5v") || verb_eq(s, "dc") {
        Some(CompKind::DcSource)
    } else if verb_eq(s, "resistor") || verb_eq(s, "res") || verb_eq(s, "r") {
        Some(CompKind::Resistor)
    } else if verb_eq(s, "led") {
        Some(CompKind::Led)
    } else if verb_eq(s, "and") {
        Some(CompKind::And)
    } else if verb_eq(s, "or") {
        Some(CompKind::Or)
    } else if verb_eq(s, "xor") {
        Some(CompKind::Xor)
    } else if verb_eq(s, "not") || verb_eq(s, "inv") {
        Some(CompKind::Not)
    } else if verb_eq(s, "nand") {
        Some(CompKind::Nand)
    } else {
        None
    }
}

fn parse_preset_kind(arg: &str) -> Option<PresetKind> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return (idx < PresetKind::ALL.len()).then(|| PresetKind::from_index(idx));
    }
    if verb_eq(s, "half") || verb_eq(s, "half_adder") {
        Some(PresetKind::HalfAdder)
    } else if verb_eq(s, "full") || verb_eq(s, "full_adder") {
        Some(PresetKind::FullAdder)
    } else if verb_eq(s, "latch") || verb_eq(s, "sr") || verb_eq(s, "sr_nand_latch") {
        Some(PresetKind::SrNandLatch)
    } else if verb_eq(s, "dc") || verb_eq(s, "divider") || verb_eq(s, "led_divider") {
        Some(PresetKind::LedDivider)
    } else {
        None
    }
}

fn parse_comp_ref(doc: &CircuitDocument, token: &str) -> Option<(u32, Option<usize>)> {
    let (head, pin) = match token.split_once(':') {
        Some((a, b)) => {
            let p_str = b.trim().strip_prefix('P').or_else(|| b.trim().strip_prefix('p')).unwrap_or(b.trim());
            let p = p_str.parse::<usize>().ok()?;
            (a.trim(), Some(p))
        }
        None => (token.trim(), None),
    };
    let clean = head.strip_prefix('#').unwrap_or(head);
    if let Ok(id) = clean.parse::<u32>() {
        if doc.components.iter().any(|c| c.id == id) {
            return Some((id, pin));
        }
    }
    doc.components
        .iter()
        .find(|c| c.label.eq_ignore_ascii_case(clean))
        .map(|c| (c.id, pin))
}

fn handle_param_adjust(doc: &mut CircuitDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "nominal") || verb_eq(s, "reset") {
        doc.set_selected_nominal();
        return SemanticOutcome::Ok;
    }
    let Some(id) = doc.selected_comp else {
        return SemanticOutcome::Unsupported;
    };
    let Some(idx) = doc.components.iter().position(|c| c.id == id) else {
        return SemanticOutcome::Unsupported;
    };
    match doc.components[idx].kind {
        CompKind::Resistor => {
            let cur = doc.components[idx].resistance_ohm as i32;
            let step = if cur >= 2_000 {
                500
            } else if cur >= 500 {
                100
            } else {
                50
            };
            let clean = s
                .strip_suffix("ohm")
                .or_else(|| s.strip_suffix("OHM"))
                .or_else(|| s.strip_suffix('R'))
                .unwrap_or(s)
                .trim();
            let Some(next) = parse_adjust_delta(clean, cur, step, 50, 100_000) else {
                return SemanticOutcome::Unsupported;
            };
            doc.push_undo();
            doc.components[idx].resistance_ohm = next as i64;
            let lbl = doc.components[idx].label.clone();
            doc.resimulate();
            record_scope_tick(&doc.components, &mut doc.scope);
            doc.status = format!(
                "{} = {} | I={} P={}",
                lbl,
                fmt_ohm(next as i64),
                fmt_ua(doc.components[idx].current_ua),
                fmt_uw(doc.components[idx].power_uw)
            );
            SemanticOutcome::Ok
        }
        CompKind::DcSource => {
            let cur = doc.components[idx].voltage_mv as i32;
            let clean = s
                .strip_suffix("mv")
                .or_else(|| s.strip_suffix("mV"))
                .or_else(|| s.strip_suffix("MV"))
                .unwrap_or(s)
                .trim();
            let Some(next) = parse_adjust_delta(clean, cur, 500, 500, 15_000) else {
                return SemanticOutcome::Unsupported;
            };
            doc.push_undo();
            doc.components[idx].voltage_mv = next as i64;
            let lbl = doc.components[idx].label.clone();
            doc.resimulate();
            record_scope_tick(&doc.components, &mut doc.scope);
            doc.status = format!("{} = {} | {}", lbl, fmt_mv(next as i64), doc.telemetry.hex_subtitle);
            SemanticOutcome::Ok
        }
        CompKind::Led => {
            let col = if verb_eq(s, "amber") {
                Some(LedColor::Amber)
            } else if verb_eq(s, "emerald") || verb_eq(s, "green") {
                Some(LedColor::Emerald)
            } else if verb_eq(s, "cyan") || verb_eq(s, "blue") {
                Some(LedColor::Cyan)
            } else if verb_eq(s, "red") {
                Some(LedColor::Red)
            } else if verb_eq(s, "inc") || verb_eq(s, "dec") || s == "+1" || s == "-1" || verb_eq(s, "next") {
                Some(doc.components[idx].led_color.next())
            } else {
                None
            };
            let Some(c) = col else {
                return SemanticOutcome::Unsupported;
            };
            doc.push_undo();
            doc.components[idx].led_color = c;
            let lbl = doc.components[idx].label.clone();
            doc.status = format!("{} LED color -> {}", lbl, c.name());
            SemanticOutcome::Ok
        }
        CompKind::Switch | CompKind::Clock => {
            if verb_eq(s, "toggle") || verb_eq(s, "inc") || verb_eq(s, "dec") || s == "+1" || s == "-1" {
                doc.toggle_switch_by_id(id);
                SemanticOutcome::Ok
            } else if verb_eq(s, "on") || s == "1" || verb_eq(s, "true") || verb_eq(s, "max") {
                if !doc.components[idx].switch_on {
                    doc.toggle_switch_by_id(id);
                }
                SemanticOutcome::Ok
            } else if verb_eq(s, "off") || s == "0" || verb_eq(s, "false") || verb_eq(s, "min") {
                if doc.components[idx].switch_on {
                    doc.toggle_switch_by_id(id);
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        _ => {
            if verb_eq(s, "inc") || s == "+1" {
                doc.adjust_selected_param(1);
                SemanticOutcome::Ok
            } else if verb_eq(s, "dec") || s == "-1" {
                doc.adjust_selected_param(-1);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
    }
}

fn handle_scope_scroll(doc: &mut CircuitDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "tick") {
        doc.step_clock();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "cycle") {
        doc.cycle_test_vector();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "clear") || verb_eq(s, "reset") || verb_eq(s, "top") || verb_eq(s, "home") {
        doc.clear_scope();
        return SemanticOutcome::Ok;
    }
    if let Some(rest) = s.strip_prefix('+') {
        if let Ok(n) = rest.parse::<usize>() {
            let steps = n.clamp(1, 32);
            for _ in 0..steps {
                doc.step_clock();
            }
            return SemanticOutcome::Ok;
        }
    }
    SemanticOutcome::Unsupported
}

fn handle_canvas_scroll(doc: &mut CircuitDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        doc.nudge_selected(-16, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.nudge_selected(16, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.nudge_selected(0, -16);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.nudge_selected(0, 16);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "next") || verb_eq(s, "page_down") {
        doc.select_next_comp();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "page_up") {
        doc.select_prev_comp();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        doc.focus = FocusField::None;
        doc.tool = ToolMode::Select;
        doc.pending_wire = None;
        doc.status = String::from("Canvas view reset (Select mode)");
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against CircuitSim state.
pub fn execute_command<F: FsBackend>(
    doc: &mut CircuitDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    // Legacy colon command compatibility (`toggle:B`, `preset:0`, `place:NAND:260,180`)
    if let Some(rest) = trimmed.strip_prefix("toggle:") {
        if doc.toggle_switch_by_label(rest) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "toggle", rest, &doc.status);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if let Some(rest) = trimmed.strip_prefix("preset:") {
        if let Some(p) = parse_preset_kind(rest) {
            doc.load_preset(p);
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "preset", p.code(), &doc.status);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if let Some(rest) = trimmed.strip_prefix("place:") {
        let mut parts = rest.split(':');
        if let Some(kstr) = parts.next() {
            if let Some(kind) = parse_comp_kind(kstr) {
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
                doc.sem_log
                    .log_cmd(now_ms(), LogActor::Agent, 0, "place", kind.code(), &doc.status);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    let (verb, args) = parse_command_line(trimmed);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset_kind(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.load_preset(p);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "preset", p.code(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "run") || verb_eq(verb, "sim") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_running();
        } else if verb_eq(a, "on") || verb_eq(a, "start") || a == "1" || verb_eq(a, "true") {
            doc.running = true;
            doc.status = String::from("Simulation RUNNING (Space to pause)");
        } else if verb_eq(a, "off") || verb_eq(a, "pause") || verb_eq(a, "stop") || a == "0" || verb_eq(a, "false") {
            doc.running = false;
            doc.status = String::from("Simulation PAUSED (settled)");
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "run", if doc.running { "on" } else { "off" }, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "step") || verb_eq(verb, "tick") {
        let count = if args.trim().is_empty() {
            1usize
        } else {
            match args.trim().parse::<usize>() {
                Ok(n) if (1..=64).contains(&n) => n,
                _ => return SemanticOutcome::Unsupported,
            }
        };
        for _ in 0..count {
            doc.step_clock();
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "step", "clock", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset") {
        let p = doc.preset;
        doc.load_preset(p);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "reset", p.code(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") || verb_eq(verb, "new") {
        doc.new_blank_circuit();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "clear", "board", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let a = args.trim();
        if verb_eq(a, "select") {
            doc.tool = ToolMode::Select;
            doc.pending_wire = None;
            doc.status = String::from("Select mode");
        } else if verb_eq(a, "place") {
            doc.tool = ToolMode::Place;
            doc.pending_wire = None;
            doc.status = format!("Place mode ({})", doc.place_kind.full_name());
        } else if verb_eq(a, "wire") {
            doc.tool = ToolMode::Wire;
            doc.pending_wire = None;
            doc.status = String::from("Wire mode ON — click output pin then input pin");
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "tool", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "part") {
        let Some(kind) = parse_comp_kind(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.place_kind = kind;
        doc.tool = ToolMode::Place;
        doc.pending_wire = None;
        doc.status = format!("Selected part {} — click canvas or Add to Grid", kind.full_name());
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "part", kind.code(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "place") || verb_eq(verb, "add") {
        let (first, rest) = parse_command_line(args);
        if first.is_empty() {
            doc.place_part_quick();
            doc.sem_log.log_cmd(
                now_ms(),
                LogActor::Agent,
                0,
                "place",
                doc.place_kind.code(),
                &doc.status,
            );
            return SemanticOutcome::Ok;
        }
        let kind_str = if first.contains('=') {
            match parse_kv_arg(args, "kind") {
                Some(k) => k,
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            first
        };
        let Some(kind) = parse_comp_kind(kind_str) else {
            return SemanticOutcome::Unsupported;
        };
        let kv = if first.contains('=') { args } else { rest };
        let x_opt = parse_kv_arg(kv, "x");
        let y_opt = parse_kv_arg(kv, "y");
        if x_opt.is_some() || y_opt.is_some() {
            let Some(x) = x_opt.and_then(|v| v.parse::<i32>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(y) = y_opt.and_then(|v| v.parse::<i32>().ok()) else {
                return SemanticOutcome::Unsupported;
            };
            doc.place_component(kind, x, y);
        } else {
            doc.place_kind = kind;
            doc.place_part_quick();
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "place", kind.code(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wire") || verb_eq(verb, "connect") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            return if doc.wire_selected_to_next() {
                doc.sem_log
                    .log_cmd(now_ms(), LogActor::Agent, 0, "wire", "next", &doc.status);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let (from_tok, to_tok) = if let (Some(f), Some(t)) = (parse_kv_arg(a, "from"), parse_kv_arg(a, "to")) {
            (f, t)
        } else {
            let (t1, rest) = parse_command_line(a);
            let (t2, _) = parse_command_line(rest);
            (t1, t2)
        };
        let Some((fc_id, f_pin_opt)) = parse_comp_ref(doc, from_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some((tc_id, t_pin_opt)) = parse_comp_ref(doc, to_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(fc) = doc.components.iter().find(|c| c.id == fc_id) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(from_pin) = f_pin_opt.or_else(|| fc.kind.output_pin()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(tc) = doc.components.iter().find(|c| c.id == tc_id) else {
            return SemanticOutcome::Unsupported;
        };
        let in_cnt = tc.kind.input_pin_count();
        if in_cnt == 0 {
            return SemanticOutcome::Unsupported;
        }
        let to_pin = match t_pin_opt {
            Some(p) if p < in_cnt => p,
            Some(_) => return SemanticOutcome::Unsupported,
            None => (0..in_cnt)
                .find(|&p| !doc.wires.iter().any(|w| w.to_comp == tc_id && w.to_pin == p))
                .unwrap_or(0),
        };
        return if doc.add_wire(fc_id, from_pin, tc_id, to_pin) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "wire", a, &doc.status);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "next") {
            doc.select_next_comp();
        } else if verb_eq(a, "prev") {
            doc.select_prev_comp();
        } else if let Some((id, _)) = parse_comp_ref(doc, a) {
            doc.selected_comp = Some(id);
            if let Some(c) = doc.selected_component() {
                doc.status = format!("Selected {} ({})", c.label, c.kind.full_name());
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "select", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "toggle") {
        let a = args.trim();
        if a.is_empty() {
            if doc.selected_comp.is_none() {
                return SemanticOutcome::Unsupported;
            }
            doc.toggle_selected_state();
        } else if let Ok(idx) = a.parse::<usize>() {
            let ids = doc.input_ids();
            if idx < ids.len() {
                doc.toggle_switch_by_id(ids[idx]);
            } else {
                return SemanticOutcome::Unsupported;
            }
        } else if !doc.toggle_switch_by_label(a) {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "toggle", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rotate") {
        if doc.selected_comp.is_none() {
            return SemanticOutcome::Unsupported;
        }
        doc.rotate_selected();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "rotate", "comp", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") || verb_eq(verb, "nudge") {
        if doc.selected_comp.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        doc.nudge_selected(dx, dy);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "move", "comp", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "param") {
        let out = handle_param_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "param", args.trim(), &doc.status);
        }
        return out;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "comp") || verb_eq(a, "component") {
            if doc.selected_comp.is_none() {
                return SemanticOutcome::Unsupported;
            }
            doc.delete_selected_comp();
        } else if verb_eq(a, "wire") {
            if doc.selected_wire.is_none() {
                return SemanticOutcome::Unsupported;
            }
            doc.delete_selected_wire();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "delete", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wire.select") {
        let a = args.trim();
        if verb_eq(a, "next") {
            doc.select_next_wire();
        } else if verb_eq(a, "prev") {
            doc.select_prev_wire();
        } else if let Ok(wid) = a.strip_prefix('W').or_else(|| a.strip_prefix('w')).unwrap_or(a).parse::<u32>() {
            if let Some(w) = doc.wires.iter().find(|w| w.id == wid) {
                doc.selected_wire = Some(w.id);
                doc.status = format!("Selected Wire W{} ({})", w.id, fmt_mv(w.voltage_mv));
            } else {
                return SemanticOutcome::Unsupported;
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "wire.select", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "undo", "schematic", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "redo", "schematic", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.show_grid = !doc.show_grid;
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.show_grid = true;
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.show_grid = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!("PCB Grid {}", if doc.show_grid { "ON" } else { "OFF" });
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "grid", "canvas", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "probes") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.show_probes = !doc.show_probes;
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.show_probes = true;
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.show_probes = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!("Live V/I Probes {}", if doc.show_probes { "ON" } else { "OFF" });
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "probes", "canvas", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scope") {
        let a = args.trim();
        if verb_eq(a, "tick") || verb_eq(a, "step") {
            doc.step_clock();
        } else if verb_eq(a, "clear") {
            doc.clear_scope();
        } else if verb_eq(a, "cycle") {
            doc.cycle_test_vector();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "scope", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set to {}", doc.file_path);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "path", p, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "save", &doc.file_path, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "load", &doc.file_path, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        let res = if verb_eq(fmt, "cir") || verb_eq(fmt, "spice") {
            doc.export_spice_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "svg") {
            doc.export_svg_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "png") {
            doc.export_png_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "pdf") {
            doc.export_pdf_to_fs(fs).map(|_| ())
        } else if fmt.is_empty() || verb_eq(fmt, "all") {
            doc.export_all_to_fs(fs).map(|_| ())
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export failed: {e}");
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "export", fmt, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: preset run step reset clear tool part place wire select toggle rotate move param delete undo redo grid probes scope save load export",
        );
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "circuitsim", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "schema", "circuitsim", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} parts {} wires | HEX={} ({}) | V={} I={} P={}",
            doc.preset.short_label(),
            doc.components.len(),
            doc.wires.len(),
            hex_char(doc.telemetry.hex_value),
            doc.telemetry.hex_subtitle,
            fmt_mv(doc.telemetry.vcc_mv),
            fmt_ua(doc.telemetry.total_current_ua),
            fmt_uw(doc.telemetry.total_power_uw)
        );
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "circuitsim", &doc.status);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CircuitDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 1. Presets (10..=13)
    if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&node_id) {
        let idx = (node_id - NID_PRESET_BASE) as usize;
        if matches!(
            action,
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle
        ) {
            doc.load_preset(PresetKind::from_index(idx));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    // 2. Part Palette (30..=39)
    if (NID_PART_BASE..NID_PART_BASE + 10).contains(&node_id) {
        let idx = (node_id - NID_PART_BASE) as usize;
        if matches!(
            action,
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle
        ) {
            let kind = CompKind::from_index(idx);
            doc.place_kind = kind;
            doc.tool = ToolMode::Place;
            doc.status = format!(
                "Selected part {} — click canvas or Add to Grid",
                kind.full_name()
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    // 3. Quick Input Switches (45..=47)
    if (NID_QUICK_INPUT_BASE..NID_QUICK_INPUT_BASE + 3).contains(&node_id) {
        let idx = (node_id - NID_QUICK_INPUT_BASE) as usize;
        if matches!(
            action,
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select
        ) {
            doc.toggle_quick_input(idx);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_RUN_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_running();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STEP_CLOCK | NID_SCOPE_TICK => match action {
            SemanticAction::Invoke => {
                doc.step_clock();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_PRESET => match action {
            SemanticAction::Invoke => {
                let p = doc.preset;
                doc.load_preset(p);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WIRE_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.tool = if doc.tool == ToolMode::Wire {
                    ToolMode::Select
                } else {
                    ToolMode::Wire
                };
                doc.pending_wire = None;
                doc.status = if doc.tool == ToolMode::Wire {
                    String::from("Wire mode ON — click output pin then input pin")
                } else {
                    String::from("Select mode")
                };
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ROTATE_COMP => match action {
            SemanticAction::Invoke => {
                doc.rotate_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DELETE_COMP => match action {
            SemanticAction::Invoke => {
                doc.delete_selected_comp();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_CIR => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_spice_to_fs(fs) {
                    doc.status = format!("SPICE export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SVG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_svg_to_fs(fs) {
                    doc.status = format!("SVG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png_to_fs(fs) {
                    doc.status = format!("PNG export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_project_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_project_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SELECT_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.tool = ToolMode::Select;
                doc.pending_wire = None;
                doc.status = String::from("Select mode — click switches to flip, drag parts to move");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLACE_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.tool = ToolMode::Place;
                doc.pending_wire = None;
                doc.status = format!("Place mode ({}) — click canvas to drop", doc.place_kind.full_name());
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_PART_QUICK => match action {
            SemanticAction::Invoke => {
                doc.place_part_quick();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_GRID => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.show_grid = !doc.show_grid;
                doc.status = format!("PCB Grid {}", if doc.show_grid { "ON" } else { "OFF" });
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_PROBES => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.show_probes = !doc.show_probes;
                doc.status = format!("Live V/I Probes {}", if doc.show_probes { "ON" } else { "OFF" });
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCOPE_CLEAR => match action {
            SemanticAction::Invoke => {
                doc.clear_scope();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCOPE_CYCLE => match action {
            SemanticAction::Invoke => {
                doc.cycle_test_vector();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_COMP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.select_prev_comp();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_COMP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.select_next_comp();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_COMP => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_selected_state();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PARAM_DEC => match action {
            SemanticAction::Invoke => {
                doc.adjust_selected_param(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_param_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_PARAM_NOMINAL => match action {
            SemanticAction::Invoke => {
                doc.set_selected_nominal();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_param_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PARAM_INC => match action {
            SemanticAction::Invoke => {
                doc.adjust_selected_param(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_param_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUDGE_LEFT => match action {
            SemanticAction::Invoke => {
                doc.nudge_selected(-16, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUDGE_RIGHT => match action {
            SemanticAction::Invoke => {
                doc.nudge_selected(16, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUDGE_UP => match action {
            SemanticAction::Invoke => {
                doc.nudge_selected(0, -16);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUDGE_DOWN => match action {
            SemanticAction::Invoke => {
                doc.nudge_selected(0, 16);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_WIRE_NEXT => match action {
            SemanticAction::Invoke => {
                doc.wire_selected_to_next();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_WIRE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.select_prev_wire();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_WIRE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.select_next_wire();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_WIRE => match action {
            SemanticAction::Invoke => {
                doc.delete_selected_wire();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_NEW_BLANK => match action {
            SemanticAction::Invoke => {
                doc.new_blank_circuit();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ALL => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_all_to_fs(fs) {
                    doc.status = format!("Batch export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Invoke => {
                doc.cycle_test_vector();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(doc, arg),
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCOPE_WAVE => match action {
            SemanticAction::Scroll(arg) => handle_scope_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TELEMETRY | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
