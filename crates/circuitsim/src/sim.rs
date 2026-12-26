//! CircuitSim — Pure-integer (`i64`, zero float!) hybrid digital + DC Ohm's Law
//! electronic circuit simulation engine.
//!
//! Features:
//! - Synchronous multi-pass relaxation (`<= 16` passes) supporting arbitrary
//!   combinational logic AND cross-coupled sequential feedback latches (SR NAND Latch).
//! - Exact integer Ohm's Law solver for voltage dividers (`V_out = V_in * R2 / (R1 + R2)`),
//!   LED forward voltage drop (`Vf = 2000 mV`), branch currents (`uA`), and resistor/LED
//!   power dissipation (`uW` / `mW`).
//! - Live 7-Segment Hex readout calculation and 4-channel 32-tick scope sampling.

use alloc::{format, vec, vec::Vec};

use crate::model::{
    CompKind, Component, DividerTelemetry, PresetKind, ScopeChannel, SimTelemetry, Wire,
    LED_INTERNAL_OHM, LED_LIT_MIN_UA, LED_VF_MV, LOGIC_HIGH_MV, LOGIC_THRESH_MV,
};

const MAX_RELAX_PASSES: usize = 16;

fn find_idx(comps: &[Component], id: u32) -> Option<usize> {
    comps.iter().position(|c| c.id == id)
}

/// Evaluate one logic gate given input pin voltages (`mV`).
fn eval_logic_gate(kind: CompKind, in0_mv: i64, in1_mv: i64) -> bool {
    let a = in0_mv >= LOGIC_THRESH_MV;
    let b = in1_mv >= LOGIC_THRESH_MV;
    match kind {
        CompKind::And => a && b,
        CompKind::Or => a || b,
        CompKind::Xor => a ^ b,
        CompKind::Not => !a,
        CompKind::Nand => !(a && b),
        _ => false,
    }
}

