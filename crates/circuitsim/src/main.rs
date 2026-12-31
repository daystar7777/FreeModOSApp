//! CircuitSim — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! interactive electronic circuit & digital logic simulator (Falstad / KiCad / Logisim style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod presets;
mod semantic;
mod sim;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::{format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::engine::{
        CircuitDocument, DEFAULT_PDF_PATH, DEFAULT_PNG_PATH, DEFAULT_PROJECT_PATH,
        DEFAULT_SPICE_PATH, DEFAULT_SVG_PATH,
    };
    use crate::layout::{hit_ui, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        fmt_mv, fmt_ohm, fmt_ua, fmt_uw, seven_seg_mask, CompKind, LedColor, PresetKind, ToolMode,
        SCOPE_HISTORY_LEN,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_ADD_PART_QUICK, NID_APP_CTL, NID_CANVAS, NID_DELETE_COMP, NID_EXPORT_ALL,
        NID_EXPORT_CIR, NID_EXPORT_PDF, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_LOAD_PROJ,
        NID_PARAM_INC, NID_PARAM_NOMINAL, NID_PART_BASE, NID_PATH_INPUT, NID_PRESET_BASE,
        NID_QUICK_INPUT_BASE, NID_REDO, NID_ROTATE_COMP, NID_RUN_PAUSE, NID_SAVE_PROJ,
        NID_SCOPE_CYCLE, NID_SCOPE_TICK, NID_SCOPE_WAVE, NID_STEP_CLOCK, NID_UNDO, NID_WIRE_MODE,
        NID_WIRE_NEXT,
    };

    #[test]
    fn startup_opens_paused_on_settled_half_adder_a1_b1() {
        let doc = CircuitDocument::new();
        assert!(!doc.running, "must open PAUSED for <5ms startup");
        assert_eq!(doc.preset, PresetKind::HalfAdder);
        assert_eq!(doc.components.len(), 8);
        assert_eq!(doc.wires.len(), 8);
        assert_eq!(doc.scope.len(), 4);
        for ch in &doc.scope {
            assert_eq!(ch.samples_mv.len(), SCOPE_HISTORY_LEN);
        }

        // Verify A=1, B=1 -> SUM=0 (Amber), CARRY=1 (Emerald), V=5.00V, I=15.0mA
        let sw_a = doc.components.iter().find(|c| c.label == "A").unwrap();
        let sw_b = doc.components.iter().find(|c| c.label == "B").unwrap();
        let led_sum = doc.components.iter().find(|c| c.label == "SUM").unwrap();
        let led_carry = doc.components.iter().find(|c| c.label == "CARRY").unwrap();

        assert!(sw_a.switch_on && sw_b.switch_on);
        assert_eq!(led_sum.led_color, LedColor::Amber);
        assert_eq!(led_carry.led_color, LedColor::Emerald);
        assert!(!led_sum.led_lit);
        assert!(led_carry.led_lit);
        assert_eq!(led_carry.current_ua, 15_000, "exact 15.0mA LED current");
        assert_eq!(doc.telemetry.vcc_mv, 5_000);
        assert_eq!(doc.telemetry.total_current_ua, 15_000);
        assert_eq!(doc.telemetry.hex_value, 2); // 1 + 1 = 2 (0b10)
    }

    #[test]
    fn half_adder_exhaustive_4_combinations_truth_table() {
        let mut doc = CircuitDocument::new();
        for a in [false, true] {
            for b in [false, true] {
                doc.set_switch_by_index(0, a);
                doc.set_switch_by_index(1, b);
                doc.resimulate();

                let expected_sum = a ^ b;
                let expected_carry = a && b;
                let led_sum = doc.components.iter().find(|c| c.label == "SUM").unwrap();
                let led_carry = doc.components.iter().find(|c| c.label == "CARRY").unwrap();

                assert_eq!(led_sum.led_lit, expected_sum, "Half Adder SUM mismatch for A={a} B={b}");
                assert_eq!(led_carry.led_lit, expected_carry, "Half Adder CARRY mismatch for A={a} B={b}");
                let expected_hex = (expected_carry as u8) * 2 + (expected_sum as u8);
                assert_eq!(doc.telemetry.hex_value, expected_hex);
            }
        }
    }

