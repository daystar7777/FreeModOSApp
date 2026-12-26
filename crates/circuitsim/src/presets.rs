//! CircuitSim — 4 Curated Interactive Electronic & Digital Logic Presets:
//! 1. `Half Adder (XOR + AND)` — preloaded default, settled at `A=1, B=1 -> SUM=0, CARRY=1` (`5.00V / 15.0mA`)
//! 2. `Full Adder (3-Input)` — `A, B, Cin -> Sum, Cout`
//! 3. `SR NAND Latch (Memory)` — cross-coupled sequential feedback memory
//! 4. `LED Resistor Divider (DC)` — exact integer Ohm's Law divider (`V_out = V_in * R2 / (R1 + R2)`)

use alloc::{string::String, vec, vec::Vec};

use crate::model::{
    CompKind, Component, LedColor, PresetKind, ScopeChannel, SimTelemetry, Wire, LOGIC_HIGH_MV,
};
use crate::sim::{default_scope_channels, record_scope_tick, solve_circuit};

pub struct BuiltPreset {
    pub title: String,
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    pub scope: Vec<ScopeChannel>,
    pub telemetry: SimTelemetry,
    pub next_comp_id: u32,
    pub next_wire_id: u32,
    pub selected_comp: Option<u32>,
    pub tick_count: u64,
}

pub fn build_preset(preset: PresetKind) -> BuiltPreset {
    match preset {
        PresetKind::HalfAdder => build_half_adder(),
        PresetKind::FullAdder => build_full_adder(),
        PresetKind::SrNandLatch => build_sr_nand_latch(),
        PresetKind::LedDivider => build_led_divider(),
    }
}

fn set_switch(comps: &mut [Component], id: u32, on: bool) {
    if let Some(c) = comps.iter_mut().find(|c| c.id == id) {
        c.switch_on = on;
    }
}

/// Preset 0 (Startup Default): Half Adder (XOR + AND) with 200Ω current-limiting
/// resistors and Amber SUM / Emerald CARRY LEDs, pre-settled at `A=1, B=1`.
fn build_half_adder() -> BuiltPreset {
    let mut sw_a = Component::new(1, CompKind::Switch, "A", 68, 120);
    sw_a.switch_on = true;

    let mut sw_b = Component::new(2, CompKind::Switch, "B", 68, 240);
    sw_b.switch_on = true;

    let u_xor = Component::new(3, CompKind::Xor, "XOR1", 216, 128);
    let u_and = Component::new(4, CompKind::And, "AND1", 216, 240);

    let mut r1 = Component::new(5, CompKind::Resistor, "R1", 344, 128);
    r1.resistance_ohm = 200;

    let mut r2 = Component::new(6, CompKind::Resistor, "R2", 344, 240);
    r2.resistance_ohm = 200;

    let mut led_sum = Component::new(7, CompKind::Led, "SUM", 456, 128);
    led_sum.led_color = LedColor::Amber;

    let mut led_carry = Component::new(8, CompKind::Led, "CARRY", 456, 240);
    led_carry.led_color = LedColor::Emerald;

    let mut comps = vec![sw_a, sw_b, u_xor, u_and, r1, r2, led_sum, led_carry];
    let mut wires = vec![
        Wire::new(1, 1, 0, 3, 0).with_elbow(132), // A -> XOR1.in0
        Wire::new(2, 1, 0, 4, 0).with_elbow(132), // A -> AND1.in0
        Wire::new(3, 2, 0, 3, 1).with_elbow(156), // B -> XOR1.in1
        Wire::new(4, 2, 0, 4, 1).with_elbow(156), // B -> AND1.in1
        Wire::new(5, 3, 2, 5, 0),                 // XOR1.out -> R1.in
        Wire::new(6, 5, 1, 7, 0),                 // R1.out -> SUM
        Wire::new(7, 4, 2, 6, 0),                 // AND1.out -> R2.in
        Wire::new(8, 6, 1, 8, 0),                 // R2.out -> CARRY
    ];

    let mut scope = default_scope_channels(PresetKind::HalfAdder, &comps);
    // Pre-seed 32 ticks walking through all 4 Half Adder combinations and settling on A=1, B=1.
    let seq = [
        (false, false),
        (true, false),
        (false, true),
        (true, true),
    ];
    for &(a, b) in &seq {
        set_switch(&mut comps, 1, a);
        set_switch(&mut comps, 2, b);
        solve_circuit(PresetKind::HalfAdder, &mut comps, &mut wires);
        for _ in 0..8 {
            record_scope_tick(&comps, &mut scope);
        }
    }

    // Final settled state: A=1, B=1 -> SUM=0 (Amber), CARRY=1 (Emerald, 5.00V / 15.0mA)
    set_switch(&mut comps, 1, true);
    set_switch(&mut comps, 2, true);
    let telemetry = solve_circuit(PresetKind::HalfAdder, &mut comps, &mut wires);

    BuiltPreset {
        title: String::from(PresetKind::HalfAdder.title()),
        components: comps,
        wires,
        scope,
        telemetry,
        next_comp_id: 9,
        next_wire_id: 9,
        selected_comp: Some(8), // Select CARRY LED so live 15.0mA / 5.00V readout is immediately highlighted
        tick_count: 32,
    }
}

