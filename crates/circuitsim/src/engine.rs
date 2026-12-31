//! CircuitSim — Core interactive document engine, editing operations, clock/scope
//! simulation loop, 24-level Undo/Redo history, and `FsBackend` export/save/load.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, SemanticLogger};
use studio_io::FsBackend;

use crate::export::{
    parse_project_json, render_pdf, render_png, render_spice, render_svg, serialize_project_json,
    ProjectData,
};
use crate::layout::{hit_component, hit_pin};
use crate::model::{
    fmt_mv, fmt_ohm, fmt_ua, fmt_uw, snap_grid, CompKind, Component, EditSnapshot, FocusField,
    LedColor, PresetKind, ScopeChannel, SimTelemetry, ToolMode, Wire, CANVAS_H, CANVAS_W,
    LOGIC_HIGH_MV, MAX_UNDO,
};
use crate::presets::build_preset;
use crate::sim::{default_scope_channels, record_scope_tick, solve_circuit};

pub const DEFAULT_PROJECT_PATH: &str = "/home/circuit.circuit.json";
pub const DEFAULT_SPICE_PATH: &str = "/home/circuit.cir";
pub const DEFAULT_SVG_PATH: &str = "/home/circuit.svg";
pub const DEFAULT_PNG_PATH: &str = "/home/circuit.png";
pub const DEFAULT_PDF_PATH: &str = "/home/circuit_lab.pdf";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragState {
    pub comp_id: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingWire {
    pub from_comp: u32,
    pub from_pin: usize,
}

pub struct CircuitDocument {
    pub preset: PresetKind,
    pub title: String,
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    pub scope: Vec<ScopeChannel>,
    pub telemetry: SimTelemetry,
    pub next_comp_id: u32,
    pub next_wire_id: u32,

    pub tool: ToolMode,
    pub place_kind: CompKind,
    pub selected_comp: Option<u32>,
    pub selected_wire: Option<u32>,
    pub pending_wire: Option<PendingWire>,
    pub drag: Option<DragState>,

    pub running: bool,
    pub show_grid: bool,
    pub show_probes: bool,
    pub tick_count: u64,
    pub cycle_step: usize,

    pub undo_stack: Vec<EditSnapshot>,
    pub redo_stack: Vec<EditSnapshot>,

    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl CircuitDocument {
    /// Initialize CircuitSim PAUSED and pre-settled on the vibrant Half Adder showcase.
    pub fn new() -> Self {
        let built = build_preset(PresetKind::HalfAdder);
        let status = format!(
            "Half Adder settled: A=1 B=1 -> SUM=0 CARRY=1 | V={} I={}",
            fmt_mv(built.telemetry.vcc_mv),
            fmt_ua(built.telemetry.total_current_ua),
        );
        Self {
            preset: PresetKind::HalfAdder,
            title: built.title,
            components: built.components,
            wires: built.wires,
            scope: built.scope,
            telemetry: built.telemetry,
            next_comp_id: built.next_comp_id,
            next_wire_id: built.next_wire_id,
            tool: ToolMode::Select,
            place_kind: CompKind::And,
            selected_comp: built.selected_comp,
            selected_wire: Some(1),
            pending_wire: None,
            drag: None,
            running: false, // Paused by default for <5ms startup & crisp semantic testing
            show_grid: true,
            show_probes: true,
            tick_count: built.tick_count,
            cycle_step: 3,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            focus: FocusField::None,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            status,
            sem_log: SemanticLogger::new("circuitsim"),
        }
    }

    pub fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            preset: self.preset,
            title: self.title.clone(),
            components: self.components.clone(),
            wires: self.wires.clone(),
            next_comp_id: self.next_comp_id,
            next_wire_id: self.next_wire_id,
            selected_comp: self.selected_comp,
            selected_wire: self.selected_wire,
            tick_count: self.tick_count,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn apply_snapshot(&mut self, snap: EditSnapshot) {
        self.preset = snap.preset;
        self.title = snap.title;
        self.components = snap.components;
        self.wires = snap.wires;
        self.next_comp_id = snap.next_comp_id;
        self.next_wire_id = snap.next_wire_id;
        self.selected_comp = snap.selected_comp;
        self.selected_wire = snap.selected_wire;
        self.tick_count = snap.tick_count;
        self.pending_wire = None;
        self.drag = None;
        self.scope = default_scope_channels(self.preset, &self.components);
        self.resimulate();
        record_scope_tick(&self.components, &mut self.scope);
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.apply_snapshot(prev);
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.apply_snapshot(next);
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    pub fn resimulate(&mut self) {
        self.telemetry = solve_circuit(self.preset, &mut self.components, &mut self.wires);
    }

    pub fn load_preset(&mut self, preset: PresetKind) {
        self.push_undo();
        let built = build_preset(preset);
        self.preset = preset;
        self.title = built.title;
        self.components = built.components;
        self.wires = built.wires;
        self.scope = built.scope;
        self.telemetry = built.telemetry;
        self.next_comp_id = built.next_comp_id;
        self.next_wire_id = built.next_wire_id;
        self.selected_comp = built.selected_comp;
        self.selected_wire = self.wires.first().map(|w| w.id);
        self.pending_wire = None;
        self.drag = None;
        self.running = false;
        self.tick_count = built.tick_count;
        self.cycle_step = 0;
        self.status = format!(
            "Loaded {} | V={} I={} P={}",
            preset.title(),
            fmt_mv(self.telemetry.vcc_mv),
            fmt_ua(self.telemetry.total_current_ua),
            fmt_uw(self.telemetry.total_power_uw)
        );
    }

    pub fn new_blank_circuit(&mut self) {
        self.push_undo();
        self.title = String::from("Custom Schematic");
        self.components.clear();
        self.wires.clear();
        self.next_comp_id = 1;
        self.next_wire_id = 1;
        self.selected_comp = None;
        self.selected_wire = None;
        self.pending_wire = None;
        self.drag = None;
        self.running = false;
        self.scope = default_scope_channels(self.preset, &self.components);
        self.resimulate();
        self.tick_count = 0;
        self.status = String::from("Cleared board — select a part and click Place/Canvas");
    }

    pub fn toggle_running(&mut self) {
        self.running = !self.running;
        self.status = if self.running {
            String::from("Simulation RUNNING (Space to pause)")
        } else {
            String::from("Simulation PAUSED (settled)")
        };
    }

    /// Advance one clock tick (`T`): flips all `Clock` components, re-solves, and appends to 32-tick scope.
    pub fn step_clock(&mut self) {
        let mut flipped_clocks = 0usize;
        for c in self.components.iter_mut() {
            if c.kind == CompKind::Clock {
                c.switch_on = !c.switch_on;
                flipped_clocks += 1;
            }
        }
        self.resimulate();
        self.tick_count = self.tick_count.saturating_add(1);
        record_scope_tick(&self.components, &mut self.scope);
        self.status = if flipped_clocks > 0 {
            format!(
                "Tick #{} ({} clk toggled) | I={} P={}",
                self.tick_count,
                flipped_clocks,
                fmt_ua(self.telemetry.total_current_ua),
                fmt_uw(self.telemetry.total_power_uw)
            )
        } else {
            format!(
                "Sampled Tick #{} | {} | I={}",
                self.tick_count,
                self.telemetry.hex_subtitle,
                fmt_ua(self.telemetry.total_current_ua)
            )
        };
    }

    /// Cycle test vector inputs for the active preset so users/tests can sweep states in one click.
    pub fn cycle_test_vector(&mut self) {
        self.cycle_step = self.cycle_step.wrapping_add(1);
        match self.preset {
            PresetKind::HalfAdder => {
                let s = self.cycle_step & 3;
                self.set_switch_by_index(0, (s & 1) != 0);
                self.set_switch_by_index(1, (s & 2) != 0);
            }
            PresetKind::FullAdder => {
                let s = self.cycle_step & 7;
                self.set_switch_by_index(0, (s & 1) != 0);
                self.set_switch_by_index(1, (s & 2) != 0);
                self.set_switch_by_index(2, (s & 4) != 0);
            }
            PresetKind::SrNandLatch => {
                // Cycle SET -> HOLD -> RESET -> HOLD
                let (s, r) = match self.cycle_step % 4 {
                    0 => (true, false),
                    1 => (false, false),
                    2 => (false, true),
                    _ => (false, false),
                };
                self.set_switch_by_index(0, s);
                self.set_switch_by_index(1, r);
            }
            PresetKind::LedDivider => {
                // Sweep DC supply 3V -> 5V -> 7V -> 9V
                let mv = match self.cycle_step % 4 {
                    0 => 3_000,
                    1 => 5_000,
                    2 => 7_000,
                    _ => 9_000,
                };
                if let Some(v) = self.components.iter_mut().find(|c| c.kind == CompKind::DcSource) {
                    v.voltage_mv = mv;
                }
            }
        }
        self.resimulate();
        self.tick_count = self.tick_count.saturating_add(1);
        record_scope_tick(&self.components, &mut self.scope);
        self.status = format!(
            "Cycle #{} -> {} | I={}",
            self.cycle_step,
            self.telemetry.hex_subtitle,
            fmt_ua(self.telemetry.total_current_ua)
        );
    }

    pub fn clear_scope(&mut self) {
        for ch in self.scope.iter_mut() {
            ch.samples_mv.clear();
        }
        record_scope_tick(&self.components, &mut self.scope);
        self.status = String::from("Scope trace cleared (1 live sample)");
    }

    /// Return all interactive `Switch` / `Clock` component IDs in order.
    pub fn input_ids(&self) -> Vec<u32> {
        self.components
            .iter()
            .filter(|c| matches!(c.kind, CompKind::Switch | CompKind::Clock))
            .map(|c| c.id)
            .collect()
    }

    pub fn set_switch_by_index(&mut self, idx: usize, on: bool) -> bool {
        let ids = self.input_ids();
        let Some(&id) = ids.get(idx) else {
            return false;
        };
        if let Some(c) = self.components.iter_mut().find(|c| c.id == id) {
            c.switch_on = on;
            true
        } else {
            false
        }
    }

    pub fn toggle_switch_by_id(&mut self, id: u32) -> bool {
        let Some(pos) = self.components.iter().position(|c| c.id == id) else {
            return false;
        };
        if !matches!(self.components[pos].kind, CompKind::Switch | CompKind::Clock) {
            return false;
        }
        self.push_undo();
        self.components[pos].switch_on = !self.components[pos].switch_on;
        let lbl = self.components[pos].label.clone();
        let val = if self.components[pos].switch_on { 1 } else { 0 };
        self.resimulate();
        self.tick_count = self.tick_count.saturating_add(1);
        record_scope_tick(&self.components, &mut self.scope);
        self.status = format!(
            "Toggled {} = {} -> {} | I={}",
            lbl,
            val,
            self.telemetry.hex_subtitle,
            fmt_ua(self.telemetry.total_current_ua)
        );
        true
    }

    pub fn toggle_quick_input(&mut self, idx: usize) {
        let ids = self.input_ids();
        if let Some(&id) = ids.get(idx) {
            self.toggle_switch_by_id(id);
        } else {
            // Fallback when fewer than 3 switches exist (e.g., Half Adder / DC Divider):
            // Quick button 3 steps the simulation clock / records a scope tick!
            self.step_clock();
        }
    }

    pub fn toggle_switch_by_label(&mut self, label: &str) -> bool {
        let target = label.trim();
        let id = self
            .components
            .iter()
            .find(|c| {
                matches!(c.kind, CompKind::Switch | CompKind::Clock)
                    && c.label.eq_ignore_ascii_case(target)
            })
            .map(|c| c.id);
        if let Some(id) = id {
            self.toggle_switch_by_id(id)
        } else {
            false
        }
    }

    pub fn selected_component(&self) -> Option<&Component> {
        let id = self.selected_comp?;
        self.components.iter().find(|c| c.id == id)
    }

    pub fn select_prev_comp(&mut self) {
        if self.components.is_empty() {
            self.selected_comp = None;
            return;
        }
        let next = match self.selected_comp.and_then(|id| self.components.iter().position(|c| c.id == id)) {
            Some(0) | None => self.components.len() - 1,
            Some(i) => i - 1,
        };
        self.selected_comp = Some(self.components[next].id);
        self.status = format!("Selected {} ({})", self.components[next].label, self.components[next].kind.full_name());
    }

    pub fn select_next_comp(&mut self) {
        if self.components.is_empty() {
            self.selected_comp = None;
            return;
        }
        let next = match self.selected_comp.and_then(|id| self.components.iter().position(|c| c.id == id)) {
            Some(i) => (i + 1) % self.components.len(),
            None => 0,
        };
        self.selected_comp = Some(self.components[next].id);
        self.status = format!("Selected {} ({})", self.components[next].label, self.components[next].kind.full_name());
    }

    pub fn toggle_selected_state(&mut self) {
        let Some(id) = self.selected_comp else {
            self.status = String::from("No component selected");
            return;
        };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else {
            return;
        };
        match self.components[idx].kind {
            CompKind::Switch | CompKind::Clock => {
                self.toggle_switch_by_id(id);
            }
            CompKind::Led => {
                self.push_undo();
                self.components[idx].led_color = self.components[idx].led_color.next();
                let lbl = self.components[idx].label.clone();
                let col = self.components[idx].led_color.name();
                self.status = format!("{} LED color -> {}", lbl, col);
            }
            CompKind::Resistor => {
                self.push_undo();
                self.components[idx].to_gnd = !self.components[idx].to_gnd;
                let lbl = self.components[idx].label.clone();
                let gnd = self.components[idx].to_gnd;
                self.resimulate();
                self.status = format!("{} GND tie -> {}", lbl, if gnd { "ON" } else { "OFF" });
            }
            _ => {
                self.rotate_selected();
            }
        }
    }

    pub fn adjust_selected_param(&mut self, dir: i32) {
        let Some(id) = self.selected_comp else {
            self.status = String::from("Select a Resistor or DC Source to adjust");
            return;
        };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else {
            return;
        };
        match self.components[idx].kind {
            CompKind::Resistor => {
                self.push_undo();
                let cur = self.components[idx].resistance_ohm;
                let step = if cur >= 2_000 {
                    500
                } else if cur >= 500 {
                    100
                } else {
                    50
                };
                let next = (cur + (dir as i64) * step).clamp(50, 100_000);
                self.components[idx].resistance_ohm = next;
                let lbl = self.components[idx].label.clone();
                self.resimulate();
                record_scope_tick(&self.components, &mut self.scope);
                self.status = format!(
                    "{} = {} | I={} P={}",
                    lbl,
                    fmt_ohm(next),
                    fmt_ua(self.components[idx].current_ua),
                    fmt_uw(self.components[idx].power_uw)
                );
            }
            CompKind::DcSource => {
                self.push_undo();
                let next = (self.components[idx].voltage_mv + (dir as i64) * 500).clamp(500, 15_000);
                self.components[idx].voltage_mv = next;
                let lbl = self.components[idx].label.clone();
                self.resimulate();
                record_scope_tick(&self.components, &mut self.scope);
                self.status = format!(
                    "{} = {} | {}",
                    lbl,
                    fmt_mv(next),
                    self.telemetry.hex_subtitle
                );
            }
            CompKind::Led => {
                self.push_undo();
                self.components[idx].led_color = self.components[idx].led_color.next();
                let lbl = self.components[idx].label.clone();
                let cn = self.components[idx].led_color.name();
                self.status = format!("{} color -> {}", lbl, cn);
            }
            CompKind::Switch | CompKind::Clock => {
                self.toggle_switch_by_id(id);
            }
            _ => {
                self.status = String::from("Tip: select Resistor (Ω) or DC Source (mV)");
            }
        }
    }

    pub fn set_selected_nominal(&mut self) {
        let Some(id) = self.selected_comp else { return; };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else { return; };
        match self.components[idx].kind {
            CompKind::Resistor => {
                self.push_undo();
                self.components[idx].resistance_ohm = 1_000;
                self.resimulate();
                self.status = format!("{} reset to 1kΩ", self.components[idx].label);
            }
            CompKind::DcSource => {
                self.push_undo();
                self.components[idx].voltage_mv = LOGIC_HIGH_MV;
                self.resimulate();
                self.status = format!("{} reset to 5.00V", self.components[idx].label);
            }
            CompKind::Switch | CompKind::Clock => {
                self.toggle_switch_by_id(id);
            }
            _ => {
                self.rotate_selected();
            }
        }
    }

    pub fn rotate_selected(&mut self) {
        let Some(id) = self.selected_comp else {
            self.status = String::from("No component selected to rotate");
            return;
        };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else { return; };
        self.push_undo();
        self.components[idx].rot = (self.components[idx].rot + 1) & 3;
        let deg = (self.components[idx].rot as i32) * 90;
        let lbl = self.components[idx].label.clone();
        self.status = format!("Rotated {} -> {} deg", lbl, deg);
    }

    pub fn delete_selected_comp(&mut self) {
        let Some(id) = self.selected_comp else {
            self.status = String::from("No component selected to delete");
            return;
        };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else { return; };
        self.push_undo();
        let lbl = self.components[idx].label.clone();
        self.components.remove(idx);
        self.wires.retain(|w| w.from_comp != id && w.to_comp != id);
        self.selected_comp = self.components.first().map(|c| c.id);
        self.selected_wire = self.wires.first().map(|w| w.id);
        self.pending_wire = None;
        self.resimulate();
        self.status = format!("Deleted component {lbl}");
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) {
        let Some(id) = self.selected_comp else { return; };
        let Some(idx) = self.components.iter().position(|c| c.id == id) else { return; };
        self.push_undo();
        self.components[idx].x = (self.components[idx].x + dx).clamp(36, CANVAS_W - 36);
        self.components[idx].y = (self.components[idx].y + dy).clamp(44, CANVAS_H - 32);
        let lbl = self.components[idx].label.clone();
        let (x, y) = (self.components[idx].x, self.components[idx].y);
        self.status = format!("Moved {} to ({}, {})", lbl, x, y);
    }

    /// Place a component of `kind` at snapped grid coordinates `(x, y)` and return its ID.
    pub fn place_component(&mut self, kind: CompKind, x: i32, y: i32) -> u32 {
        self.push_undo();
        let id = self.next_comp_id;
        self.next_comp_id += 1;
        let sx = snap_grid(x).clamp(48, CANVAS_W - 48);
        let sy = snap_grid(y).clamp(56, CANVAS_H - 40);
        let label = format!("{}{}", kind.ref_prefix(), id);
        let mut comp = Component::new(id, kind, &label, sx, sy);
        if kind == CompKind::Led {
            comp.led_color = if id % 2 == 0 { LedColor::Emerald } else { LedColor::Amber };
        } else if kind == CompKind::Resistor {
            comp.resistance_ohm = 200;
        }
        self.components.push(comp);
        self.selected_comp = Some(id);
        self.resimulate();
        self.status = format!("Placed {} ({}) at ({}, {})", label, kind.full_name(), sx, sy);
        id
    }

    /// Place the currently selected palette component at an open grid slot.
    pub fn place_part_quick(&mut self) -> u32 {
        let count = self.components.len() as i32;
        let x = 96 + ((count * 80) % 368);
        let y = 76 + (((count * 52) / 368) * 64 + (count % 3) * 48) % 240;
        self.place_component(self.place_kind, x, y)
    }

    /// Connect output pin `from_comp:from_pin` to input pin `to_comp:to_pin`.
    pub fn add_wire(&mut self, from_comp: u32, from_pin: usize, to_comp: u32, to_pin: usize) -> bool {
        if from_comp == to_comp {
            self.status = String::from("Cannot wire a component directly to itself");
            return false;
        }
        // Prevent duplicate wire onto same target pin
        if self.wires.iter().any(|w| w.from_comp == from_comp && w.from_pin == from_pin && w.to_comp == to_comp && w.to_pin == to_pin) {
            self.status = String::from("Wire already exists");
            return false;
        }
        self.push_undo();
        // Replace existing driver on the exact same input pin so signals stay clean
        self.wires.retain(|w| !(w.to_comp == to_comp && w.to_pin == to_pin));
        let wid = self.next_wire_id;
        self.next_wire_id += 1;
        self.wires.push(Wire::new(wid, from_comp, from_pin, to_comp, to_pin));
        self.selected_wire = Some(wid);
        self.resimulate();
        record_scope_tick(&self.components, &mut self.scope);
        self.status = format!("Connected wire W{wid} (#{from_comp}:P{from_pin} -> #{to_comp}:P{to_pin})");
        true
    }

    /// Auto-wire the selected component's output pin to the next component with a free input pin.
    pub fn wire_selected_to_next(&mut self) -> bool {
        let Some(from_id) = self.selected_comp else {
            self.status = String::from("Select a source component first");
            return false;
        };
        let Some(fc) = self.components.iter().find(|c| c.id == from_id) else {
            return false;
        };
        let Some(from_pin) = fc.kind.output_pin() else {
            self.status = String::from("Selected component has no output pin");
            return false;
        };
        let start = self.components.iter().position(|c| c.id == from_id).unwrap_or(0);
        for offset in 1..self.components.len() {
            let cand = &self.components[(start + offset) % self.components.len()];
            let in_cnt = cand.kind.input_pin_count();
            for pin in 0..in_cnt {
                let busy = self.wires.iter().any(|w| w.to_comp == cand.id && w.to_pin == pin);
                if !busy {
                    return self.add_wire(from_id, from_pin, cand.id, pin);
                }
            }
        }
        self.status = String::from("No free input pins found — use Wire mode to click pins");
        false
    }

    pub fn select_prev_wire(&mut self) {
        if self.wires.is_empty() {
            self.selected_wire = None;
            return;
        }
        let idx = match self.selected_wire.and_then(|id| self.wires.iter().position(|w| w.id == id)) {
            Some(0) | None => self.wires.len() - 1,
            Some(i) => i - 1,
        };
        self.selected_wire = Some(self.wires[idx].id);
        self.status = format!("Selected Wire W{} ({})", self.wires[idx].id, fmt_mv(self.wires[idx].voltage_mv));
    }

    pub fn select_next_wire(&mut self) {
        if self.wires.is_empty() {
            self.selected_wire = None;
            return;
        }
        let idx = match self.selected_wire.and_then(|id| self.wires.iter().position(|w| w.id == id)) {
            Some(i) => (i + 1) % self.wires.len(),
            None => 0,
        };
        self.selected_wire = Some(self.wires[idx].id);
        self.status = format!("Selected Wire W{} ({})", self.wires[idx].id, fmt_mv(self.wires[idx].voltage_mv));
    }

    pub fn delete_selected_wire(&mut self) {
        let Some(wid) = self.selected_wire else {
            self.status = String::from("No wire selected");
            return;
        };
        let Some(pos) = self.wires.iter().position(|w| w.id == wid) else { return; };
        self.push_undo();
        self.wires.remove(pos);
        self.selected_wire = self.wires.first().map(|w| w.id);
        self.resimulate();
        self.status = format!("Deleted Wire W{wid}");
    }

    // ========================================================================
    // Interactive Canvas Pointer Handling
    // ========================================================================

    pub fn begin_canvas_press(&mut self, cx: i32, cy: i32) {
        self.focus = FocusField::None;
        match self.tool {
            ToolMode::Place => {
                self.place_component(self.place_kind, cx, cy);
                self.tool = ToolMode::Select;
            }
            ToolMode::Wire => {
                if let Some((cid, pid, is_out)) = hit_pin(&self.components, cx, cy) {
                    if let Some(pending) = self.pending_wire {
                        if !is_out {
                            self.add_wire(pending.from_comp, pending.from_pin, cid, pid);
                            self.pending_wire = None;
                        } else {
                            self.pending_wire = Some(PendingWire { from_comp: cid, from_pin: pid });
                            self.status = format!("Wire start -> #{cid}:P{pid} (click an input pin)");
                        }
                    } else if is_out {
                        self.pending_wire = Some(PendingWire { from_comp: cid, from_pin: pid });
                        self.status = format!("Wire start -> #{cid}:P{pid} (click an input pin)");
                    } else {
                        self.status = String::from("Click an OUTPUT pin first to start a wire");
                    }
                } else if let Some(cid) = hit_component(&self.components, cx, cy) {
                    if let Some(pending) = self.pending_wire {
                        if let Some(tc) = self.components.iter().find(|c| c.id == cid) {
                            let in_cnt = tc.kind.input_pin_count();
                            let free_pin = (0..in_cnt)
                                .find(|&p| !self.wires.iter().any(|w| w.to_comp == cid && w.to_pin == p))
                                .unwrap_or(0);
                            if in_cnt > 0 {
                                self.add_wire(pending.from_comp, pending.from_pin, cid, free_pin);
                                self.pending_wire = None;
                            }
                        }
                    } else if let Some(fc) = self.components.iter().find(|c| c.id == cid) {
                        if let Some(op) = fc.kind.output_pin() {
                            self.pending_wire = Some(PendingWire { from_comp: cid, from_pin: op });
                            self.status = format!("Wire start -> {} (click target part)", fc.label);
                        }
                    }
                } else {
                    self.pending_wire = None;
                }
            }
            ToolMode::Select => {
                if let Some(cid) = hit_component(&self.components, cx, cy) {
                    self.selected_comp = Some(cid);
                    if let Some(c) = self.components.iter().find(|c| c.id == cid) {
                        let ox = cx - c.x;
                        let oy = cy - c.y;
                        let is_switch = matches!(c.kind, CompKind::Switch | CompKind::Clock);
                        self.drag = Some(DragState {
                            comp_id: cid,
                            offset_x: ox,
                            offset_y: oy,
                            moved: false,
                        });
                        if !is_switch {
                            self.status = format!("Selected {} ({})", c.label, c.kind.full_name());
                        }
                    }
                } else {
                    self.selected_comp = None;
                }
            }
        }
    }

    pub fn update_canvas_drag(&mut self, cx: i32, cy: i32) -> bool {
        let Some(mut d) = self.drag else {
            return false;
        };
        let Some(idx) = self.components.iter().position(|c| c.id == d.comp_id) else {
            self.drag = None;
            return false;
        };
        let nx = snap_grid(cx - d.offset_x).clamp(36, CANVAS_W - 36);
        let ny = snap_grid(cy - d.offset_y).clamp(44, CANVAS_H - 32);
        if nx != self.components[idx].x || ny != self.components[idx].y {
            if !d.moved {
                self.push_undo();
                d.moved = true;
                self.drag = Some(d);
            }
            self.components[idx].x = nx;
            self.components[idx].y = ny;
            return true;
        }
        false
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        if !d.moved {
            // Simple click on an Input Switch or Clock immediately flips 0 <-> 1!
            if let Some(c) = self.components.iter().find(|c| c.id == d.comp_id) {
                if matches!(c.kind, CompKind::Switch | CompKind::Clock) {
                    self.toggle_switch_by_id(d.comp_id);
                    return true;
                }
            }
        }
        true
    }

    // ========================================================================
    // Industry Exports & `.circuit.json` Persistence via `FsBackend`
    // ========================================================================

    pub fn export_spice_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let cir = render_spice(&self.title, &self.components, &self.wires, &self.telemetry);
        let bytes = cir.as_bytes();
        if let Err(e) = fs.write_file(DEFAULT_SPICE_PATH, bytes) {
            self.sem_log
                .log_error(now_ms(), 0, "export.cir", DEFAULT_SPICE_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported SPICE {} ({} B)", DEFAULT_SPICE_PATH, bytes.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.cir",
            DEFAULT_SPICE_PATH,
            &format!("{}B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_svg_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let svg = render_svg(
            &self.title,
            self.preset,
            self.show_grid,
            &self.components,
            &self.wires,
            &self.scope,
            &self.telemetry,
        );
        let bytes = svg.as_bytes();
        if let Err(e) = fs.write_file(DEFAULT_SVG_PATH, bytes) {
            self.sem_log
                .log_error(now_ms(), 0, "export.svg", DEFAULT_SVG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported SVG {} ({} B)", DEFAULT_SVG_PATH, bytes.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.svg",
            DEFAULT_SVG_PATH,
            &format!("{}B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_png_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let png = render_png(
            &self.title,
            self.preset,
            self.show_grid,
            &self.components,
            &self.wires,
            &self.scope,
            &self.telemetry,
        );
        if let Err(e) = fs.write_file(DEFAULT_PNG_PATH, &png) {
            self.sem_log
                .log_error(now_ms(), 0, "export.png", DEFAULT_PNG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported PNG {} ({} B)", DEFAULT_PNG_PATH, png.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            DEFAULT_PNG_PATH,
            &format!("{}B", png.len()),
        );
        Ok(png.len())
    }

    pub fn export_pdf_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let pdf = render_pdf(
            &self.title,
            self.preset,
            self.show_grid,
            &self.components,
            &self.wires,
            &self.scope,
            &self.telemetry,
        );
        if let Err(e) = fs.write_file(DEFAULT_PDF_PATH, &pdf) {
            self.sem_log
                .log_error(now_ms(), 0, "export.pdf", DEFAULT_PDF_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported Lab PDF {} ({} B)", DEFAULT_PDF_PATH, pdf.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            DEFAULT_PDF_PATH,
            &format!("{}B", pdf.len()),
        );
        Ok(pdf.len())
    }

    pub fn export_all_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let n1 = self.export_spice_to_fs(fs)?;
        let n2 = self.export_svg_to_fs(fs)?;
        let n3 = self.export_png_to_fs(fs)?;
        let n4 = self.export_pdf_to_fs(fs)?;
        let tot = n1 + n2 + n3 + n4;
        self.status = format!("Exported CIR+SVG+PNG+PDF ({} KB)", (tot + 512) / 1024);
        Ok(tot)
    }

    pub fn save_project_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let proj = ProjectData {
            preset: self.preset,
            title: self.title.clone(),
            show_grid: self.show_grid,
            show_probes: self.show_probes,
            components: self.components.clone(),
            wires: self.wires.clone(),
        };
        let json = serialize_project_json(&proj);
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "proj.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved {} ({} B)", path, json.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "proj.save",
            &path,
            &format!("{}B {} parts", json.len(), self.components.len()),
        );
        Ok(json.len())
    }

    pub fn load_project_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let raw = match fs.read_file(&path, 1024 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "proj.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                self.sem_log
                    .log_error(now_ms(), 0, "proj.load", &path, "Invalid UTF-8");
                return Err(String::from("Invalid UTF-8"));
            }
        };
        let proj = match parse_project_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "proj.load", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.preset = proj.preset;
        self.title = proj.title;
        self.show_grid = proj.show_grid;
        self.show_probes = proj.show_probes;
        self.components = proj.components;
        self.wires = proj.wires;
        self.next_comp_id = self.components.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.next_wire_id = self.wires.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        self.selected_comp = self.components.first().map(|c| c.id);
        self.selected_wire = self.wires.first().map(|w| w.id);
        self.pending_wire = None;
        self.drag = None;
        self.scope = default_scope_channels(self.preset, &self.components);
        self.resimulate();
        record_scope_tick(&self.components, &mut self.scope);
        self.status = format!(
            "Loaded {} ({} parts, {} wires)",
            path,
            self.components.len(),
            self.wires.len()
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "proj.load",
            &path,
            &format!("{} parts {} wires", self.components.len(), self.wires.len()),
        );
        Ok(())
    }
}
