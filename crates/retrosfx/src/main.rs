//! RetroSFX — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! retro game sound-effect synthesizer (Bfxr / ChipTone style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

#[cfg(target_os = "none")]
mod audio;
mod bank;
mod export;
mod layout;
mod model;
mod semantic;
mod synth;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = bank::RetroSfxDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_wav, FsBackend, MemoryFs};

    use crate::bank::{generate_procedural_params, RetroSfxDoc};
    use crate::export::{parse_bank_json, serialize_bank_json, wav_path_for_patch};
    use crate::layout::{self, WIN_H, WIN_W};
    use crate::model::{
        GeneratorKind, ParamId, SynthParams, Waveform, MAX_SAMPLES, SAMPLE_RATE,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_APP_CTL, NID_AUDITION, NID_BANK_LIST, NID_BANK_PATH, NID_EXPORT_ALL_WAV,
        NID_EXPORT_WAV, NID_GEN_BASE, NID_LOAD_BANK, NID_PARAM_DEC_BASE, NID_PARAM_INC_BASE,
        NID_PARAM_VAL_BASE, NID_PATCH_DEL, NID_PATCH_DUP, NID_PATCH_NAME, NID_PATCH_NEW,
        NID_PATCH_ROW_BASE, NID_REDO, NID_RESET_BANK, NID_SAVE_BANK, NID_SCOPE_PANEL, NID_UNDO,
        NID_WAVE_BASE,
    };
    use crate::synth::{
        amp_to_db_tenths, compute_scope_columns, compute_spectrum_8band, eval_adsr_graph_permille,
        format_db_tenths, isqrt64, synthesize_pcm, WaveformAnalysis, SEMITONE_Q16, SINE_LUT,
    };

    #[test]
    fn startup_preloads_6_patch_bank_with_plasma_laser_synthesized() {
        let doc = RetroSfxDoc::new();
        assert_eq!(doc.patches.len(), 6);
        let names: alloc::vec::Vec<&str> = doc.patches.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            alloc::vec![
                "Coin Sparkle",
                "Plasma Laser",
                "Boss Explosion",
                "Hero Jump",
                "Level Up",
                "Shield Hit",
            ]
        );
        assert_eq!(doc.selected, 1, "must open on Plasma Laser (index 1)");
        assert_eq!(doc.active_patch().name, "Plasma Laser");
        assert!(!doc.pcm.is_empty());
        assert!(doc.pcm.len() <= MAX_SAMPLES);
        assert!(doc.analysis.peak_abs > 10_000, "Plasma Laser must be loud and clear");
        assert!(doc.analysis.duration_ms >= 250);
        assert!(doc.analysis.bands.iter().any(|&b| b >= 30), "spectrum meter must show energy");

        // All 6 default patches must synthesize cleanly into non-silent bounded PCM
        for p in &doc.patches {
            let pcm = synthesize_pcm(&p.params);
            assert!(pcm.len() >= 220 && pcm.len() <= MAX_SAMPLES);
            let an = WaveformAnalysis::analyze(&pcm);
            assert!(an.peak_abs > 4_000, "default patch {} too quiet", p.name);
        }
    }

    #[test]
    fn all_8_procedural_generators_produce_distinct_non_silent_bounded_pcm() {
        let base = RetroSfxDoc::new().active_patch().params;
        for (i, kind) in GeneratorKind::ALL.iter().copied().enumerate() {
            let seed = 0x1234_5678u32.wrapping_add((i as u32 + 1).wrapping_mul(0x9E37_79B9));
            let params = generate_procedural_params(kind, &base, seed);
            let pcm = synthesize_pcm(&params);
            assert!(
                pcm.len() >= 220 && pcm.len() <= MAX_SAMPLES,
                "generator {:?} produced out-of-bounds length {}",
                kind,
                pcm.len()
            );
            let an = WaveformAnalysis::analyze(&pcm);
            assert!(
                an.peak_abs > 4_000,
                "generator {:?} produced near-silent audio (peak={})",
                kind,
                an.peak_abs
            );
            // Determinism check: identical seed produces bit-identical PCM
            let params2 = generate_procedural_params(kind, &base, seed);
            assert_eq!(params, params2);
            assert_eq!(pcm, synthesize_pcm(&params2));
        }

        // Mutate must actually differ from base params
        let mutated = generate_procedural_params(GeneratorKind::Mutate, &base, 0xCAFE_BABE);
        assert_ne!(mutated, base);
    }

    #[test]
    fn all_5_waveforms_produce_unique_non_silent_signals() {
        let mut base = SynthParams {
            waveform: Waveform::Square,
            attack_ms: 0,
            sustain_ms: 160,
            punch_pct: 20,
            decay_ms: 120,
            base_freq_hz: 440,
            freq_slide: 0,
            vibrato_depth: 0,
            arp_step: 0,
            duty_pct: 50,
            lp_cutoff_pct: 100,
            bitcrush_bits: 16,
            gain_pct: 85,
            seed: 0x7777_1234,
        };

        let mut rendered = alloc::vec::Vec::new();
        for wf in Waveform::ALL {
            base.waveform = wf;
            let pcm = synthesize_pcm(&base);
            let an = WaveformAnalysis::analyze(&pcm);
            assert!(an.peak_abs > 8_000, "waveform {:?} too quiet", wf);
            rendered.push((wf, pcm));
        }

        // Every pair of waveforms must produce distinct PCM waveforms
        for i in 0..rendered.len() {
            for j in (i + 1)..rendered.len() {
                assert_ne!(
                    rendered[i].1, rendered[j].1,
                    "waveforms {:?} and {:?} must differ",
                    rendered[i].0, rendered[j].0
                );
            }
        }
    }

    #[test]
    fn adsr_slide_vibrato_arp_duty_bitcrush_and_lp_filter_have_verified_dsp_effects() {
        let clean = SynthParams {
            waveform: Waveform::Sawtooth,
            attack_ms: 0,
            sustain_ms: 200,
            punch_pct: 0,
            decay_ms: 200,
            base_freq_hz: 600,
            freq_slide: 0,
            vibrato_depth: 0,
            arp_step: 0,
            duty_pct: 50,
            lp_cutoff_pct: 100,
            bitcrush_bits: 16,
            gain_pct: 85,
            seed: 0x1111_2222,
        };
        let pcm_clean = synthesize_pcm(&clean);
        let an_clean = WaveformAnalysis::analyze(&pcm_clean);

        // 1. ADSR: slow attack reduces initial energy at sample 50; longer decay increases length
        let mut slow_atk = clean;
        slow_atk.attack_ms = 200;
        slow_atk.decay_ms = 400;
        let pcm_atk = synthesize_pcm(&slow_atk);
        assert!(pcm_atk.len() > pcm_clean.len());
        let early_clean: i32 = pcm_clean[..100].iter().map(|&s| (s as i32).abs()).max().unwrap_or(0);
        let early_slow: i32 = pcm_atk[..100].iter().map(|&s| (s as i32).abs()).max().unwrap_or(0);
        assert!(early_slow < early_clean / 4, "slow attack must ramp up smoothly");

        // 2. Frequency slide up vs down changes zero-crossing count dramatically
        let mut slide_up = clean;
        slide_up.freq_slide = 80;
        let mut slide_dn = clean;
        slide_dn.freq_slide = -80;
        let zc_up = WaveformAnalysis::analyze(&synthesize_pcm(&slide_up)).zero_crossings;
        let zc_dn = WaveformAnalysis::analyze(&synthesize_pcm(&slide_dn)).zero_crossings;
        assert!(zc_up > zc_dn * 2, "upward slide ({zc_up}) must have far more zero crossings than downward ({zc_dn})");

        // 3. Arpeggio step +12 increases zero crossings significantly
        let mut arp_up = clean;
        arp_up.arp_step = 12;
        let zc_arp = WaveformAnalysis::analyze(&synthesize_pcm(&arp_up)).zero_crossings;
        assert!(zc_arp > an_clean.zero_crossings + 100);

        // 4. Vibrato modifies waveform
        let mut vib = clean;
        vib.vibrato_depth = 75;
        assert_ne!(synthesize_pcm(&vib), pcm_clean);

        // 5. Low-Pass filter attenuates high-frequency spectral bands (4.2k / 7.2k)
        let mut filtered = clean;
        filtered.lp_cutoff_pct = 15;
        let pcm_lp = synthesize_pcm(&filtered);
        let spec_clean = compute_spectrum_8band(&pcm_clean);
        let spec_lp = compute_spectrum_8band(&pcm_lp);
        assert!(
            spec_lp[6] + spec_lp[7] < spec_clean[6] + spec_clean[7],
            "LP filter must attenuate high bands: lp={:?} vs clean={:?}",
            spec_lp,
            spec_clean
        );

        // 6. Bitcrush 16-bit -> 8-bit -> 4-bit reduces distinct amplitude levels
        let mut b8 = clean;
        b8.bitcrush_bits = 8;
        let mut b4 = clean;
        b4.bitcrush_bits = 4;
        let p8 = synthesize_pcm(&b8);
        let p4 = synthesize_pcm(&b4);
        assert_ne!(p8, pcm_clean);
        assert_ne!(p4, p8);
        let uniq_16: BTreeSet<i16> = pcm_clean.iter().copied().collect();
        let uniq_4: BTreeSet<i16> = p4.iter().copied().collect();
        assert!(uniq_4.len() < uniq_16.len() / 5, "4-bit crush must drastically quantize levels");

        // 7. Max duration bound <= 3.0s (66,150 samples)
        let mut huge = clean;
        huge.attack_ms = 400;
        huge.sustain_ms = 1200;
        huge.decay_ms = 1400;
        let pcm_huge = synthesize_pcm(&huge);
        assert_eq!(pcm_huge.len(), MAX_SAMPLES);
    }

    #[test]
    fn sine_lut_semitone_lut_isqrt_and_db_math_invariants() {
        assert_eq!(SINE_LUT[0], 0);
        assert_eq!(SINE_LUT[64], 32_767);
        assert_eq!(SINE_LUT[128], 0);
        assert_eq!(SINE_LUT[192], -32_767);
        assert_eq!(SEMITONE_Q16[0], 16_384);  // -24 st = 0.25x
        assert_eq!(SEMITONE_Q16[12], 32_768); // -12 st = 0.5x
        assert_eq!(SEMITONE_Q16[24], 65_536); //   0 st = 1.0x
        assert_eq!(SEMITONE_Q16[36], 131_072);// +12 st = 2.0x
        assert_eq!(SEMITONE_Q16[48], 262_144);// +24 st = 4.0x
        assert_eq!(isqrt64(0), 0);
        assert_eq!(isqrt64(1), 1);
        assert_eq!(isqrt64(10_000), 100);
        assert_eq!(amp_to_db_tenths(32_767), 0);
        assert_eq!(amp_to_db_tenths(0), -960);
        assert_eq!(format_db_tenths(-960), "-inf dB");
        assert!((amp_to_db_tenths(16_384) - (-60)).abs() <= 2);

        let doc = RetroSfxDoc::new();
        let cols = compute_scope_columns(&doc.pcm, 128);
        assert_eq!(cols.len(), 128);
        let adsr_mid = eval_adsr_graph_permille(32, 128, &doc.active_patch().params);
        assert!(adsr_mid > 0 && adsr_mid <= 1000);
    }

    #[test]
    fn wav_single_and_batch_export_roundtrip_via_studio_io_decode_wav() {
        let mut doc = RetroSfxDoc::new();
        let mut fs = MemoryFs::new();

        // Single WAV export for active patch ("Plasma Laser")
        let path = doc.export_active_wav(&mut fs).unwrap();
        assert_eq!(path, "/home/sfx_plasma_laser.wav");
        assert_eq!(wav_path_for_patch("Plasma Laser"), "/home/sfx_plasma_laser.wav");

        let raw = fs.read_file(&path, 512 * 1024).unwrap();
        let decoded = decode_wav(&raw).expect("studio_io::decode_wav must decode exported WAV");
        assert_eq!(decoded.sample_rate, SAMPLE_RATE);
        assert_eq!(decoded.channels, 1);
        assert_eq!(decoded.samples_mono, doc.pcm);

        // Batch export all 6 bank patches
        let all_paths = doc.export_all_wavs(&mut fs).unwrap();
        assert_eq!(all_paths.len(), 6);
        for (i, p) in all_paths.iter().enumerate() {
            let bytes = fs.read_file(p, 512 * 1024).unwrap();
            let dec = decode_wav(&bytes).expect("every batch WAV must decode cleanly");
            assert_eq!(dec.sample_rate, SAMPLE_RATE);
            assert_eq!(dec.channels, 1);
            assert_eq!(dec.samples_mono, synthesize_pcm(&doc.patches[i].params));
        }
    }

    #[test]
    fn sfx_json_bank_roundtrip_via_memory_fs() {
        let mut doc = RetroSfxDoc::new();
        let mut fs = MemoryFs::new();

        // Modify a parameter and add a custom patch so round-trip verifies real state
        doc.set_param(ParamId::BaseFreqHz, 1480, true);
        doc.set_param(ParamId::BitcrushBits, 8, true);
        assert!(doc.new_patch());
        doc.set_active_name("Boss \"Mega\" Zap");

        let expected_patches = doc.patches.clone();
        let expected_selected = doc.selected;

        let saved_path = doc.save_bank_json(&mut fs).unwrap();
        assert_eq!(saved_path, "/home/retrosfx_bank.sfx.json");

        // Direct JSON codec check
        let raw_bytes = fs.read_file(&saved_path, 256 * 1024).unwrap();
        let raw_str = core::str::from_utf8(&raw_bytes).unwrap();
        assert!(raw_str.contains("retrosfx-bfxr-v1"));
        let (parsed, sel) = parse_bank_json(raw_str).unwrap();
        assert_eq!(parsed, expected_patches);
        assert_eq!(sel, expected_selected);

        // Load into a fresh document via MemoryFs
        let mut doc2 = RetroSfxDoc::new();
        assert_eq!(doc2.patches.len(), 6);
        let loaded = doc2.load_bank_json(&fs).unwrap();
        assert_eq!(loaded, 7);
        assert_eq!(doc2.patches, expected_patches);
        assert_eq!(doc2.selected, expected_selected);
        assert_eq!(doc2.pcm, synthesize_pcm(&expected_patches[expected_selected].params));

        // Verify re-serialization stability
        assert_eq!(
            serialize_bank_json(&doc2.patches, doc2.selected),
            raw_str
        );
    }

    #[test]
    fn bank_management_and_24_level_undo_redo() {
        let mut doc = RetroSfxDoc::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        let orig_freq = doc.active_patch().params.base_freq_hz;
        assert!(doc.set_param(ParamId::BaseFreqHz, 880, true));
        assert_eq!(doc.active_patch().params.base_freq_hz, 880);
        assert!(doc.can_undo());

        assert!(doc.duplicate_patch());
        assert_eq!(doc.patches.len(), 7);
        assert!(doc.delete_patch());
        assert_eq!(doc.patches.len(), 6);

        // Undo delete -> 7 patches, undo duplicate -> 6 patches, undo freq -> orig_freq
        assert!(doc.undo());
        assert_eq!(doc.patches.len(), 7);
        assert!(doc.undo());
        assert_eq!(doc.patches.len(), 6);
        assert!(doc.undo());
        assert_eq!(doc.active_patch().params.base_freq_hz, orig_freq);
        assert!(doc.can_redo());

        // Redo restores freq = 880
        assert!(doc.redo());
        assert_eq!(doc.active_patch().params.base_freq_hz, 880);

        // Push 30 edits to confirm 24-level cap
        for k in 0..30 {
            let f = 200 + k * 40;
            doc.set_param(ParamId::BaseFreqHz, f, true);
        }
        let mut undo_steps = 0;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, 24);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = RetroSfxDoc::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(NID_BANK_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_PATCH_ROW_BASE).unwrap().parent_id, NID_BANK_LIST);
        assert_eq!(tree.find(NID_PARAM_VAL_BASE).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_SCOPE_PANEL).unwrap().role, Role::Canvas);
        let interactive_n = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(tree.len(), 73, "initial 6-patch bank exposes 73 semantic nodes");
        assert_eq!(interactive_n, 71, "initial 6-patch bank exposes 71 interactive controls");
        assert!(
            (35..=80).contains(&interactive_n),
            "interactive semantic controls ({interactive_n}) must be within 35..=80"
        );
        assert!(tree.len() <= 96);

        // Verify all interactive controls stay valid & bounded even with 12 patches in bank
        for _ in 0..6 {
            assert!(doc.new_patch());
        }
        let full_tree = build_semantic_tree(&doc);
        full_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(full_tree.len(), 75, "full visible bank caps at 75 semantic nodes");
        assert!(full_tree.len() <= 96);

        // Reset via semantic action
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET_BANK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 6);
        assert_eq!(doc.selected, 1);

        // Audition via semantic action
        let before_aud = doc.audition_count;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUDITION, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.audition_count, before_aud + 1);

        // Procedural generator via semantic action
        let before_params = doc.active_patch().params;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GEN_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.active_patch().params, before_params);

        // Waveform switch via semantic action
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WAVE_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.waveform, Waveform::Sine);

        // Parameter SetValue, Inc, Dec via semantic actions
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_VAL_BASE + ParamId::BaseFreqHz.index() as u32,
                SemanticAction::SetValue("1000 Hz"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, 1000);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_INC_BASE + ParamId::BaseFreqHz.index() as u32,
                SemanticAction::Invoke,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, 1020);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_DEC_BASE + ParamId::BaseFreqHz.index() as u32,
                SemanticAction::Invoke,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, 1000);

        // Patch rename, select, new, dup, del, undo, redo via semantic actions
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATCH_NAME,
                SemanticAction::SetValue("Hyper Beam"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().name, "Hyper Beam");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATCH_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATCH_NEW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATCH_DUP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATCH_DEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 7);

        // Bank path + Save/Load + WAV/Batch WAV via semantic actions
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_BANK_PATH,
                SemanticAction::SetValue("/home/test_bank.sfx.json"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_BANK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_BANK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_WAV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ALL_WAV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Layout hit-test sanity on every key control
        let r = layout::param_slider_rect(ParamId::BaseFreqHz);
        let mid_v = layout::slider_x_to_value(ParamId::BaseFreqHz, (r.left + r.right) / 2);
        assert!(mid_v >= 1100 && mid_v <= 1400);
        assert!(layout::hit_ui(r.left + 10, r.top + 10, 6).is_some());
    }

    #[test]
    fn duty_cycle_and_gain_scaling_and_interactive_rects_non_overlapping() {
        // Duty cycle must alter Square pulse waveform
        let mut sq = SynthParams {
            waveform: Waveform::Square,
            attack_ms: 0,
            sustain_ms: 140,
            punch_pct: 0,
            decay_ms: 80,
            base_freq_hz: 440,
            freq_slide: 0,
            vibrato_depth: 0,
            arp_step: 0,
            duty_pct: 50,
            lp_cutoff_pct: 100,
            bitcrush_bits: 16,
            gain_pct: 80,
            seed: 42,
        };
        let p50 = synthesize_pcm(&sq);
        sq.duty_pct = 20;
        let p20 = synthesize_pcm(&sq);
        assert_ne!(p50, p20, "duty cycle must change square pulse waveform");

        // Gain scaling must scale peak amplitude proportionally
        let peak80 = WaveformAnalysis::analyze(&p20).peak_abs;
        sq.gain_pct = 20;
        let peak20 = WaveformAnalysis::analyze(&synthesize_pcm(&sq)).peak_abs;
        assert!(peak20 < peak80 / 2, "lowering gain must reduce peak amplitude");

        // Every pair of non-parent-child interactive semantic nodes must have non-overlapping rects
        let doc = RetroSfxDoc::new();
        let tree = build_semantic_tree(&doc);
        let interactive: alloc::vec::Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for i in 0..interactive.len() {
            for j in (i + 1)..interactive.len() {
                if interactive[i].id == interactive[j].parent_id
                    || interactive[j].id == interactive[i].parent_id
                {
                    continue;
                }
                let inter = interactive[i].rect.intersect(interactive[j].rect);
                assert!(
                    inter.is_empty(),
                    "interactive nodes {} ('{}') and {} ('{}') overlap: {:?}",
                    interactive[i].id,
                    interactive[i].label,
                    interactive[j].id,
                    interactive[j].label,
                    inter
                );
            }
        }
    }

    #[test]
    fn semantic_v3_commands_sliders_scroll_canvas_and_logger_contract() {
        let mut doc = RetroSfxDoc::new();
        let mut fs = MemoryFs::new();
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "RetroSfxDoc::new must log app.start"
        );

        // 1. Slider Adjust on continuous & discrete (BitcrushBits) params
        let freq_nid = NID_PARAM_VAL_BASE + ParamId::BaseFreqHz.index() as u32;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, freq_nid, SemanticAction::Adjust("=800")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, 800);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, freq_nid, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, 820);
        let bits_nid = NID_PARAM_VAL_BASE + ParamId::BitcrushBits.index() as u32;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, bits_nid, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.bitcrush_bits, 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, bits_nid, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.bitcrush_bits, 4);

        // 2. ScrollArea scrolling on bank with >8 patches
        for _ in 0..4 {
            assert!(doc.new_patch());
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BANK_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bank_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BANK_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.bank_scroll, 1);

        // 3. Oscilloscope Canvas Command & Scroll
        let f0 = doc.active_patch().params.base_freq_hz;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_PANEL, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_patch().params.base_freq_hz, (f0 + 20).min(2400));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_SCOPE_PANEL,
                SemanticAction::Command("audition")
            ),
            SemanticOutcome::Ok
        );

        // 4. NID_APP_CTL SetValue fallback + full command surface
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("bank.reset")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.patches.len(), 6);

        for cmd in [
            "audition",
            "generate explosion",
            "wave triangle",
            "param freq =660",
            "param bits dec",
            "envelope attack=20 sustain=120 punch=50 decay=300",
            "pitch freq=520 slide=-30 vibrato=25 arp=7",
            "tone duty=40 lp=80 bits=8 gain=90",
            "patch.select 0",
            "patch.new \"Laser II\"",
            "patch.rename \"Mega Laser\"",
            "patch.dup",
            "patch.del",
            "bank.scroll top",
            "bank.path /home/cmd_bank.sfx.json",
            "bank.save",
            "bank.load",
            "export.wav",
            "export.all",
            "undo",
            "redo",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // Bad commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "generate dubstep",
            "wave plasma",
            "param bogus 10",
            "envelope bad=1",
            "pitch bad=1",
            "tone bad=1",
            "patch.select 99",
            "bank.scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // 5. Logged dispatch + bounded & redacted logger verifier
        let pre_tree = build_semantic_tree(&doc);
        let mut log_for_dispatch =
            core::mem::replace(&mut doc.sem_log, SemanticLogger::new("retrosfx"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("wave sine")),
            &mut log_for_dispatch,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        let inner = core::mem::replace(&mut doc.sem_log, log_for_dispatch);
        merge_semantic_log(&mut doc.sem_log, &inner);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.active_patch().params.waveform, Waveform::Sine);
        assert!(doc
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = RetroSfxDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"retrosfx\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_doc)"
        );
    }

    #[test]
    fn malformed_sfx_json_returns_clean_error_without_panicking() {
        assert!(parse_bank_json("").is_err());
        assert!(parse_bank_json("{}").is_err());
        assert!(parse_bank_json("{\"patches\":[]}").is_err());
        assert!(parse_bank_json("{\"patches\":[{\"name\":\"unterminated").is_err());
        assert!(parse_bank_json("not json at all").is_err());
    }
}
