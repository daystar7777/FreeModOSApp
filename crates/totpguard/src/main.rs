//! TotpGuard — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! offline 2FA TOTP/HOTP authenticator vault (Authy / 2FAS / Ente Auth style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod crypto;
mod layout;
mod model;
mod otp;
mod qr;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = model::VaultDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, Role, SemanticAction, SemanticOutcome, CAP_COMMAND,
        CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SECRET,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::crypto::{
        chacha20_xor, decrypt_vault_bytes, encrypt_vault_bytes, sha1, sha256, zeroize_bytes,
        zeroize_string, DEFAULT_KDF_ITERS,
    };
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        DEFAULT_INVENTORY_PATH, DEFAULT_VAULT_PATH, INITIAL_EPOCH_SECS, VaultDoc,
    };
    use crate::otp::{
        base32_decode, base32_encode, build_otpauth_uri, format_otp_raw, hotp, parse_otpauth_uri,
        totp, totp_remaining_secs, HashAlgo, OtpType,
    };
    use crate::qr::{encode_qr, format_info_bits_l, rs_compute_remainder, version_info_bits};
    use crate::semantic::{
        build_semantic_tree, dispatch_logged, handle_semantic_act, schema_json, COMMANDS,
        NID_ACCOUNT_BASE, NID_ACCOUNT_LIST, NID_ADD_ACCOUNT, NID_APP_CTL, NID_CAT_CLOUD,
        NID_COPY_CODE, NID_COUNTER_OR_NEXT, NID_DEL_ACCOUNT, NID_DUP_ACCOUNT, NID_EDIT_ACCOUNT,
        NID_EDIT_ISSUER, NID_EDIT_SECRET, NID_EXPORT_JSON, NID_GEN_SEED, NID_IMPORT_URI,
        NID_LOAD_VAULT, NID_LOCK_UNLOCK, NID_PASS_INPUT, NID_REDO, NID_SAVE_VAULT,
        NID_SEARCH_INPUT, NID_SHOW_QR, NID_STEP_30S, NID_UNDO, NID_UNLOCK_MAIN,
    };

    fn to_hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            use core::fmt::Write as _;
            let _ = write!(s, "{:02x}", b);
        }
        s
    }

    #[test]
    fn sha1_sha256_and_chacha20_rfc8439_test_vectors() {
        // FIPS 180-4 SHA-1 vectors
        assert_eq!(to_hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(to_hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            to_hex(&sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );

        // FIPS 180-4 SHA-256 vectors
        assert_eq!(
            to_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // RFC 8439 Section 2.4.2 ChaCha20 encryption test vector
        let mut key = [0u8; 32];
        for i in 0..32 {
            key[i] = i as u8;
        }
        let nonce: [u8; 12] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4a, 0x00, 0x00, 0x00, 0x00];
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let mut buf = pt.to_vec();
        chacha20_xor(&key, 1, &nonce, &mut buf);
        let expected_hex = concat!(
            "6e2e359a2568f98041ba0728dd0d6981",
            "e97e7aec1d4360c20a27afccfd9fae0b",
            "f91b65c5524733ab8f593dabcd62b357",
            "1639d624e65152ab8f530c359f0861d8",
            "07ca0dbf500d6a6156a38e088a22b65e",
            "52bc514d16ccf806818ce91ab7793736",
            "5af90bbf74a35be6b40b8eedf2785e42",
            "874d"
        );
        assert_eq!(to_hex(&buf), expected_hex);

        // Decrypt back
        chacha20_xor(&key, 1, &nonce, &mut buf);
        assert_eq!(buf.as_slice(), pt.as_slice());
    }

    #[test]
    fn rfc4226_appendix_d_hotp_sha1_official_vectors() {
        let secret = b"12345678901234567890";
        let expected: [u32; 10] = [
            755224, 287082, 359152, 969429, 338314,
            254676, 287922, 162583, 399871, 520489,
        ];
        for (counter, &exp) in expected.iter().enumerate() {
            assert_eq!(
                hotp(secret, counter as u64, HashAlgo::Sha1, 6),
                exp,
                "RFC 4226 HOTP mismatch at counter {counter}"
            );
        }
    }

    #[test]
    fn rfc6238_appendix_b_totp_sha1_and_sha256_official_vectors() {
        let secret_sha1 = b"12345678901234567890";
        let secret_sha256 = b"12345678901234567890123456789012";
        let cases: &[(u64, &str, &str)] = &[
            (59, "94287082", "46119246"),
            (1_111_111_109, "07081804", "68084774"),
            (1_111_111_111, "14050471", "67062674"),
            (1_234_567_890, "89005924", "91819424"),
            (2_000_000_000, "69279037", "90698825"),
            (20_000_000_000, "65353130", "77737706"),
        ];
        for &(t, exp_sha1, exp_sha256) in cases {
            let got1 = format_otp_raw(totp(secret_sha1, t, 30, HashAlgo::Sha1, 8), 8);
            let got256 = format_otp_raw(totp(secret_sha256, t, 30, HashAlgo::Sha256, 8), 8);
            assert_eq!(got1, exp_sha1, "RFC 6238 SHA1 mismatch at t={t}");
            assert_eq!(got256, exp_sha256, "RFC 6238 SHA256 mismatch at t={t}");
        }
        assert_eq!(totp_remaining_secs(INITIAL_EPOCH_SECS, 30), 19);
    }

    #[test]
    fn rfc4648_base32_roundtrip_and_validation() {
        let vectors: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"f", "MY======"),
            (b"fo", "MZXQ===="),
            (b"foo", "MZXW6==="),
            (b"foob", "MZXW6YQ="),
            (b"fooba", "MZXW6YTB"),
            (b"foobar", "MZXW6YTBOI======"),
        ];
        for &(raw, enc) in vectors {
            assert_eq!(base32_encode(raw, true), enc);
            assert_eq!(base32_decode(enc).unwrap(), raw);
        }
        // Lowercase + spaces/hyphens + unpadded
        assert_eq!(
            base32_decode("jbsw-y3dp ehpk 3pxp").unwrap(),
            b"Hello!\xde\xad\xbe\xef"
        );
        // Reject invalid characters
        assert!(base32_decode("JBSW1890").is_err());
    }

    #[test]
    fn otpauth_uri_parse_and_generate_roundtrip() {
        let uri = "otpauth://totp/Acme%20Corp:alice@acme.io?secret=JBSWY3DPEHPK3PXP&issuer=Acme%20Corp&algorithm=SHA256&digits=8&period=60";
        let p = parse_otpauth_uri(uri).unwrap();
        assert_eq!(p.otp_type, OtpType::Totp);
        assert_eq!(p.issuer, "Acme Corp");
        assert_eq!(p.account, "alice@acme.io");
        assert_eq!(p.algo, HashAlgo::Sha256);
        assert_eq!(p.digits, 8);
        assert_eq!(p.period, 60);
        assert_eq!(base32_encode(&p.secret, false), "JBSWY3DPEHPK3PXP");

        let rebuilt = build_otpauth_uri(
            p.otp_type,
            &p.issuer,
            &p.account,
            &p.secret,
            p.algo,
            p.digits,
            p.period,
            p.counter,
        );
        let p2 = parse_otpauth_uri(&rebuilt).unwrap();
        assert_eq!(p, p2);

        // HOTP variant
        let hotp_uri = "otpauth://hotp/SSH%20Key:root@box?secret=GEZDGNBVGY3TQOJQ&counter=7";
        let ph = parse_otpauth_uri(hotp_uri).unwrap();
        assert_eq!(ph.otp_type, OtpType::Hotp);
        assert_eq!(ph.counter, 7);
        assert_eq!(ph.issuer, "SSH Key");
    }

    #[test]
    fn qr_reed_solomon_and_demo_account_matrices() {
        // Known ISO/IEC 18004 format/version BCH vectors
        assert_eq!(format_info_bits_l(0), 0x77C4);
        assert_eq!(version_info_bits(7), 0x07C94);

        // ISO/IEC 18004 Version 1-M standard example check on RS(10): data [32,91,11,120,209,114,220,77,67,64,236,17,236,17,236,17]
        let rs_sample = [32u8, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        let ec = rs_compute_remainder(&rs_sample, 10);
        assert_eq!(ec, [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);

        // Compact URI fits Version 3..=5 cleanly
        let compact = encode_qr(b"otpauth://totp/GitHub:dev@os?secret=JBSWY3DPEHPK3PXP").unwrap();
        assert!((2..=4).contains(&compact.version), "got v{}", compact.version);
        assert_eq!(compact.size, (compact.version as usize) * 4 + 17);
        // Verify top-left 7x7 finder outer ring and center 3x3 are dark
        for i in 0..7 {
            assert!(compact.get(i, 0));
            assert!(compact.get(i, 6));
            assert!(compact.get(0, i));
            assert!(compact.get(6, i));
        }
        assert!(compact.get(3, 3));
        assert!(!compact.get(1, 1));

        // All 6 preloaded demo accounts produce valid QR matrices
        let doc = VaultDoc::new();
        assert_eq!(doc.accounts.len(), 6);
        for acc in &doc.accounts {
            let m = acc.build_qr_matrix().expect("demo account must encode to QR");
            assert!(m.version >= 2 && m.version <= 7);
            assert_eq!(m.modules.len(), m.size * m.size);
        }
    }

    #[test]
    fn encrypted_vault_roundtrip_tamper_detection_and_zeroization() {
        let pt = b"sensitive-totp-vault-payload";
        let salt = [0x11u8; 16];
        let nonce = [0x22u8; 12];
        let blob = encrypt_vault_bytes(pt, b"correct-horse", salt, nonce, 1, DEFAULT_KDF_ITERS);
        assert_eq!(&blob[..4], b"TGV1");

        // Correct passphrase decrypts identically
        let (dec, flags) = decrypt_vault_bytes(&blob, b"correct-horse").unwrap();
        assert_eq!(dec, pt);
        assert_eq!(flags, 1);

        // Wrong passphrase rejected by HMAC-SHA256
        assert!(decrypt_vault_bytes(&blob, b"wrong-horse").is_err());

        // Single-bit tamper in header, ciphertext, or tag rejected
        for idx in [4usize, 12, 46, blob.len() - 1] {
            let mut bad = blob.clone();
            bad[idx] ^= 0x01;
            assert!(
                decrypt_vault_bytes(&bad, b"correct-horse").is_err(),
                "tamper at byte {idx} was not detected"
            );
        }

        // Volatile zeroization actually clears buffers
        let mut sec_buf = *b"JBSWY3DPEHPK3PXP";
        zeroize_bytes(&mut sec_buf);
        assert!(sec_buf.iter().all(|&b| b == 0));
        let mut pass = String::from("SuperSecretMasterPass");
        zeroize_string(&mut pass);
        assert!(pass.is_empty());
    }

    #[test]
    fn zero_leak_discipline_across_semantic_tree_locked_state_and_redacted_export() {
        let mut doc = VaultDoc::new();
        let mut fs = MemoryFs::new();

        // Collect all canonical Base32 seeds of the 6 demo accounts + an injected secret & passphrase
        let mut forbidden: Vec<String> = doc
            .accounts
            .iter()
            .map(|a| base32_encode(a.secret_bytes(), false))
            .collect();
        let injected_seed = "ONSWG4TFOQ2TMNRA";
        let injected_pass = "UltraSecretPass2026!";
        forbidden.push(String::from(injected_seed));
        forbidden.push(String::from(injected_pass));

        // Inject passphrase & seed via semantic SetValue
        let (out1, _) = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_PASS_INPUT,
            SemanticAction::SetValue(injected_pass),
            100,
        );
        assert_eq!(out1, SemanticOutcome::Ok);
        let (out2, _) = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_EDIT_SECRET,
            SemanticAction::SetValue(injected_seed),
            100,
        );
        assert_eq!(out2, SemanticOutcome::Ok);

        // Check unlocked semantic tree v3 invariants + ZERO leaks
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let pass_node = tree.find(NID_PASS_INPUT).unwrap();
        assert_eq!(pass_node.role, Role::Password);
        assert_ne!(pass_node.states & ST_SECRET, 0);
        assert!(pass_node.value.is_empty());

        let seed_node = tree.find(NID_EDIT_SECRET).unwrap();
        assert_eq!(seed_node.role, Role::Password);
        assert_ne!(seed_node.states & ST_SECRET, 0);
        assert!(seed_node.value.is_empty());

        for node in tree.nodes() {
            for secret in &forbidden {
                assert!(
                    !node.label.contains(secret.as_str()) && !node.value.contains(secret.as_str()),
                    "SECRET LEAK in semantic node {}: {:?} / {:?}",
                    node.id,
                    node.label,
                    node.value
                );
            }
        }
        for secret in &forbidden {
            assert!(!doc.status.contains(secret.as_str()), "SECRET LEAK in status bar");
        }

        // Export redacted inventory JSON -> ZERO secrets, ZERO otpauth URIs!
        doc.export_redacted_inventory_to_fs(&mut fs).unwrap();
        let inv_bytes = fs.read_file(DEFAULT_INVENTORY_PATH, 64 * 1024).unwrap();
        let inv = core::str::from_utf8(&inv_bytes).unwrap();
        assert!(inv.contains("\"GitHub Dev\""));
        assert!(inv.contains("\"secrets_included\": false"));
        assert!(!inv.contains("otpauth://"));
        for secret in &forbidden {
            assert!(!inv.contains(secret.as_str()), "SECRET LEAK in redacted inventory JSON");
        }

        // Save encrypted vault -> verify disk file contains NO raw plaintext issuer or secret
        doc.save_vault_to_fs(&mut fs, 12345).unwrap();
        let enc_bytes = fs.read_file(DEFAULT_VAULT_PATH, 64 * 1024).unwrap();
        assert_eq!(&enc_bytes[..4], b"TGV1");
        assert!(!enc_bytes.windows(10).any(|w| w == b"GitHub Dev"));

        // Lock vault -> plaintext accounts cleared, QR hidden, codes hidden, passphrase zeroized!
        doc.toggle_show_qr();
        assert!(doc.show_qr);
        doc.lock_vault(999);
        assert!(doc.locked);
        assert!(doc.accounts.is_empty());
        assert!(!doc.show_qr);
        assert!(doc.cached_qr.is_none());
        assert!(doc.passphrase_input.is_empty());
        assert!(doc.form_secret_input.is_empty());

        let locked_tree = build_semantic_tree(&doc);
        locked_tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(locked_tree.find(NID_ACCOUNT_BASE).is_none());
        assert!(locked_tree.find(NID_SHOW_QR).is_none());
        assert!(locked_tree.find(NID_UNLOCK_MAIN).is_some());

        // Wrong passphrase must fail unlock
        let _ = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_PASS_INPUT,
            SemanticAction::SetValue("WrongPass!"),
            100,
        );
        assert!(doc.unlock_vault().is_err());
        assert!(doc.locked);

        // Correct passphrase unlocks and restores all 6 accounts
        let _ = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_PASS_INPUT,
            SemanticAction::SetValue(injected_pass),
            100,
        );
        assert!(doc.unlock_vault().is_ok());
        assert!(!doc.locked);
        assert_eq!(doc.accounts.len(), 6);
    }

    #[test]
    fn semantic_tree_bounds_non_overlap_and_full_action_workflow() {
        let mut doc = VaultDoc::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive controls {interactive_count} outside 35..=80"
        );
        assert!(tree.len() <= 120);

        // Strictly non-overlapping semantic rects across ALL non-parent-child pairs
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                if nodes[i].parent_id == nodes[j].id || nodes[j].parent_id == nodes[i].id {
                    continue;
                }
                let inter = nodes[i].rect.intersect(nodes[j].rect);
                assert!(
                    inter.is_empty(),
                    "Semantic rect overlap between {} ('{}' {:?}) and {} ('{}' {:?})",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect,
                );
            }
        }

        // Copy code changes clipboard payload
        let code_before = doc.selected_account().unwrap().raw_code(doc.unix_secs);
        let (out, copied) = handle_semantic_act(&mut doc, &mut fs, NID_COPY_CODE, SemanticAction::Invoke, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(copied.as_deref(), Some(code_before.as_str()));

        // Step +30s rotates TOTP code
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_STEP_30S, SemanticAction::Invoke, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        let code_after = doc.selected_account().unwrap().raw_code(doc.unix_secs);
        assert_ne!(code_before, code_after);

        // Toggle Show QR on & off
        assert!(!doc.show_qr);
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_SHOW_QR, SemanticAction::Toggle, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(doc.show_qr && doc.cached_qr.is_some());
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_SHOW_QR, SemanticAction::Toggle, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!doc.show_qr);

        // Select HOTP Tailscale Admin (row 5) and increment counter
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_ACCOUNT_BASE + 5, SemanticAction::Select, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.selected_account().unwrap().issuer, "Tailscale Admin");
        let hotp_before = doc.selected_account().unwrap().raw_code(doc.unix_secs);
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_COUNTER_OR_NEXT, SemanticAction::Invoke, 1);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.selected_account().unwrap().counter, 2);
        assert_ne!(hotp_before, doc.selected_account().unwrap().raw_code(doc.unix_secs));

        // Add via otpauth:// import
        let _ = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_EDIT_SECRET,
            SemanticAction::SetValue("otpauth://totp/Stripe:billing@fmos.org?secret=JBSWY3DPEHPK3PXP&algorithm=SHA256&digits=8&period=30"),
            2,
        );
        let (out, _) = handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_URI, SemanticAction::Invoke, 2);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.accounts.len(), 7);
        assert_eq!(doc.selected_account().unwrap().issuer, "Stripe");

        // Duplicate, Delete, Undo, Redo
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_DUP_ACCOUNT, SemanticAction::Invoke, 3);
        assert_eq!(doc.accounts.len(), 8);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_DEL_ACCOUNT, SemanticAction::Invoke, 4);
        assert_eq!(doc.accounts.len(), 7);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke, 5);
        assert_eq!(doc.accounts.len(), 8);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke, 6);
        assert_eq!(doc.accounts.len(), 7);

        // Add via form + Gen Seed
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_EDIT_ISSUER, SemanticAction::SetValue("Linear"), 7);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_EDIT_ACCOUNT, SemanticAction::SetValue("eng@fmos.dev"), 7);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_GEN_SEED, SemanticAction::Invoke, 7);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_ADD_ACCOUNT, SemanticAction::Invoke, 7);
        assert_eq!(doc.accounts.len(), 8);

        // Filter & Search (Tailscale Admin set form_category=Cloud, so Stripe & Linear were also Cloud -> 5 Cloud accounts)
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_CAT_CLOUD, SemanticAction::Invoke, 8);
        assert_eq!(doc.filtered_indices().len(), 5);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_SEARCH_INPUT, SemanticAction::SetValue("aws"), 8);
        assert_eq!(doc.filtered_indices().len(), 1);

        // Clear search, paginate list (>6 accounts), update account, and verify 16-level undo cap
        let _ = handle_semantic_act(&mut doc, &mut fs, crate::semantic::NID_CLEAR_SEARCH, SemanticAction::Invoke, 8);
        let _ = handle_semantic_act(&mut doc, &mut fs, crate::semantic::NID_CAT_ALL, SemanticAction::Invoke, 8);
        assert_eq!(doc.filtered_indices().len(), 8);
        let _ = handle_semantic_act(&mut doc, &mut fs, crate::semantic::NID_LIST_NEXT, SemanticAction::Invoke, 8);
        assert_eq!(doc.list_scroll, 1);
        let _ = handle_semantic_act(&mut doc, &mut fs, crate::semantic::NID_LIST_PREV, SemanticAction::Invoke, 8);
        assert_eq!(doc.list_scroll, 0);

        // Save, lock, unlock, reload from disk
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_SAVE_VAULT, SemanticAction::Invoke, 9);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_JSON, SemanticAction::Invoke, 9);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_LOCK_UNLOCK, SemanticAction::Invoke, 10);
        assert!(doc.locked);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_UNLOCK_MAIN, SemanticAction::Invoke, 11);
        assert!(!doc.locked);
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_LOAD_VAULT, SemanticAction::Invoke, 12);
        assert_eq!(doc.accounts.len(), 8);
    }

    #[test]
    fn undo_redo_depth_16_and_layout_hit_testing() {
        use crate::layout::{self, UiTarget};
        use crate::model::MAX_UNDO;

        let mut doc = VaultDoc::new();
        for _ in 0..20 {
            doc.duplicate_selected();
        }
        assert_eq!(doc.accounts.len(), 26);

        let mut undo_steps = 0;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO);
        assert_eq!(doc.accounts.len(), 10);

        let mut redo_steps = 0;
        while doc.redo() {
            redo_steps += 1;
        }
        assert_eq!(redo_steps, MAX_UNDO);
        assert_eq!(doc.accounts.len(), 26);

        // Verify pointer hit-testing aligns with unlocked & locked button rects
        let c_copy = layout::copy_code_rect();
        assert_eq!(
            layout::hit_ui(c_copy.left + 4, c_copy.top + 4, false, 6),
            Some(UiTarget::CopyCode)
        );
        assert_eq!(
            layout::hit_ui(c_copy.left + 4, c_copy.top + 4, true, 0),
            None,
            "unlocked buttons must not be hit-testable when vault is locked"
        );
        let c_unlock = layout::unlock_main_rect();
        assert_eq!(
            layout::hit_ui(c_unlock.left + 10, c_unlock.top + 10, true, 0),
            Some(UiTarget::UnlockMain)
        );
    }

    #[test]
    fn semantic_node_count_and_update_account_preserves_secret_when_empty() {
        let mut doc = VaultDoc::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(tree.len(), 54);
        assert_eq!(interactive, 51);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(
            tree.find(NID_APP_CTL).unwrap().states & (CAP_COMMAND | CAP_SET_VALUE),
            0
        );
        assert_eq!(tree.find(NID_ACCOUNT_LIST).unwrap().role, Role::ScrollArea);
        assert_ne!(tree.find(NID_ACCOUNT_LIST).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(NID_ACCOUNT_BASE).unwrap().parent_id,
            NID_ACCOUNT_LIST
        );

        let orig_code = doc.selected_account().unwrap().raw_code(doc.unix_secs);
        let _ = handle_semantic_act(
            &mut doc,
            &mut fs,
            NID_EDIT_ISSUER,
            SemanticAction::SetValue("GitHub Enterprise"),
            1,
        );
        let (out, _) = handle_semantic_act(
            &mut doc,
            &mut fs,
            crate::semantic::NID_UPDATE_ACCOUNT,
            SemanticAction::Invoke,
            1,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.selected_account().unwrap().issuer, "GitHub Enterprise");
        assert_eq!(
            doc.selected_account().unwrap().raw_code(doc.unix_secs),
            orig_code,
            "updating metadata with empty secret box must preserve existing seed"
        );
    }

    #[test]
    fn v3_commands_verify_and_sentinel_secret_zero_leak_in_tree_and_logs() {
        let mut doc = VaultDoc::new();
        let mut fs = MemoryFs::new();

        const SENTINEL_B32: &str = "JBSWY3DPEHPK3PXP";
        const SENTINEL_PASS: &str = "SuperSecretMasterPass!";
        const SENTINEL_RECOVERY: &str = "RCV-9988-7766-ABCD";
        let sentinels = [SENTINEL_B32, SENTINEL_PASS, SENTINEL_RECOVERY, "otpauth://"];

        // 1. Inject sentinels through Role::Password inputs AND NID_APP_CTL commands!
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_PASS_INPUT,
            1,
            Some(SemanticAction::SetValue(SENTINEL_PASS)),
            100,
            10,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_EDIT_SECRET,
            2,
            Some(SemanticAction::SetValue(SENTINEL_B32)),
            200,
            11,
        );
        assert_eq!(o, SemanticOutcome::Ok);

        // Lock & unlock with sentinel passphrase via NID_APP_CTL Command + SetValue fallback
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            3,
            Some(SemanticAction::Command("lock SuperSecretMasterPass!")),
            300,
            12,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert!(doc.locked);
        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);

        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            4,
            Some(SemanticAction::SetValue("unlock SuperSecretMasterPass!")),
            400,
            13,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert!(!doc.locked);

        // Import otpauth:// URI containing sentinel Base32 secret via NID_APP_CTL
        let uri_cmd = format!(
            "import otpauth://totp/SentinelBank:sec@fmos.dev?secret={SENTINEL_B32}&algorithm=SHA1&digits=6&period=30"
        );
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            5,
            Some(SemanticAction::Command(&uri_cmd)),
            1000,
            14,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert_eq!(doc.selected_account().unwrap().issuer, "SentinelBank");

        // Add account with explicit Base32 secret via NID_APP_CTL
        let add_cmd = format!(
            "account.add issuer=KeyVault account=ops@kv.io secret={SENTINEL_B32} type=totp algo=sha256 digits=8 period=30 cat=work"
        );
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            6,
            Some(SemanticAction::Command(&add_cmd)),
            1600,
            15,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert_eq!(doc.selected_account().unwrap().issuer, "KeyVault");

        // Verify valid and invalid TOTP codes via NID_APP_CTL
        let live_code = doc.selected_account().unwrap().raw_code(doc.unix_secs);
        let verify_ok_cmd = format!("verify {live_code} window=1");
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            7,
            Some(SemanticAction::Command(&verify_ok_cmd)),
            2200,
            16,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert!(doc.status.contains("MATCH"));

        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            8,
            Some(SemanticAction::Command("verify 00000000")),
            2800,
            17,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        assert!(doc.status.contains("NO MATCH"));

        // Exercise remaining domain commands & all 8 SemanticAction variants
        for (idx, cmd) in [
            "search github",
            "search.clear",
            "filter cloud",
            "filter all",
            "select 0",
            "scroll down",
            "scroll top",
            "copy",
            "clock.live on",
            "clock.live off",
            "clock.step +30",
            "hotp.next",
            "qr show",
            "qr hide",
            "account.update issuer=\"GitHub Pro\" cat=work",
            "account.dup",
            "account.del",
            "undo",
            "redo",
            "seed.gen",
            "account.new",
            "vault.save",
            "vault.load",
            "export.redacted",
            "help",
            "schema",
            "status",
        ]
        .iter()
        .enumerate()
        {
            let (out, _) = dispatch_logged(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                20 + idx as u32,
                Some(SemanticAction::Command(cmd)),
                3500 + (idx as u64) * 600,
                20 + idx as u64,
            );
            assert_eq!(out, SemanticOutcome::Ok, "totpguard command failed: {cmd}");
        }

        // Scroll & Adjust on NID_ACCOUNT_LIST and NID_STEP_30S
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_ACCOUNT_LIST,
            90,
            Some(SemanticAction::Scroll("down")),
            25_000,
            90,
        );
        assert_eq!(o, SemanticOutcome::Ok);
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_STEP_30S,
            91,
            Some(SemanticAction::Adjust("+15")),
            25_600,
            91,
        );
        assert_eq!(o, SemanticOutcome::Ok);

        // Even a bogus command containing a recovery key / passphrase / Base32 seed MUST redact!
        let bogus_sec = format!("bogus_cmd recovery={SENTINEL_RECOVERY} {SENTINEL_B32}");
        let (o, _) = dispatch_logged(
            &mut doc,
            &mut fs,
            NID_APP_CTL,
            92,
            Some(SemanticAction::Command(&bogus_sec)),
            26_200,
            92,
        );
        assert_eq!(o, SemanticOutcome::Unsupported);

        // Verify ZERO leaks across semantic tree, status bar, schema JSON, AND every log entry!
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let schema = schema_json(&doc);
        let log_summary = doc.sem_log.summary_text();

        for s in sentinels {
            assert!(!doc.status.contains(s), "LEAK in doc.status: {s}");
            assert!(!schema.contains(s), "LEAK in schema_json: {s}");
            assert!(!log_summary.contains(s), "LEAK in sem_log.summary_text: {s}");
            for node in tree.nodes() {
                assert!(
                    !node.label.contains(s) && !node.value.contains(s),
                    "LEAK in semantic node {}: {s}",
                    node.id
                );
            }
            for entry in doc.sem_log.entries() {
                assert!(
                    !entry.verb.contains(s)
                        && !entry.target.contains(s)
                        && !entry.detail.contains(s),
                    "LEAK in sem_log entry {:?}: {s}",
                    entry
                );
            }
        }

        // Verify strict boundedness (<= 64), 500ms coalescing, and generic secret redaction
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_zero_secret_and_matches_artifact() {
        fn validate_json(s: &str) -> Result<(), String> {
            struct P<'a> { b: &'a [u8], i: usize }
            impl<'a> P<'a> {
                fn ws(&mut self) { while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') { self.i += 1; } }
                fn peek(&self) -> Option<u8> { self.b.get(self.i).copied() }
                fn val(&mut self) -> Result<(), String> {
                    self.ws();
                    match self.peek() {
                        Some(b'{') => self.obj(),
                        Some(b'[') => self.arr(),
                        Some(b'"') => self.str(),
                        Some(b'0'..=b'9' | b'-') => self.num(),
                        Some(b't') if self.b[self.i..].starts_with(b"true") => { self.i += 4; Ok(()) }
                        Some(b'f') if self.b[self.i..].starts_with(b"false") => { self.i += 5; Ok(()) }
                        Some(b'n') if self.b[self.i..].starts_with(b"null") => { self.i += 4; Ok(()) }
                        o => Err(format!("unexpected {:?} at {}", o, self.i)),
                    }
                }
                fn obj(&mut self) -> Result<(), String> {
                    self.i += 1; self.ws();
                    if self.peek() == Some(b'}') { self.i += 1; return Ok(()); }
                    loop {
                        self.ws(); self.str()?; self.ws();
                        if self.peek() != Some(b':') { return Err(format!("expected ':' at {}", self.i)); }
                        self.i += 1; self.val()?; self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b'}') => { self.i += 1; return Ok(()); }
                            o => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, o)),
                        }
                    }
                }
                fn arr(&mut self) -> Result<(), String> {
                    self.i += 1; self.ws();
                    if self.peek() == Some(b']') { self.i += 1; return Ok(()); }
                    loop {
                        self.val()?; self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b']') => { self.i += 1; return Ok(()); }
                            o => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, o)),
                        }
                    }
                }
                fn str(&mut self) -> Result<(), String> {
                    if self.peek() != Some(b'"') { return Err(format!("expected '\"' at {}", self.i)); }
                    self.i += 1;
                    while self.i < self.b.len() {
                        match self.b[self.i] {
                            b'"' => { self.i += 1; return Ok(()); }
                            b'\\' => self.i += 2,
                            c if c < 0x20 => return Err(format!("control char {} at {}", c, self.i)),
                            _ => self.i += 1,
                        }
                    }
                    Err(String::from("unterminated string"))
                }
                fn num(&mut self) -> Result<(), String> {
                    if self.peek() == Some(b'-') { self.i += 1; }
                    let s = self.i;
                    while self.i < self.b.len() && self.b[self.i].is_ascii_digit() { self.i += 1; }
                    if self.i == s { return Err(format!("bad number at {}", self.i)); }
                    Ok(())
                }
            }
            let mut p = P { b: s.as_bytes(), i: 0 };
            p.val()?; p.ws();
            if p.i != p.b.len() { return Err(format!("trailing bytes at {}", p.i)); }
            Ok(())
        }

        let doc = VaultDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "totpguard schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("totpguard schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"totpguard\""));
        assert!(!json.contains("JBSWY3DPEHPK3PXP"));
        assert!(!json.contains("otpauth://"));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json(&VaultDoc::new())");
    }
}