    #[test]
    fn full_adder_exhaustive_8_combinations_truth_table() {
        let mut doc = CircuitDocument::new();
        doc.load_preset(PresetKind::FullAdder);
        assert_eq!(doc.preset, PresetKind::FullAdder);

        for a in [false, true] {
            for b in [false, true] {
                for cin in [false, true] {
                    doc.set_switch_by_index(0, a);
                    doc.set_switch_by_index(1, b);
                    doc.set_switch_by_index(2, cin);
                    doc.resimulate();

                    let total = (a as u8) + (b as u8) + (cin as u8);
                    let expected_sum = (total & 1) == 1;
                    let expected_cout = (total >> 1) == 1;

                    let led_sum = doc.components.iter().find(|c| c.label == "SUM").unwrap();
                    let led_cout = doc.components.iter().find(|c| c.label == "COUT").unwrap();

                    assert_eq!(
                        led_sum.led_lit, expected_sum,
                        "Full Adder SUM mismatch for A={a} B={b} Cin={cin}"
                    );
                    assert_eq!(
                        led_cout.led_lit, expected_cout,
                        "Full Adder COUT mismatch for A={a} B={b} Cin={cin}"
                    );
                    assert_eq!(doc.telemetry.hex_value, total);
                }
            }
        }
    }

    #[test]
    fn sr_nand_latch_real_sequential_set_hold_reset_memory() {
        let mut doc = CircuitDocument::new();
        doc.load_preset(PresetKind::SrNandLatch);

        let q_val = |d: &CircuitDocument| d.components.iter().find(|c| c.label == "Q").unwrap().led_lit;
        let nq_val = |d: &CircuitDocument| d.components.iter().find(|c| c.label == "!Q").unwrap().led_lit;

        // 1. SET: S=1, R=0 -> Q=1, !Q=0
        doc.set_switch_by_index(0, true);
        doc.set_switch_by_index(1, false);
        doc.resimulate();
        assert!(q_val(&doc) && !nq_val(&doc), "SET must drive Q=1, !Q=0");

        // 2. HOLD after SET: S=0, R=0 -> MUST retain Q=1, !Q=0!
        doc.set_switch_by_index(0, false);
        doc.set_switch_by_index(1, false);
        doc.resimulate();
        assert!(q_val(&doc) && !nq_val(&doc), "HOLD after SET must remember Q=1, !Q=0");

        // 3. RESET: S=0, R=1 -> Q=0, !Q=1
        doc.set_switch_by_index(0, false);
        doc.set_switch_by_index(1, true);
        doc.resimulate();
        assert!(!q_val(&doc) && nq_val(&doc), "RESET must drive Q=0, !Q=1");

        // 4. HOLD after RESET: S=0, R=0 -> MUST retain Q=0, !Q=1!
        doc.set_switch_by_index(0, false);
        doc.set_switch_by_index(1, false);
        doc.resimulate();
        assert!(!q_val(&doc) && nq_val(&doc), "HOLD after RESET must remember Q=0, !Q=1");
    }

    #[test]
    fn ohms_law_led_resistor_divider_exact_mv_ua_mw() {
        let mut doc = CircuitDocument::new();
        doc.load_preset(PresetKind::LedDivider);

        // Default: Vin=5000mV, R1=1000Ω, R2=1500Ω, R3=100Ω, LED Vf=2000mV
        // Exact integer expectations:
        //   Vout = 5000 * 1500 / (1000 + 1500) = 3000 mV (3.00V)
        //   I_div = 5000 * 1000 / 2500 = 2000 uA (2.0mA)
        //   P(R1) = (5000 - 3000) * 2000 / 1000 = 4000 uW (4.0mW)
        //   P(R2) = 3000 * 2000 / 1000 = 6000 uW (6.0mW)
        //   I_led = (3000 - 2000) * 1000 / 100 = 10000 uA (10.0mA)
        //   P(R3) = 1000 * 10000 / 1000 = 10000 uW (10.0mW)
        let div = doc.telemetry.divider.expect("divider telemetry present");
        assert_eq!(div.vin_mv, 5_000);
        assert_eq!(div.r1_ohm, 1_000);
        assert_eq!(div.r2_ohm, 1_500);
        assert_eq!(div.vout_mv, 3_000);
        assert_eq!(div.i_div_ua, 2_000);
        assert_eq!(div.p_r1_uw, 4_000);
        assert_eq!(div.p_r2_uw, 6_000);
        assert_eq!(div.i_led_ua, 10_000);
        assert_eq!(div.p_r3_uw, 10_000);
        assert!(div.led_lit);

        // Raise R1 to 3000Ω -> Vout = 5000 * 1500 / 4500 = 1666mV < 2000mV -> LED turns OFF!
        doc.components.iter_mut().find(|c| c.label == "R1").unwrap().resistance_ohm = 3_000;
        doc.resimulate();
        let div2 = doc.telemetry.divider.unwrap();
        assert_eq!(div2.vout_mv, 1_666);
        assert_eq!(div2.i_led_ua, 0);
        assert!(!div2.led_lit);

        // Raise Vin to 9000mV with R1=3000, R2=1500 -> Vout = 3000mV -> LED lights again at 10.0mA!
        doc.components.iter_mut().find(|c| c.label == "VCC").unwrap().voltage_mv = 9_000;
        doc.resimulate();
        let div3 = doc.telemetry.divider.unwrap();
        assert_eq!(div3.vout_mv, 3_000);
        assert_eq!(div3.i_led_ua, 10_000);
        assert!(div3.led_lit);
    }

