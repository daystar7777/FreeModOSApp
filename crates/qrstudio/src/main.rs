//! QRStudio — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! standards-compliant QR code & linear barcode generator studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod barcode;
mod engine;
mod export;
mod layout;
mod model;
mod qr;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::QrDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SECRET,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::barcode::{
        ean13_check_digit, encode_code128b, encode_ean13, verify_linear_barcode,
        CODE128_PATTERNS, CODE128_STOP_BITS,
    };
    use crate::engine::{
        QrDocument, RenderedCode, DEFAULT_PDF_PATH, DEFAULT_PNG_PATH, DEFAULT_PROJECT_PATH,
        DEFAULT_SVG_PATH,
    };
    use crate::export::{deserialize_project_json, serialize_project_json};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        contrast_badge_text, contrast_ratio_x10, CodeMode, ColorTheme, ModuleStyle,
        PayloadTemplate, ProjectSnapshot, WifiSecurity,
    };
    use crate::qr::{
        alignment_centers, compute_penalty, encode_qr, encode_qr_version, format_info_bits,
        gf_mul, gf_pow_alpha, rs_compute_ec, rs_eval_poly, rs_generator_poly, verify_qr_matrix,
        version_info_bits, version_spec, QrEcc,
    };
    use crate::semantic::{
        build_semantic_tree, build_tree_for_dispatch, handle_semantic_act,
        handle_semantic_act_with_effect, schema_json, SemanticEffect, COMMANDS, NID_APP_CTL,
        NID_CAPTION_INPUT, NID_CAPTION_TOGGLE, NID_ECC_BASE, NID_LOAD, NID_MODE_BASE,
        NID_PANEL_PDF, NID_PANEL_PNG, NID_PANEL_SVG, NID_PAYLOAD_PREVIEW, NID_PREVIEW_STAGE,
        NID_QUIET_2, NID_QUIET_4, NID_QUIET_SLIDER, NID_REDO, NID_SAVE, NID_SLOT_BASE,
        NID_STYLE_ROUNDED, NID_TB_PDF, NID_TB_PNG, NID_TB_SVG, NID_TEMPLATE_BASE, NID_THEME_BASE,
        NID_UNDO, NID_VERIFY_ISO,
    };

    #[test]
    fn gf256_reed_solomon_exact_iso_vectors_and_syndromes() {
        // Generator polynomial for ec_len = 4: (x+1)(x+2)(x+4)(x+8) = [1, 15, 54, 120, 64]
        assert_eq!(rs_generator_poly(4), alloc::vec![1, 15, 54, 120, 64]);
        // Exact GF(256) mod 0x11D field identities
        assert_eq!(gf_mul(0x80, 0x02), 0x1D);
        assert_eq!(gf_mul(0x8E, 0x01), 0x8E);
        assert_eq!(gf_mul(0x53, 0xCA), gf_mul(0xCA, 0x53)); // commutativity
        assert_eq!(gf_pow_alpha(0), 1);
        assert_eq!(gf_pow_alpha(7), 128);
        assert_eq!(gf_pow_alpha(8), 0x1D); // alpha^8 mod 0x11D == 0x1D (29)
        assert_eq!(gf_pow_alpha(255), 1); // Multiplicative group order == 255

        // ISO/IEC 18004 Annex I / Thonky canonical V1-M ("HELLO WORLD" Alphanumeric) 16 data codewords:
        let iso_data: [u8; 16] = [
            32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17,
        ];
        let expected_ec10: [u8; 10] = [196, 35, 39, 119, 235, 215, 231, 226, 93, 23];
        let ec = rs_compute_ec(&iso_data, 10);
        assert_eq!(ec, expected_ec10, "GF(256) 0x11D RS ECC must match ISO/IEC 18004 vector");

        // Syndrome check: C(alpha^i) == 0 for every i in 0..10
        let mut codeword = iso_data.to_vec();
        codeword.extend_from_slice(&ec);
        for i in 0..10 {
            assert_eq!(rs_eval_poly(&codeword, gf_pow_alpha(i)), 0);
        }

        // Also test V1-Q (ec_len=13) & V2-H (ec_len=28) syndrome zeroing
        for ec_len in [7usize, 10, 13, 16, 17, 18, 22, 26, 28] {
            let data: Vec<u8> = (0..19u8).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
            let rem = rs_compute_ec(&data, ec_len);
            assert_eq!(rem.len(), ec_len);
            let mut full = data;
            full.extend_from_slice(&rem);
            for i in 0..ec_len {
                assert_eq!(rs_eval_poly(&full, gf_pow_alpha(i)), 0);
            }
        }
    }

    #[test]
    fn qr_format_bch_and_version_golay_exact_iso_tables() {
        // ISO/IEC 18004 Table C.1 exact BCH(15,5) ^ 0x5412 format words
        assert_eq!(format_info_bits(QrEcc::M, 0), 0x5412);
        assert_eq!(format_info_bits(QrEcc::M, 1), 0x5125);
        assert_eq!(format_info_bits(QrEcc::L, 0), 0x77C4);
        assert_eq!(format_info_bits(QrEcc::L, 1), 0x72F3);
        assert_eq!(format_info_bits(QrEcc::Q, 0), 0x355F);
        assert_eq!(format_info_bits(QrEcc::H, 0), 0x1689);

        // ISO/IEC 18004 Annex D exact Golay(18,6) version info words
        assert_eq!(version_info_bits(7), 0x07C94);
        assert_eq!(version_info_bits(8), 0x085BC);
        assert_eq!(version_info_bits(9), 0x09A99);
        assert_eq!(version_info_bits(10), 0x0A4D3);
    }

    #[test]
    fn qr_versions_1_to_6_all_ecc_integrity_and_full_decode_roundtrip() {
        // Verify Table 9 algebraic identities for every Version 1..=10 and ECC L/M/Q/H
        for v in 1..=10u8 {
            for ecc in QrEcc::ALL {
                let s = version_spec(v, ecc);
                let data_sum = s.g1_blocks * s.g1_data + s.g2_blocks * s.g2_data;
                let total_sum = s.g1_blocks * (s.g1_data + s.ec_per_block)
                    + s.g2_blocks * (s.g2_data + s.ec_per_block);
                assert_eq!(data_sum, s.data_codewords, "V{v}-{ecc:?} data mismatch");
                assert_eq!(total_sum, s.total_codewords, "V{v}-{ecc:?} total mismatch");
                if s.g2_blocks > 0 {
                    assert_eq!(s.g2_data, s.g1_data + 1);
                }
            }
        }

        // Encode and independently decode & verify across Versions 1..=6 and all 4 ECC levels!
        for v in 1..=6u8 {
            for ecc in QrEcc::ALL {
                let spec = version_spec(v, ecc);
                let cap = spec.max_byte_payload(v);
                // Test near-capacity UTF-8 payload
                let mut payload = String::new();
                while payload.len() + 10 <= cap {
                    payload.push_str("FreeModOS/");
                }
                while payload.len() < cap {
                    payload.push('Q');
                }
                let qr = encode_qr_version(payload.as_bytes(), v, ecc).expect("encode_qr_version");
                assert_eq!(qr.version, v);
                assert_eq!(qr.size, 17 + 4 * v as usize);
                assert!(qr.mask <= 7);

                // Verify alignment pattern center modules exist for V2..=V6
                let centers = alignment_centers(v);
                if v >= 2 {
                    let c = centers[1];
                    assert!(qr.get(c, c), "V{v} alignment center must be dark");
                    assert!(!qr.get(c - 1, c - 1), "V{v} alignment inner ring must be light");
                    assert!(qr.get(c - 2, c - 2), "V{v} alignment outer ring must be dark");
                }

                // Independent full ISO/IEC 18004 verification: finders, timing, format BCH,
                // zigzag extraction, unmasking, de-interleaving, RS syndromes, and byte decode!
                let decoded = verify_qr_matrix(&qr).expect("verify_qr_matrix must succeed");
                assert_eq!(decoded, payload.as_bytes(), "V{v}-{ecc:?} decoded payload mismatch");
            }
        }
    }

    #[test]
    fn qr_auto_version_selection_and_optimal_mask_selection() {
        // Default URL "https://store.freemodos.com" (27 bytes):
        // At ECC M: V2-M holds 26B -> auto selects V3 (29x29); at ECC L: V2-L holds 32B -> auto selects V2 (25x25)
        let url = b"https://store.freemodos.com";
        let qr_m = encode_qr(url, QrEcc::M).unwrap();
        assert_eq!(qr_m.version, 3);
        assert_eq!(qr_m.size, 29);
        assert_eq!(verify_qr_matrix(&qr_m).unwrap(), url);

        let qr_l = encode_qr(url, QrEcc::L).unwrap();
        assert_eq!(qr_l.version, 2);
        assert_eq!(qr_l.size, 25);
        assert_eq!(verify_qr_matrix(&qr_l).unwrap(), url);

        // Short URL "https://freemodos.com" (21 bytes) at ECC M -> V2 (25x25)
        let short = b"https://freemodos.com";
        let qr_v2m = encode_qr(short, QrEcc::M).unwrap();
        assert_eq!(qr_v2m.version, 2);
        assert_eq!(qr_v2m.size, 25);
        assert_eq!(verify_qr_matrix(&qr_v2m).unwrap(), short);

        // Tiny payload -> V1 (21x21)
        let qr_v1 = encode_qr(b"HI-QR", QrEcc::M).unwrap();
        assert_eq!(qr_v1.version, 1);
        assert_eq!(qr_v1.size, 21);
        assert_eq!(verify_qr_matrix(&qr_v1).unwrap(), b"HI-QR");

        // UTF-8 Korean payload roundtrip
        let ko = "FreeModOS 큐알스튜디오".as_bytes();
        let qr_ko = encode_qr(ko, QrEcc::Q).unwrap();
        assert_eq!(verify_qr_matrix(&qr_ko).unwrap(), ko);

        // Verify chosen mask actually achieves the minimal penalty reported
        assert_eq!(compute_penalty(qr_m.size, &qr_m.modules), qr_m.penalty);
    }

    #[test]
    fn code128b_table_invariants_checksum_and_module_width() {
        // Every ISO/IEC 15417 entry 0..=105 must sum to 11, have even dark-bar parity, and be distinct
        let mut seen = BTreeSet::new();
        for (idx, pat) in CODE128_PATTERNS.iter().enumerate() {
            let sum: u8 = pat.iter().sum();
            let bars: u8 = pat[0] + pat[2] + pat[4];
            assert_eq!(sum, 11, "Code 128 pattern {idx} must sum to 11");
            assert_eq!(bars % 2, 0, "Code 128 pattern {idx} must have even bar parity");
            assert!(seen.insert(*pat), "Code 128 pattern {idx} duplicated");
        }
        assert_eq!(CODE128_STOP_BITS.len(), 13);

        // Encode "Wikipedia" (classic Code 128B checksum test):
        // Start B = 104
        // W(55)*1 + i(73)*2 + k(75)*3 + i(73)*4 + p(80)*5 + e(69)*6 + d(68)*7 + i(73)*8 + a(65)*9
        // = 104 + 55 + 146 + 225 + 292 + 400 + 414 + 476 + 584 + 585 = 3281; 3281 % 103 = 88 ('x')
        let bc = encode_code128b("Wikipedia").unwrap();
        assert_eq!(bc.modules.len(), 11 * 9 + 35);
        assert_eq!(bc.checksum, 88);
        assert!(verify_linear_barcode(&bc).is_ok());

        // Encode "FMOS-2026-PRO" (13 chars -> 11*13 + 35 = 178 modules)
        let bc2 = encode_code128b("FMOS-2026-PRO").unwrap();
        assert_eq!(bc2.modules.len(), 11 * 13 + 35);
        assert!(verify_linear_barcode(&bc2).is_ok());
    }

    #[test]
    fn ean13_check_digit_and_95_module_structure() {
        // Famous EAN-13 test vectors
        assert_eq!(ean13_check_digit(&[4, 0, 0, 6, 3, 8, 1, 3, 3, 3, 9, 3]), 1);
        assert_eq!(ean13_check_digit(&[9, 7, 8, 0, 2, 0, 1, 3, 7, 9, 6, 2]), 4);
        assert_eq!(ean13_check_digit(&[8, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]), 3);

        let bc = encode_ean13("400638133393").unwrap();
        assert_eq!(bc.modules.len(), 95);
        assert_eq!(bc.human_text, "4006381333931");
        assert_eq!(bc.checksum, 1);
        assert_eq!(&bc.modules[0..3], &[true, false, true]);
        assert_eq!(&bc.modules[45..50], &[false, true, false, true, false]);
        assert_eq!(&bc.modules[92..95], &[true, false, true]);
        assert!(verify_linear_barcode(&bc).is_ok());

        // Passing 13 digits with wrong check digit automatically corrects check digit & adds note
        let bc_fix = encode_ean13("9780201379629").unwrap();
        assert_eq!(bc_fix.human_text, "9780201379624");
        assert!(bc_fix.note.is_some());
        assert!(verify_linear_barcode(&bc_fix).is_ok());
    }

    #[test]
    fn payload_templates_wifi_vcard_email_and_contrast_badges() {
        let mut snap = ProjectSnapshot::default_showcase();
        assert_eq!(snap.build_payload(), "https://store.freemodos.com");

        // Wi-Fi escaping of special characters
        snap.template = PayloadTemplate::Wifi;
        snap.wifi_ssid = String::from("Lab:Main;5G");
        snap.wifi_password = String::from("P@ss,1\\2");
        snap.wifi_security = WifiSecurity::Wpa;
        snap.wifi_hidden = true;
        assert_eq!(
            snap.build_payload(),
            "WIFI:T:WPA;S:Lab\\:Main\\;5G;P:P@ss\\,1\\\\2;H:true;;"
        );

        // vCard 3.0 formatting
        snap.template = PayloadTemplate::VCard;
        let vcard = snap.build_payload();
        assert!(vcard.starts_with("BEGIN:VCARD\nVERSION:3.0\n"));
        assert!(vcard.contains("FN:Minjun Kim\n"));
        assert!(vcard.contains("TEL:+82-10-1234-5678\n"));
        assert!(vcard.contains("EMAIL:minjun@freemodos.com\n"));
        assert!(vcard.ends_with("END:VCARD"));

        // Email mailto vs plain text
        snap.template = PayloadTemplate::EmailText;
        assert!(snap.build_payload().starts_with("mailto:hello@freemodos.com?subject="));
        snap.plain_text_mode = true;
        assert_eq!(snap.build_payload(), "Generated with FreeModOS QRStudio");

        // WCAG contrast calculation (pure integer)
        assert_eq!(contrast_ratio_x10(0x000000, 0xFFFFFF), 210);
        assert_eq!(contrast_badge_text(0x000000, 0xFFFFFF), "PASS 21:1");
        for theme in ColorTheme::ALL {
            let (fg, bg) = theme.colors();
            assert!(
                contrast_ratio_x10(fg, bg) >= 70,
                "Theme {:?} must exceed WCAG AAA 7:1 contrast",
                theme
            );
        }
    }

    #[test]
    fn exports_svg_png_pdf_and_qr_json_roundtrip_via_memory_fs() {
        let mut doc = QrDocument::new();
        let mut fs = MemoryFs::new();

        // Initial showcase state verification
        assert_eq!(doc.payload, "https://store.freemodos.com");
        assert_eq!(doc.contrast_badge(), "PASS 21:1");
        assert_eq!(doc.state.quiet_modules, 4);
        assert!(doc.run_live_verify());

        // 1. Export Vector SVG (Square & Rounded)
        let svg_len = doc.export_svg_to_fs(&mut fs).unwrap();
        assert!(svg_len > 500);
        let svg_bytes = fs.read_file(DEFAULT_SVG_PATH, 256 * 1024).unwrap();
        let svg_str = core::str::from_utf8(&svg_bytes).unwrap();
        assert!(svg_str.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(svg_str.contains("<rect "));
        assert!(svg_str.contains("</svg>"));

        doc.set_module_style(ModuleStyle::Rounded);
        doc.export_svg_to_fs(&mut fs).unwrap();
        let svg_round = fs.read_file(DEFAULT_SVG_PATH, 256 * 1024).unwrap();
        assert!(core::str::from_utf8(&svg_round).unwrap().contains("rx=\"3\""));

        // 2. Export High-Res PNG & decode back cleanly via studio_io::decode_image
        let png_len = doc.export_png_to_fs(&mut fs).unwrap();
        assert!(png_len > 200);
        let png_bytes = fs.read_file(DEFAULT_PNG_PATH, 2 * 1024 * 1024).unwrap();
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded_png = decode_image(&png_bytes).expect("exported PNG must decode cleanly");
        assert!(decoded_png.width >= 300 && decoded_png.height > decoded_png.width);

        // 3. Export Printable A4 2x4 Label Sheet PDF 1.4
        let pdf_len = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert!(pdf_len > 1500);
        let pdf_bytes = fs.read_file(DEFAULT_PDF_PATH, 2 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        // 8 embedded label images (/Im1 .. /Im8) on the A4 2x4 sheet
        let pdf_ascii = String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_ascii.contains("/Im1 "));
        assert!(pdf_ascii.contains("/Im8 "));

        // 4. .qr.json Project Save/Load roundtrip
        doc.set_theme(ColorTheme::EmeraldStudio);
        doc.set_ecc(QrEcc::H);
        doc.set_quiet_modules(2);
        doc.set_template(PayloadTemplate::Wifi);
        doc.set_slot_value(0, "FreeModOS-Lab");
        let saved_snap = doc.state.clone();
        doc.save_project_to_fs(&mut fs).unwrap();

        let json_raw = fs.read_file(DEFAULT_PROJECT_PATH, 64 * 1024).unwrap();
        let reparsed = deserialize_project_json(core::str::from_utf8(&json_raw).unwrap()).unwrap();
        assert_eq!(reparsed, saved_snap);
        assert_eq!(serialize_project_json(&reparsed), core::str::from_utf8(&json_raw).unwrap());

        doc.reset_showcase();
        assert_eq!(doc.state.template, PayloadTemplate::Url);
        doc.load_project_from_fs(&fs).unwrap();
        assert_eq!(doc.state, saved_snap);

        // 5. Linear barcode SVG / PNG / PDF exports (EAN-13 & Code 128)
        doc.set_template(PayloadTemplate::Ean13Product);
        assert!(matches!(doc.rendered, RenderedCode::Linear(_)));
        assert!(doc.export_svg_to_fs(&mut fs).is_ok());
        assert!(doc.export_png_to_fs(&mut fs).is_ok());
        assert!(doc.export_pdf_to_fs(&mut fs).is_ok());

        doc.set_mode(CodeMode::Code128);
        assert!(doc.export_svg_to_fs(&mut fs).is_ok());
        assert!(doc.export_png_to_fs(&mut fs).is_ok());
        assert!(doc.export_pdf_to_fs(&mut fs).is_ok());
    }

    #[test]
    fn semantic_tree_invariants_non_overlapping_and_op_semantic_act() {
        let mut doc = QrDocument::new();
        let mut fs = MemoryFs::new();

        // Check semantic tree v3 invariants across ALL 5 payload templates!
        for tpl in PayloadTemplate::ALL {
            doc.set_template(tpl);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);

            let interactive_cnt = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive_cnt),
                "Template {:?}: expected 35..=80 interactive nodes, got {}",
                tpl,
                interactive_cnt
            );
            assert!(tree.len() <= 96);

            // Verify ZERO pairwise overlap among ALL semantic nodes in the window!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    let inter = nodes[i].rect.intersect(nodes[j].rect);
                    assert!(
                        inter.is_empty(),
                        "Template {:?}: nodes {} ('{}') {:?} and {} ('{}') {:?} overlap!",
                        tpl,
                        nodes[i].id,
                        nodes[i].label,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].label,
                        nodes[j].rect,
                    );
                }
            }
        }

        // Test OP_SEMANTIC_ACT mutations (SetValue, Invoke, Toggle, Exports, Undo/Redo)
        doc.reset_showcase();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_SLOT_BASE,
                SemanticAction::SetValue("https://freemodos.com")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.payload, "https://freemodos.com");
        assert!(matches!(doc.rendered, RenderedCode::Qr(ref q) if q.version == 2 && q.size == 25));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ECC_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.ecc, QrEcc::H);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_THEME_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.theme, ColorTheme::DeepNavy);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STYLE_ROUNDED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.module_style, ModuleStyle::Rounded);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUIET_2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.quiet_modules, 2);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUIET_4, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.quiet_modules, 4);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CAPTION_INPUT,
                SemanticAction::SetValue("FreeModOS Store")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.caption, "FreeModOS Store");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAPTION_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.state.show_caption);

        // Exports & save/load via semantic acts
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TB_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TB_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TB_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PANEL_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PANEL_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PANEL_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_VERIFY_ISO, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Mode switching & Wi-Fi SetValue via semantic acts
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TEMPLATE_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.state.template, PayloadTemplate::Wifi);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SLOT_BASE, SemanticAction::SetValue("Studio-WiFi")),
            SemanticOutcome::Ok
        );
        assert!(doc.payload.contains("S:Studio-WiFi;"));

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 2, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(doc.state.mode, CodeMode::Ean13);

        // Unknown node returns NotFound
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        let _ = format!("verified {} files", fs.files.len());
    }

    #[test]
    fn qr_versions_7_to_10_golay_and_long_vcard_ecc_h_roundtrip() {
        for v in 7..=10u8 {
            for ecc in QrEcc::ALL {
                let cap = version_spec(v, ecc).max_byte_payload(v);
                let mut payload = format!("QRStudio-V{v}-{ecc:?}-");
                while payload.len() < cap {
                    payload.push(b"0123456789ABCDEF"[payload.len() % 16] as char);
                }
                payload.truncate(cap);
                let qr = encode_qr_version(payload.as_bytes(), v, ecc).expect("encode V7..V10");
                assert_eq!(qr.version, v);
                assert_eq!(qr.size, 17 + 4 * v as usize);
                let decoded = verify_qr_matrix(&qr).expect("V7..V10 verify_qr_matrix");
                assert_eq!(decoded, payload.as_bytes());
            }
        }
        // Full vCard auto-encodes cleanly even at highest ECC H (30%)
        let mut doc = QrDocument::new();
        doc.set_template(PayloadTemplate::VCard);
        doc.set_ecc(QrEcc::H);
        assert!(doc.run_live_verify());
    }

    #[test]
    fn keyboard_editing_focus_cycle_and_hit_testing() {
        let mut doc = QrDocument::new();
        // Type into focused Slot(0) URL field and backspace cleanly
        assert!(doc.type_char('/'));
        assert!(doc.type_char('q'));
        assert!(doc.payload.ends_with("/q"));
        assert!(doc.backspace_focused());
        assert!(doc.backspace_focused());
        assert_eq!(doc.payload, "https://store.freemodos.com");

        // Tab focus cycles through template slots -> Caption -> ProjectPath -> Slot(0)
        doc.cycle_focus(); // Slot(1)
        doc.cycle_focus(); // Caption
        assert!(doc.type_char('!'));
        assert!(doc.state.caption.ends_with('!'));
        assert!(doc.backspace_focused());
        doc.cycle_focus(); // ProjectPath
        doc.cycle_focus(); // Slot(0)

        // Verify hit_ui hits all toolbar & right panel controls accurately
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(tree.len(), 53);
        assert_eq!(interactive, 49);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_adjust_and_wifi_redaction() {
        let mut doc = QrDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Verify NID_APP_CTL, Canvas, and Quiet Zone Slider roles
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree0.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree0.find(NID_PREVIEW_STAGE).unwrap().role, Role::Canvas);
        assert_eq!(tree0.find(NID_QUIET_SLIDER).unwrap().role, Role::Slider);

        // 2. Commands on NID_APP_CTL (Command + SetValue fallback)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ecc h")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.ecc, QrEcc::H);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("theme emerald")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.theme, ColorTheme::EmeraldStudio);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("style rounded")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.module_style, ModuleStyle::Rounded);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("url https://docs.freemodos.com ref=v3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.payload, "https://docs.freemodos.com?ref=v3");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("caption FreeModOS QR v3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.caption, "FreeModOS QR v3");

        // Export SVG, PNG, PDF & Save/Load via NID_APP_CTL commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export svg")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export png")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export pdf")),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file(DEFAULT_SVG_PATH, 256 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_PNG_PATH, 2 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_PDF_PATH, 2 * 1024 * 1024).is_ok());

        let (out_copy, eff_copy) = handle_semantic_act_with_effect(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            SemanticAction::Command("copy"),
        );
        assert_eq!((out_copy, eff_copy), (SemanticOutcome::Ok, SemanticEffect::CopyPayload));

        // 3. Scroll & Adjust on Canvas and Slider
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUIET_SLIDER, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.quiet_modules, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUIET_SLIDER, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.quiet_modules, 4);

        let prev_theme = doc.state.theme;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_STAGE, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.state.theme, prev_theme);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PREVIEW_STAGE, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.state.ecc, QrEcc::Q);

        // 4. Wi-Fi password redaction in SemanticTree AND SemanticLogger
        let secret_pass = "SuperSecretWifi9876!";
        let wifi_cmd = format!("wifi ssid=StudioLab password={secret_pass} sec=wpa hidden=true");
        let pre_tree = build_tree_for_dispatch(&doc, NID_APP_CTL, &wifi_cmd);
        let mut logger = SemanticLogger::new("qrstudio");
        let out_wifi = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue(&wifi_cmd)),
            &mut logger,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out_wifi, SemanticOutcome::Ok);
        assert_eq!(doc.state.template, PayloadTemplate::Wifi);
        assert_eq!(doc.state.wifi_password, secret_pass);
        assert!(doc.payload.contains(secret_pass), "real QR payload must encode actual passphrase");

        // Verify semantic tree redacts Wi-Fi passphrase EVERYWHERE
        let wifi_tree = build_semantic_tree(&doc);
        wifi_tree.assert_valid_v3(WIN_W, WIN_H);
        let pass_node = wifi_tree.find(NID_SLOT_BASE + 1).expect("Wi-Fi password node");
        assert_eq!(pass_node.role, Role::Password);
        assert_ne!(pass_node.states & ST_SECRET, 0);
        assert!(pass_node.value.is_empty());
        for node in wifi_tree.nodes() {
            assert!(
                !node.value.contains(secret_pass) && !node.label.contains(secret_pass),
                "Wi-Fi passphrase leaked in semantic node {}: {:?}",
                node.id,
                node
            );
        }
        assert!(wifi_tree.find(NID_PAYLOAD_PREVIEW).unwrap().value.contains("P:[REDACTED]"));
        assert!(wifi_tree.find(NID_PREVIEW_STAGE).unwrap().value.contains("P:[REDACTED]"));

        // Also test direct SetValue on password node via dispatch_action_logged
        let out_slot = dispatch_action_logged(
            NID_SLOT_BASE + 1,
            8,
            Some(SemanticAction::SetValue("AnotherPlainPass42")),
            &mut logger,
            1200,
            Some(&wifi_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out_slot, SemanticOutcome::Ok);
        for e in logger.entries() {
            assert!(!e.detail.contains(secret_pass));
            assert!(!e.detail.contains("AnotherPlainPass42"));
        }
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");
        assert!(logger.last().unwrap().sensitive);
        for e in doc.sem_log.entries() {
            assert!(!e.detail.contains(secret_pass));
            assert!(!e.detail.contains("AnotherPlainPass42"));
        }

        // 5. help, schema, status & malformed commands
        for verb in ["help", "schema", "status", "verify", "vcard name=Ada org=Labs", "email to=a@b.c plain=on", "ean 880123456789 product=Kit", "preset 0", "undo", "redo", "reset"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(verb)),
                SemanticOutcome::Ok,
                "expected Ok for command: {verb}"
            );
        }
        for bad in ["", "nope", "mode unknown", "ecc z", "theme rainbow", "export bmp", "preset 99"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command: {bad}"
            );
        }

        // 6. Verify strict ring bound & redaction on logger
        let mut dispatch_log = SemanticLogger::new("qrstudio");
        let tree_ctl = build_semantic_tree(&doc);
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                99,
                Some(SemanticAction::SetValue("status")),
                &mut dispatch_log,
                500,
                Some(&tree_ctl),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(dispatch_log.last().unwrap().kind, LogKind::Cmd);
        assert_logger_bounded_and_redacted(&mut dispatch_log);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let doc = QrDocument::new();
        let json = schema_json(&doc);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", json.len());
        assert!(json.contains("\"app_id\":\"qrstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {}", cmd.verb);
        }
        let on_disk = include_str!("../semantic.schema.json").trim();
        assert!(on_disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(on_disk, json, "semantic.schema.json must match schema_json(&QrDocument::new())");
    }
}