/// Preset 1: Full Adder (3-Input: A, B, Cin -> SUM, COUT).
fn build_full_adder() -> BuiltPreset {
    let mut sw_a = Component::new(1, CompKind::Switch, "A", 52, 86);
    sw_a.switch_on = true;

    let mut sw_b = Component::new(2, CompKind::Switch, "B", 52, 174);
    sw_b.switch_on = true;

    let mut sw_c = Component::new(3, CompKind::Switch, "Cin", 52, 268);
    sw_c.switch_on = true;

    let u_xor1 = Component::new(4, CompKind::Xor, "XOR1", 172, 102);
    let u_and1 = Component::new(5, CompKind::And, "AND1", 172, 196);
    let u_xor2 = Component::new(6, CompKind::Xor, "XOR2", 312, 112);
    let u_and2 = Component::new(7, CompKind::And, "AND2", 312, 258);
    let u_or1 = Component::new(8, CompKind::Or, "OR1", 404, 224);

    let mut led_sum = Component::new(9, CompKind::Led, "SUM", 486, 112);
    led_sum.led_color = LedColor::Amber;

    let mut led_cout = Component::new(10, CompKind::Led, "COUT", 486, 224);
    led_cout.led_color = LedColor::Emerald;

    let mut comps = vec![
        sw_a, sw_b, sw_c, u_xor1, u_and1, u_xor2, u_and2, u_or1, led_sum, led_cout,
    ];
    let mut wires = vec![
        Wire::new(1, 1, 0, 4, 0).with_elbow(104),  // A -> XOR1.in0
        Wire::new(2, 1, 0, 5, 0).with_elbow(104),  // A -> AND1.in0
        Wire::new(3, 2, 0, 4, 1).with_elbow(122),  // B -> XOR1.in1
        Wire::new(4, 2, 0, 5, 1).with_elbow(122),  // B -> AND1.in1
        Wire::new(5, 4, 2, 6, 0).with_elbow(244),  // XOR1 -> XOR2.in0
        Wire::new(6, 4, 2, 7, 0).with_elbow(244),  // XOR1 -> AND2.in0
        Wire::new(7, 3, 0, 6, 1).with_elbow(262),  // Cin -> XOR2.in1
        Wire::new(8, 3, 0, 7, 1).with_elbow(262),  // Cin -> AND2.in1
        Wire::new(9, 5, 2, 8, 0).with_elbow(356),  // AND1 -> OR1.in0
        Wire::new(10, 7, 2, 8, 1).with_elbow(356), // AND2 -> OR1.in1
        Wire::new(11, 6, 2, 9, 0),                 // XOR2 -> SUM
        Wire::new(12, 8, 2, 10, 0),                // OR1 -> COUT
    ];

    let mut scope = default_scope_channels(PresetKind::FullAdder, &comps);
    let seq = [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ];
    for &(a, b, cin) in &seq {
        set_switch(&mut comps, 1, a);
        set_switch(&mut comps, 2, b);
        set_switch(&mut comps, 3, cin);
        solve_circuit(PresetKind::FullAdder, &mut comps, &mut wires);
        for _ in 0..5 {
            record_scope_tick(&comps, &mut scope);
        }
    }
    // Settle at A=1, B=1, Cin=1 -> SUM=1, COUT=1 (3)
    set_switch(&mut comps, 1, true);
    set_switch(&mut comps, 2, true);
    set_switch(&mut comps, 3, true);
    let telemetry = solve_circuit(PresetKind::FullAdder, &mut comps, &mut wires);
    for _ in 0..2 {
        record_scope_tick(&comps, &mut scope);
    }

    BuiltPreset {
        title: String::from(PresetKind::FullAdder.title()),
        components: comps,
        wires,
        scope,
        telemetry,
        next_comp_id: 11,
        next_wire_id: 13,
        selected_comp: Some(9),
        tick_count: 32,
    }
}