    #[test]
    fn scope_32_tick_recording_clock_pulse_and_ring_bound() {
        let mut doc = CircuitDocument::new();
        doc.new_blank_circuit();
        let clk_id = doc.place_component(CompKind::Clock, 96, 144);
        let inv_id = doc.place_component(CompKind::Not, 224, 144);
        let led_id = doc.place_component(CompKind::Led, 352, 144);
        assert!(doc.add_wire(clk_id, 0, inv_id, 0));
        assert!(doc.add_wire(inv_id, 1, led_id, 0));

        // Assign scope probes to Clock and LED
        doc.scope[0].comp_id = clk_id;
        doc.scope[1].comp_id = led_id;
        doc.clear_scope();

        // Step 40 ticks -> buffer caps at exact 32 ticks with alternating complementary square waves
        for _ in 0..40 {
            doc.step_clock();
        }
        assert_eq!(doc.scope[0].samples_mv.len(), SCOPE_HISTORY_LEN);
        assert_eq!(doc.scope[1].samples_mv.len(), SCOPE_HISTORY_LEN);
        for i in 0..SCOPE_HISTORY_LEN {
            let clk_hi = doc.scope[0].samples_mv[i] >= 2_500;
            let led_hi = doc.scope[1].samples_mv[i] >= 2_500;
            assert_ne!(clk_hi, led_hi, "NOT gate + LED must invert Clock at tick {i}");
        }
    }

    #[test]
    fn placement_wiring_rotate_delete_and_24_level_undo_redo() {
        let mut doc = CircuitDocument::new();
        let initial_parts = doc.components.len();
        let initial_wires = doc.wires.len();

        let id1 = doc.place_component(CompKind::Or, 160, 180);
        let id2 = doc.place_component(CompKind::Led, 320, 180);
        assert_eq!(doc.components.len(), initial_parts + 2);

        assert!(doc.add_wire(id1, 2, id2, 0));
        assert_eq!(doc.wires.len(), initial_wires + 1);

        doc.selected_comp = Some(id1);
        doc.rotate_selected();
        assert_eq!(doc.components.iter().find(|c| c.id == id1).unwrap().rot, 1);

        // Undo rotate -> undo wire -> undo 2 placements
        assert!(doc.undo());
        assert_eq!(doc.components.iter().find(|c| c.id == id1).unwrap().rot, 0);
        assert!(doc.undo());
        assert_eq!(doc.wires.len(), initial_wires);
        assert!(doc.undo());
        assert!(doc.undo());
        assert_eq!(doc.components.len(), initial_parts);

        // Redo back through all 4 steps
        assert!(doc.redo());
        assert!(doc.redo());
        assert!(doc.redo());
        assert!(doc.redo());
        assert_eq!(doc.components.len(), initial_parts + 2);
        assert_eq!(doc.wires.len(), initial_wires + 1);

        // Test 24-level undo cap
        for _ in 0..30 {
            doc.nudge_selected(16, 0);
        }
        assert_eq!(doc.undo_stack.len(), 24);
    }