/// Run the pure-integer hybrid circuit solver to steady state and return global telemetry.
pub fn solve_circuit(
    preset: PresetKind,
    comps: &mut [Component],
    wires: &mut [Wire],
) -> SimTelemetry {
    let n = comps.len();

    // Seed initial output voltages from previous settled state so feedback latches
    // retain memory across HOLD transitions!
    let mut out_mv: Vec<i64> = vec![0; n];
    for (i, c) in comps.iter().enumerate() {
        out_mv[i] = match c.kind {
            CompKind::Switch | CompKind::Clock => {
                if c.switch_on { LOGIC_HIGH_MV } else { 0 }
            }
            CompKind::DcSource => c.voltage_mv.max(0),
            CompKind::And | CompKind::Or | CompKind::Xor | CompKind::Not | CompKind::Nand => {
                if c.logic_out { LOGIC_HIGH_MV } else { 0 }
            }
            CompKind::Resistor => c.pin_mv[1],
            CompKind::Led => 0,
        };
    }

    // Track which resistors are shunt-to-GND members of a voltage divider pair.
    let mut divider_shunt: Vec<Option<usize>> = vec![None; n];
    for (i, c) in comps.iter().enumerate() {
        if c.kind == CompKind::Resistor && !c.to_gnd {
            for w in wires.iter() {
                if w.from_comp == c.id && w.from_pin == 1 {
                    if let Some(ti) = find_idx(comps, w.to_comp) {
                        if comps[ti].kind == CompKind::Resistor && comps[ti].to_gnd {
                            divider_shunt[i] = Some(ti);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Track whether a resistor directly drives an LED (`R -> LED`).
    let mut resistor_led: Vec<Option<usize>> = vec![None; n];
    for (i, c) in comps.iter().enumerate() {
        if c.kind == CompKind::Resistor && !c.to_gnd {
            for w in wires.iter() {
                if w.from_comp == c.id && w.from_pin == 1 {
                    if let Some(ti) = find_idx(comps, w.to_comp) {
                        if comps[ti].kind == CompKind::Led {
                            resistor_led[i] = Some(ti);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Multi-pass synchronous relaxation for logic + cascaded resistor stages.
    let mut passes_used: u32 = 0;
    for pass in 0..MAX_RELAX_PASSES {
        passes_used = (pass + 1) as u32;
        let mut next_out = out_mv.clone();
        let mut changed = false;

        // Propagate current `out_mv` onto input pins.
        let mut in_pins: Vec<[i64; 2]> = vec![[0, 0]; n];
        let mut in_has_driver: Vec<[bool; 2]> = vec![[false, false]; n];
        for w in wires.iter() {
            if let (Some(fi), Some(ti)) = (find_idx(comps, w.from_comp), find_idx(comps, w.to_comp))
            {
                let v = out_mv[fi];
                if w.to_pin < 2 {
                    if !in_has_driver[ti][w.to_pin] || v > in_pins[ti][w.to_pin] {
                        in_pins[ti][w.to_pin] = v;
                        in_has_driver[ti][w.to_pin] = true;
                    }
                }
            }
        }

        for i in 0..n {
            let new_v = match comps[i].kind {
                CompKind::Switch | CompKind::Clock => {
                    if comps[i].switch_on { LOGIC_HIGH_MV } else { 0 }
                }
                CompKind::DcSource => comps[i].voltage_mv.max(0),
                CompKind::And | CompKind::Or | CompKind::Xor | CompKind::Not | CompKind::Nand => {
                    let hi = eval_logic_gate(comps[i].kind, in_pins[i][0], in_pins[i][1]);
                    if hi { LOGIC_HIGH_MV } else { 0 }
                }
                CompKind::Resistor => {
                    let vin = in_pins[i][0];
                    if let Some(r2_idx) = divider_shunt[i] {
                        let r1 = comps[i].resistance_ohm.max(1);
                        let r2 = comps[r2_idx].resistance_ohm.max(1);
                        (vin * r2) / (r1 + r2)
                    } else if comps[i].to_gnd {
                        0
                    } else if resistor_led[i].is_some() {
                        if vin > LED_VF_MV { LED_VF_MV } else { vin }
                    } else {
                        vin
                    }
                }
                CompKind::Led => 0,
            };
            if new_v != next_out[i] {
                next_out[i] = new_v;
                changed = true;
            }
        }

        out_mv = next_out;
        if !changed && pass >= 1 {
            break;
        }
    }

    // Final pin voltage collection using settled `out_mv`.
    let mut final_in: Vec<[i64; 2]> = vec![[0, 0]; n];
    let mut led_driven_by_resistor: Vec<Option<usize>> = vec![None; n];
    for w in wires.iter() {
        if let (Some(fi), Some(ti)) = (find_idx(comps, w.from_comp), find_idx(comps, w.to_comp)) {
            let v = out_mv[fi];
            if w.to_pin < 2 && v > final_in[ti][w.to_pin] {
                final_in[ti][w.to_pin] = v;
            }
            if comps[fi].kind == CompKind::Resistor && comps[ti].kind == CompKind::Led {
                led_driven_by_resistor[ti] = Some(fi);
            }
        }
    }

    // Clear electrical metrics before computing exact currents and powers.
    for c in comps.iter_mut() {
        c.pin_mv = [0, 0, 0];
        c.current_ua = 0;
        c.drop_mv = 0;
        c.power_uw = 0;
        c.led_lit = false;
    }

    // Populate settled voltages & logic states.
    for i in 0..n {
        match comps[i].kind {
            CompKind::Switch | CompKind::Clock | CompKind::DcSource => {
                comps[i].pin_mv[0] = out_mv[i];
                comps[i].logic_out = out_mv[i] >= LOGIC_THRESH_MV;
            }
            CompKind::And | CompKind::Or | CompKind::Xor | CompKind::Nand => {
                comps[i].pin_mv[0] = final_in[i][0];
                comps[i].pin_mv[1] = final_in[i][1];
                comps[i].pin_mv[2] = out_mv[i];
                comps[i].logic_out = out_mv[i] >= LOGIC_THRESH_MV;
            }
            CompKind::Not => {
                comps[i].pin_mv[0] = final_in[i][0];
                comps[i].pin_mv[1] = out_mv[i];
                comps[i].logic_out = out_mv[i] >= LOGIC_THRESH_MV;
            }
            CompKind::Resistor => {
                comps[i].pin_mv[0] = final_in[i][0];
                comps[i].pin_mv[1] = out_mv[i];
                comps[i].logic_out = out_mv[i] >= LOGIC_THRESH_MV;
            }
            CompKind::Led => {
                comps[i].pin_mv[0] = final_in[i][0];
            }
        }
    }

    // Solve exact Ohm's Law currents (`uA`) and powers (`uW`) across resistors and LEDs.
    let mut solved_shunt: Vec<bool> = vec![false; n];
    let mut divider_info: Option<DividerTelemetry> = None;

    // Pass A: Voltage dividers (`R1 -> R2(GND)`)
    for i in 0..n {
        if let Some(r2_idx) = divider_shunt[i] {
            let vin = comps[i].pin_mv[0];
            let r1 = comps[i].resistance_ohm.max(1);
            let r2 = comps[r2_idx].resistance_ohm.max(1);
            let r_sum = r1 + r2;
            let vout = (vin * r2) / r_sum;
            let i_div_ua = (vin * 1_000) / r_sum;
            let drop_r1 = (vin - vout).max(0);
            let p_r1_uw = (drop_r1 * i_div_ua) / 1_000;
            let p_r2_uw = (vout * i_div_ua) / 1_000;

            comps[i].pin_mv[1] = vout;
            comps[i].drop_mv = drop_r1;
            comps[i].current_ua = i_div_ua;
            comps[i].power_uw = p_r1_uw;

            comps[r2_idx].pin_mv[0] = vout;
            comps[r2_idx].pin_mv[1] = 0;
            comps[r2_idx].drop_mv = vout;
            comps[r2_idx].current_ua = i_div_ua;
            comps[r2_idx].power_uw = p_r2_uw;
            solved_shunt[r2_idx] = true;

            divider_info = Some(DividerTelemetry {
                vin_mv: vin,
                r1_ohm: r1,
                r2_ohm: r2,
                r3_ohm: 0,
                vout_mv: vout,
                i_div_ua,
                i_led_ua: 0,
                p_r1_uw,
                p_r2_uw,
                p_r3_uw: 0,
                led_lit: false,
            });
        }
    }

    // Pass B: Series LED limiting resistors (`R -> LED`) and standalone shunt resistors
    for i in 0..n {
        if comps[i].kind != CompKind::Resistor || divider_shunt[i].is_some() || solved_shunt[i] {
            continue;
        }
        let vin = comps[i].pin_mv[0];
        let r = comps[i].resistance_ohm.max(1);
        if let Some(led_idx) = resistor_led[i] {
            if vin > LED_VF_MV {
                let drop = vin - LED_VF_MV;
                let i_ua = (drop * 1_000) / r;
                let p_r_uw = (drop * i_ua) / 1_000;
                let p_led_uw = (LED_VF_MV * i_ua) / 1_000;
                let lit = i_ua >= LED_LIT_MIN_UA;

                comps[i].pin_mv[1] = LED_VF_MV;
                comps[i].drop_mv = drop;
                comps[i].current_ua = i_ua;
                comps[i].power_uw = p_r_uw;

                comps[led_idx].pin_mv[0] = LED_VF_MV;
                comps[led_idx].drop_mv = LED_VF_MV;
                comps[led_idx].current_ua = i_ua;
                comps[led_idx].power_uw = p_led_uw;
                comps[led_idx].led_lit = lit;
                comps[led_idx].logic_out = lit;

                if let Some(ref mut div) = divider_info {
                    div.r3_ohm = r;
                    div.i_led_ua = i_ua;
                    div.p_r3_uw = p_r_uw;
                    div.led_lit = lit;
                }
            } else {
                comps[i].pin_mv[1] = vin;
                comps[i].drop_mv = 0;
                comps[i].current_ua = 0;
                comps[i].power_uw = 0;

                comps[led_idx].pin_mv[0] = vin;
                comps[led_idx].drop_mv = vin;
                comps[led_idx].current_ua = 0;
                comps[led_idx].power_uw = 0;
                comps[led_idx].led_lit = false;
                comps[led_idx].logic_out = false;

                if let Some(ref mut div) = divider_info {
                    div.r3_ohm = r;
                    div.i_led_ua = 0;
                    div.p_r3_uw = 0;
                    div.led_lit = false;
                }
            }
        } else if comps[i].to_gnd {
            let i_ua = (vin * 1_000) / r;
            let p_uw = (vin * i_ua) / 1_000;
            comps[i].pin_mv[1] = 0;
            comps[i].drop_mv = vin;
            comps[i].current_ua = i_ua;
            comps[i].power_uw = p_uw;
        }
    }

    // Pass C: LEDs driven directly (without an explicit series resistor -> internal 200 Ω protection)
    for i in 0..n {
        if comps[i].kind != CompKind::Led || led_driven_by_resistor[i].is_some() {
            continue;
        }
        let vin = comps[i].pin_mv[0];
        if vin > LED_VF_MV {
            let i_ua = ((vin - LED_VF_MV) * 1_000) / LED_INTERNAL_OHM;
            let lit = i_ua >= LED_LIT_MIN_UA;
            comps[i].drop_mv = LED_VF_MV;
            comps[i].current_ua = i_ua;
            comps[i].power_uw = (LED_VF_MV * i_ua) / 1_000;
            comps[i].led_lit = lit;
            comps[i].logic_out = lit;
        } else {
            comps[i].drop_mv = vin;
            comps[i].current_ua = 0;
            comps[i].power_uw = 0;
            comps[i].led_lit = false;
            comps[i].logic_out = false;
        }
    }

    // Update live wire voltages and branch currents for rendering & telemetry.
    for w in wires.iter_mut() {
        let Some(fi) = find_idx(comps, w.from_comp) else {
            w.voltage_mv = 0;
            w.current_ua = 0;
            continue;
        };
        let Some(ti) = find_idx(comps, w.to_comp) else {
            w.voltage_mv = comps[fi].pin_mv[w.from_pin.min(2)];
            w.current_ua = 0;
            continue;
        };
        w.voltage_mv = comps[fi].pin_mv[w.from_pin.min(2)];
        // Branch current flows on wires feeding resistive/LED loads.
        w.current_ua = match comps[ti].kind {
            CompKind::Resistor | CompKind::Led => comps[ti].current_ua,
            _ => 0,
        };
    }

    // Aggregate global rail voltage, current, and power.
    let mut vcc_mv = LOGIC_HIGH_MV;
    for c in comps.iter() {
        if c.kind == CompKind::DcSource {
            vcc_mv = c.voltage_mv;
            break;
        }
    }

    let mut total_current_ua: i64 = 0;
    let mut total_power_uw: i64 = 0;
    for (i, c) in comps.iter().enumerate() {
        match c.kind {
            CompKind::Resistor => {
                total_power_uw += c.power_uw;
                // Count branch current once per series path (avoid double-counting R1+R2 or R+LED).
                if divider_shunt[i].is_some() || (c.to_gnd && !solved_shunt[i]) {
                    total_current_ua += c.current_ua;
                }
            }
            CompKind::Led => {
                total_power_uw += c.power_uw;
                total_current_ua += c.current_ua;
            }
            _ => {}
        }
    }

    // Compute 7-Segment Hex Display value (`0..=F`) & subtitle from circuit outputs.
    let (hex_value, hex_subtitle) = compute_hex_readout(preset, comps, &divider_info);

    SimTelemetry {
        vcc_mv,
        total_current_ua,
        total_power_uw,
        hex_value,
        hex_subtitle,
        divider: divider_info,
        settle_passes: passes_used,
    }
}

fn compute_hex_readout(
    preset: PresetKind,
    comps: &[Component],
    divider: &Option<DividerTelemetry>,
) -> (u8, alloc::string::String) {
    if let Some(div) = divider {
        let volts_int = ((div.vout_mv + 500) / 1000).clamp(0, 15) as u8;
        let sub = format!("Vout={} LED:{}", crate::model::fmt_mv(div.vout_mv), if div.led_lit { "ON" } else { "OFF" });
        return (volts_int, sub);
    }

    let leds: Vec<&Component> = comps.iter().filter(|c| c.kind == CompKind::Led).collect();
    match preset {
        PresetKind::HalfAdder | PresetKind::FullAdder if leds.len() >= 2 => {
            let sum = if leds[0].led_lit { 1u8 } else { 0u8 };
            let carry = if leds[1].led_lit { 1u8 } else { 0u8 };
            let val = (carry << 1) | sum;
            (val, format!("C={} S={} (0b{:02b})", carry, sum, val))
        }
        PresetKind::SrNandLatch if !leds.is_empty() => {
            let q = if leds[0].led_lit { 1u8 } else { 0u8 };
            let nq = if leds.len() >= 2 && leds[1].led_lit { 1u8 } else { 0u8 };
            (q, format!("Q={} !Q={} ({})", q, nq, if q == 1 && nq == 0 { "SET" } else if q == 0 && nq == 1 { "RST" } else { "INV" }))
        }
        _ => {
            let mut val = 0u8;
            for (bit, led) in leds.iter().take(4).enumerate() {
                if led.led_lit {
                    val |= 1 << bit;
                }
            }
            (val, format!("LEDs=0x{:X} ({:04b})", val, val))
        }
    }
}

/// Record one tick sample across all 4 scope channels from the currently settled components.
pub fn record_scope_tick(comps: &[Component], channels: &mut [ScopeChannel]) {
    for ch in channels.iter_mut() {
        let mv = comps
            .iter()
            .find(|c| c.id == ch.comp_id)
            .map(|c| match c.kind {
                CompKind::Led => {
                    if c.led_lit { LOGIC_HIGH_MV } else { 0 }
                }
                CompKind::Resistor => c.pin_mv[1],
                _ => c.output_mv(),
            })
            .unwrap_or(0);
        ch.push_sample(mv);
    }
}

/// Build the 4 default scope probe channels for a preset/component list.
pub fn default_scope_channels(preset: PresetKind, comps: &[Component]) -> Vec<ScopeChannel> {
    const COLORS: [u32; 4] = [0x38_BD_F8, 0xA7_8B_FA, 0xFB_BF_24, 0x34_D3_99];
    let mut out = Vec::with_capacity(4);
    match preset {
        PresetKind::HalfAdder => {
            let picks = [("A", 1u32), ("B", 2u32), ("SUM", 7u32), ("CRY", 8u32)];
            for (i, (name, id)) in picks.iter().enumerate() {
                let cid = comps.iter().find(|c| c.id == *id).map(|c| c.id).unwrap_or(0);
                out.push(ScopeChannel::new(name, cid, COLORS[i]));
            }
        }
        PresetKind::FullAdder => {
            let picks = [("A", 1u32), ("Cin", 3u32), ("SUM", 9u32), ("Co", 10u32)];
            for (i, (name, id)) in picks.iter().enumerate() {
                let cid = comps.iter().find(|c| c.id == *id).map(|c| c.id).unwrap_or(0);
                out.push(ScopeChannel::new(name, cid, COLORS[i]));
            }
        }
        PresetKind::SrNandLatch => {
            let picks = [("S", 1u32), ("R", 2u32), ("Q", 7u32), ("!Q", 8u32)];
            for (i, (name, id)) in picks.iter().enumerate() {
                let cid = comps.iter().find(|c| c.id == *id).map(|c| c.id).unwrap_or(0);
                out.push(ScopeChannel::new(name, cid, COLORS[i]));
            }
        }
        PresetKind::LedDivider => {
            let picks = [("Vin", 1u32), ("Vout", 2u32), ("R3", 4u32), ("LED", 5u32)];
            for (i, (name, id)) in picks.iter().enumerate() {
                let cid = comps.iter().find(|c| c.id == *id).map(|c| c.id).unwrap_or(0);
                out.push(ScopeChannel::new(name, cid, COLORS[i]));
            }
        }
    }
    // Fallback for custom circuits if IDs don't match
    if out.iter().all(|c| c.comp_id == 0) {
        out.clear();
        for i in 0..4 {
            let (name, cid) = comps
                .get(i)
                .map(|c| (c.label.as_str(), c.id))
                .unwrap_or(("CH", 0));
            out.push(ScopeChannel::new(name, cid, COLORS[i]));
        }
    }
    out
}