/// Preset 2: SR NAND Latch with active-high S/R inputs, NOT inverters, and real
/// cross-coupled NAND feedback state memory.
fn build_sr_nand_latch() -> BuiltPreset {
    let mut sw_s = Component::new(1, CompKind::Switch, "S", 56, 114);
    sw_s.switch_on = false;

    let mut sw_r = Component::new(2, CompKind::Switch, "R", 56, 250);
    sw_r.switch_on = false;

    let u_not1 = Component::new(3, CompKind::Not, "NOT1", 156, 114);
    let u_not2 = Component::new(4, CompKind::Not, "NOT2", 156, 250);
    let u_nand1 = Component::new(5, CompKind::Nand, "NAND1", 304, 124);
    let u_nand2 = Component::new(6, CompKind::Nand, "NAND2", 304, 240);

    let mut led_q = Component::new(7, CompKind::Led, "Q", 464, 124);
    led_q.led_color = LedColor::Emerald;

    let mut led_nq = Component::new(8, CompKind::Led, "!Q", 464, 240);
    led_nq.led_color = LedColor::Amber;

    let mut comps = vec![
        sw_s, sw_r, u_not1, u_not2, u_nand1, u_nand2, led_q, led_nq,
    ];
    let mut wires = vec![
        Wire::new(1, 1, 0, 3, 0),                   // S -> NOT1
        Wire::new(2, 2, 0, 4, 0),                   // R -> NOT2
        Wire::new(3, 3, 1, 5, 0).with_elbow(224),   // NOT1 -> NAND1.in0
        Wire::new(4, 4, 1, 6, 1).with_elbow(224),   // NOT2 -> NAND2.in1
        Wire::new(5, 5, 2, 6, 0).with_bus(368, 174), // NAND1.out (Q) -> NAND2.in0 (cross-coupled!)
        Wire::new(6, 6, 2, 5, 1).with_bus(382, 192), // NAND2.out (!Q) -> NAND1.in1 (cross-coupled!)
        Wire::new(7, 5, 2, 7, 0),                   // NAND1.out -> Q LED
        Wire::new(8, 6, 2, 8, 0),                   // NAND2.out -> !Q LED
    ];

    let mut scope = default_scope_channels(PresetKind::SrNandLatch, &comps);
    // Demonstrate SET -> HOLD(Q=1) -> RESET -> HOLD(Q=0) -> SET -> HOLD(Q=1)!
    let steps = [
        (true, false, 6),  // SET -> Q=1
        (false, false, 6), // HOLD -> Q stays 1!
        (false, true, 6),  // RESET -> Q=0
        (false, false, 6), // HOLD -> Q stays 0!
        (true, false, 4),  // SET -> Q=1
        (false, false, 4), // HOLD -> settled holding Q=1!
    ];
    for &(s, r, ticks) in &steps {
        set_switch(&mut comps, 1, s);
        set_switch(&mut comps, 2, r);
        solve_circuit(PresetKind::SrNandLatch, &mut comps, &mut wires);
        for _ in 0..ticks {
            record_scope_tick(&comps, &mut scope);
        }
    }
    let telemetry = solve_circuit(PresetKind::SrNandLatch, &mut comps, &mut wires);

    BuiltPreset {
        title: String::from(PresetKind::SrNandLatch.title()),
        components: comps,
        wires,
        scope,
        telemetry,
        next_comp_id: 9,
        next_wire_id: 9,
        selected_comp: Some(7),
        tick_count: 32,
    }
}

/// Preset 3: LED Resistor Divider (DC) computing exact integer Ohm's Law:
/// `V_in = 5000 mV`, `R1 = 1000 Ω`, `R2 = 1500 Ω (GND)` -> `V_out = 3000 mV (3.00 V)`,
/// `R3 = 100 Ω` -> `LED (Vf = 2000 mV)` -> `I_led = 10.0 mA`, `P(R1)=4.0mW, P(R2)=6.0mW, P(R3)=10.0mW`.
fn build_led_divider() -> BuiltPreset {
    let mut vcc = Component::new(1, CompKind::DcSource, "VCC", 72, 148);
    vcc.voltage_mv = LOGIC_HIGH_MV;

    let mut r1 = Component::new(2, CompKind::Resistor, "R1", 192, 148);
    r1.resistance_ohm = 1_000;

    let mut r2 = Component::new(3, CompKind::Resistor, "R2", 268, 236);
    r2.resistance_ohm = 1_500;
    r2.rot = 1; // vertical shunt resistor
    r2.to_gnd = true;

    let mut r3 = Component::new(4, CompKind::Resistor, "R3", 356, 148);
    r3.resistance_ohm = 100;

    let mut led = Component::new(5, CompKind::Led, "LED1", 468, 148);
    led.led_color = LedColor::Emerald;

    let mut comps = vec![vcc, r1, r2, r3, led];
    let mut wires = vec![
        Wire::new(1, 1, 0, 2, 0), // VCC -> R1.in
        Wire::new(2, 2, 1, 3, 0), // R1.out (V_out) -> R2.in (vertical shunt to GND)
        Wire::new(3, 2, 1, 4, 0), // R1.out (V_out) -> R3.in
        Wire::new(4, 4, 1, 5, 0), // R3.out -> LED1.in
    ];

    let mut scope = default_scope_channels(PresetKind::LedDivider, &comps);
    // Record a clean DC ramp-up from 0V -> 3V -> 5V settled in the scope buffer
    for &(mv, ticks) in &[(0i64, 6), (3_000, 8), (5_000, 18)] {
        comps[0].voltage_mv = mv;
        solve_circuit(PresetKind::LedDivider, &mut comps, &mut wires);
        for _ in 0..ticks {
            record_scope_tick(&comps, &mut scope);
        }
    }
    comps[0].voltage_mv = LOGIC_HIGH_MV;
    let telemetry = solve_circuit(PresetKind::LedDivider, &mut comps, &mut wires);

    BuiltPreset {
        title: String::from(PresetKind::LedDivider.title()),
        components: comps,
        wires,
        scope,
        telemetry,
        next_comp_id: 6,
        next_wire_id: 5,
        selected_comp: Some(2), // Select R1 so user can tweak resistance immediately!
        tick_count: 32,
    }
}