    #[test]
    fn industry_exports_spice_svg_png_pdf_and_circuit_json_roundtrip() {
        let mut doc = CircuitDocument::new();
        let mut fs = MemoryFs::new();

        // 1. SPICE Netlist (.cir)
        let cir_n = doc.export_spice_to_fs(&mut fs).unwrap();
        assert!(cir_n > 200);
        let cir = core::str::from_utf8(fs.read_file(DEFAULT_SPICE_PATH, 1024 * 1024).unwrap().as_slice())
            .unwrap()
            .to_string();
        assert!(cir.contains(".title Half Adder"));
        assert!(cir.contains("GATE_XOR"));
        assert!(cir.contains("GATE_AND"));
        assert!(cir.contains(".model LED_STD"));
        assert!(cir.contains(".op"));
        assert!(cir.contains(".end"));

        // 2. Vector SVG (.svg)
        let svg_n = doc.export_svg_to_fs(&mut fs).unwrap();
        assert!(svg_n > 1000);
        let svg = core::str::from_utf8(fs.read_file(DEFAULT_SVG_PATH, 1024 * 1024).unwrap().as_slice())
            .unwrap()
            .to_string();
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<svg"));
        assert!(svg.contains("id=\"wires\""));
        assert!(svg.contains("7-SEG READOUT"));
        assert!(svg.contains("</svg>"));

        // 3. Schematic PNG (.png) — verified via studio_io::decode_image!
        let png_n = doc.export_png_to_fs(&mut fs).unwrap();
        assert!(png_n > 500);
        let png_bytes = fs.read_file(DEFAULT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let img = decode_image(&png_bytes).expect("valid PNG image");
        assert_eq!((img.width, img.height), (720, 480));

        // 4. A4 Engineering Lab Sheet PDF 1.4 (.pdf)
        let pdf_n = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert!(pdf_n > 1000);
        let pdf_bytes = fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        // 5. `.circuit.json` lossless round-trip (mutate to LED Divider, tweak R1, save & reload)
        doc.load_preset(PresetKind::LedDivider);
        doc.components.iter_mut().find(|c| c.label == "R1").unwrap().resistance_ohm = 750;
        doc.resimulate();
        let expected_vout = doc.telemetry.divider.unwrap().vout_mv;
        doc.save_project_to_fs(&mut fs).unwrap();
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 1024 * 1024).is_ok());

        // Wipe and reload
        doc.new_blank_circuit();
        assert_eq!(doc.components.len(), 0);
        doc.load_project_from_fs(&fs).unwrap();
        assert_eq!(doc.preset, PresetKind::LedDivider);
        assert_eq!(doc.components.len(), 5);
        assert_eq!(doc.wires.len(), 4);
        assert_eq!(
            doc.components.iter().find(|c| c.label == "R1").unwrap().resistance_ohm,
            750
        );
        assert_eq!(doc.telemetry.divider.unwrap().vout_mv, expected_vout);
    }

    #[test]
    fn semantic_tree_valid_non_overlapping_and_actions_mutate_state() {
        let mut doc = CircuitDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        // 1. Structural validity (bounds <= 880x580, unique non-zero IDs, non-empty labels, v3 contract)
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "CircuitSim Control");
        assert_eq!(tree.find(NID_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_PARAM_NOMINAL).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_SCOPE_WAVE).unwrap().role, Role::ScrollArea);
        let total_nodes = tree.len();
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(total_nodes <= 96, "node count {total_nodes} must be <= 96");
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive count {interactive_count} must be in 35..=80"
        );

        // 2. Strict pairwise non-overlap across EVERY pair of semantic node rects
        let nodes = tree.nodes();
        let mut ids = BTreeSet::new();
        for i in 0..nodes.len() {
            assert!(ids.insert(nodes[i].id));
            for j in (i + 1)..nodes.len() {
                let inter = nodes[i].rect.intersect(nodes[j].rect);
                assert!(
                    inter.is_empty(),
                    "Semantic overlap between #{} ('{}' {:?}) and #{} ('{}' {:?})",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }

        // 3. Semantic actions mutate visible state & return Ok
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_INPUT_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        // A toggled from 1 -> 0 with B=1 => SUM=1, CARRY=0 (hex 1)
        assert_eq!(doc.telemetry.hex_value, 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetKind::LedDivider);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARAM_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.components.iter().find(|c| c.label == "R1").unwrap().resistance_ohm, 1_100);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PART_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_PART_QUICK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.components.len(), 6);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROTATE_COMP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WIRE_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STEP_CLOCK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_TICK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_CYCLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUN_PAUSE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.running);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RUN_PAUSE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.running);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WIRE_MODE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DELETE_COMP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Exports & save/load via semantic acts
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue("/home/test.circuit.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_PROJ, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_PROJ, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CIR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Direct canvas command routing
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("preset:0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("toggle:B")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.telemetry.hex_value, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("place:NAND:260,180")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Pointer hit-testing sanity
        assert_eq!(hit_ui(12, 48), Some(UiTarget::Preset(0)));
        assert_eq!(hit_ui(300, 200), Some(UiTarget::Canvas));
    }

    #[test]
    fn pure_integer_formatters_and_seven_seg_masks() {
        assert_eq!(fmt_mv(5_000), "5.00V");
        assert_eq!(fmt_mv(3_333), "3.33V");
        assert_eq!(fmt_ua(15_000), "15.0mA");
        assert_eq!(fmt_ua(450), "450uA");
        assert_eq!(fmt_uw(45_000), "45.0mW");
        assert_eq!(fmt_ohm(200), "200Ω");
        assert_eq!(fmt_ohm(1_500), "1.5kΩ");
        assert_eq!(seven_seg_mask(0x8), 0b111_1111);
        assert_eq!(seven_seg_mask(0x0), 0b011_1111);
        assert_eq!(seven_seg_mask(0x1), 0b000_0110);
    }

    #[test]
    fn canvas_click_flips_switch_and_drag_moves_component() {
        let mut doc = CircuitDocument::new();
        // Switch A is at canvas (68, 120) and initially ON (1). Clicking without dragging toggles it OFF!
        doc.begin_canvas_press(68, 120);
        doc.finish_canvas_drag();
        let sw_a = doc.components.iter().find(|c| c.label == "A").unwrap();
        assert!(!sw_a.switch_on, "clicking Switch A on canvas must toggle it 1 -> 0");
        // Now A=0, B=1 -> SUM=1, CARRY=0 (hex 1)
        assert_eq!(doc.telemetry.hex_value, 1);

        // Drag XOR1 from (216, 128) to (248, 144)
        doc.begin_canvas_press(216, 128);
        assert!(doc.update_canvas_drag(248, 144));
        doc.finish_canvas_drag();
        let xor1 = doc.components.iter().find(|c| c.label == "XOR1").unwrap();
        assert_eq!((xor1.x, xor1.y), (256, 144)); // snapped to 16px grid
    }

    #[test]
    fn all_ten_components_and_four_presets_simulate_cleanly() {
        assert_eq!(CompKind::ALL.len(), 10);
        assert_eq!(PresetKind::ALL.len(), 4);

        let mut doc = CircuitDocument::new();
        for preset in PresetKind::ALL {
            doc.load_preset(preset);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert_eq!(tree.len(), 61);
            assert_eq!(doc.scope.len(), 4);
            assert!(doc.telemetry.settle_passes >= 1);
        }
    }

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
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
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
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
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
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("control byte {} at {}", c, self.i)),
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
    fn semantic_v3_commands_set_value_fallback_adjust_and_scroll() {
        let mut doc = CircuitDocument::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("preset divider")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetKind::LedDivider);

        // Adjust & SetValue on Slider (NID_PARAM_NOMINAL)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("select R1")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARAM_NOMINAL, SemanticAction::Adjust("+500")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            doc.components.iter().find(|c| c.label == "R1").unwrap().resistance_ohm,
            1_500
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARAM_NOMINAL, SemanticAction::SetValue("=2000")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            doc.components.iter().find(|c| c.label == "R1").unwrap().resistance_ohm,
            2_000
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("param nominal")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            doc.components.iter().find(|c| c.label == "R1").unwrap().resistance_ohm,
            1_000
        );

        // Scroll on Scope & Canvas
        let ticks_before = doc.tick_count;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_WAVE, SemanticAction::Scroll("+3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tick_count, ticks_before + 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_WAVE, SemanticAction::Scroll("clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );

        // Full command suite: clear, place, wire, toggle, run, step, tool, part, rotate, move,
        // wire.select, delete, undo, redo, grid, probes, scope, path, save, load, export, reset, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("clear")),
            SemanticOutcome::Ok
        );
        assert!(doc.components.is_empty());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("place sw x=96 y=128")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("place not x=224 y=128")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("place led x=352 y=128")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wire SW1 U2")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wire U2 D3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wires.len(), 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("toggle SW1")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("run on")),
            SemanticOutcome::Ok
        );
        assert!(doc.running);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("run off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.running);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("step 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tool wire")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, ToolMode::Wire);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("part xor")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.place_kind, CompKind::Xor);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("rotate")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("move dx=16 dy=-16")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wire.select next")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("delete wire")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wires.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wires.len(), 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.wires.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("grid off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_grid);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("probes off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_probes);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("scope cycle")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("path /home/v3.circuit.json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export cir")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Cmds:"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        for bad in ["", "unknown", "preset 99", "tool laser", "part quantum", "step 0", "export gif", "scope sideways"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = CircuitDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        let mut log = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("circuitsim"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("preset latch")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        let domain = core::mem::replace(&mut doc.sem_log, log);
        merge_semantic_log(&mut doc.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.preset, PresetKind::SrNandLatch);
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = CircuitDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"circuitsim\""));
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
            "checked-in semantic.schema.json must match schema_json(&CircuitDocument::new())"
        );
    }
}
