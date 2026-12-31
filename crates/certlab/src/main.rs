//! CertLab — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! X.509/PEM certificate inspector, JWT decoder/HS256 verifier, and SSH/password security auditor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod crypto;
mod engine;
mod export;
mod jwt;
mod layout;
mod semantic;
mod ssh_pwd;
#[cfg(target_os = "none")]
mod ui;
mod x509;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::CertLabDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SECRET,
    };
    use studio_io::{zlib_decompress, FsBackend, MemoryFs};

    use crate::crypto::{
        base64_decode, base64_encode, base64_encode_nopad, base64url_decode, base64url_encode,
        hmac_sha256, md5, sha1, sha256, to_hex_colon_lower, to_hex_lower,
    };
    use crate::engine::{
        CertLabDoc, CertSubView, JwtSubView, Tab, EXPORT_JSON_PATH, EXPORT_MD_PATH,
        EXPORT_PDF_PATH,
    };
    use crate::jwt::{inspect_jwt, sign_hs256_jwt, JwtSigStatus, DEMO_HS256_SECRET};
    use crate::layout::{WIN_H, WIN_W};
    use crate::semantic::{
        build_semantic_tree, build_semantic_tree_for_dispatch, handle_semantic_act, schema_json,
        COMMANDS, NID_CERT_BANNER, NID_CERT_CHECK_EXPIRY, NID_CERT_LOAD, NID_CERT_NEXT,
        NID_CERT_PATH, NID_CERT_PRESET_BASE, NID_CERT_ROW_BASE, NID_CERT_SAVE_PEM, NID_CERT_SCAN,
        NID_CERT_VERIFY_CHAIN, NID_CERT_VIEW_DER, NID_CERT_VIEW_FIELDS, NID_CERT_VIEW_PEM,
        NID_EXPORT_JSON, NID_EXPORT_MD, NID_EXPORT_PDF, NID_JWT_CLAIM_ROW_BASE, NID_JWT_CLAIMS_LIST,
        NID_JWT_DECODE, NID_JWT_HDR_LIST, NID_JWT_HEADER_ROW_BASE, NID_JWT_JSON_SCROLL,
        NID_JWT_PRESET_BASE, NID_JWT_SECRET, NID_JWT_SIGN, NID_JWT_TAMPER, NID_JWT_TOKEN,
        NID_JWT_VIEW_AUDIT, NID_JWT_VIEW_DECODED, NID_PWD_CHECK_BASE, NID_PWD_CLEAR,
        NID_PWD_GEN_STRONG, NID_PWD_INPUT, NID_PWD_LIST, NID_PWD_SAMPLE_STRONG,
        NID_PWD_SAMPLE_WEAK, NID_SSH_GEN, NID_SSH_KEY_INPUT, NID_SSH_LIST, NID_SSH_LOAD_RSA2048,
        NID_SSH_ROW_BASE, NID_SSH_SAVE_PUB, NID_TAB_JWT, NID_TAB_SSH_PWD, NID_TAB_X509,
        NID_WIPE_SECRETS,
    };
    use crate::ssh_pwd::{
        audit_password, generate_demo_ed25519_pubkey, log2_x1000, parse_openssh_pubkey,
        PasswordTier,
    };
    use crate::x509::{
        build_x509_v3_der, parse_x509, CertTemplate, CertValidityStatus, SampleKeySpec,
    };

    #[test]
    fn crypto_sha256_hmac_sha1_md5_and_base64_vectors() {
        // FIPS 180-4 SHA-256 vectors
        assert_eq!(
            to_hex_lower(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex_lower(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            to_hex_lower(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        // RFC 4231 HMAC-SHA256 Test Case 1 & 2
        let key1 = [0x0bu8; 20];
        assert_eq!(
            to_hex_lower(&hmac_sha256(&key1, b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            to_hex_lower(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        // FIPS 180-4 SHA-1 vector ("abc")
        assert_eq!(
            to_hex_lower(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );

        // RFC 1321 MD5 vectors
        assert_eq!(to_hex_lower(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            to_hex_lower(&md5(b"abc")),
            "900150983cd24fb0d6963f7d28e17f72"
        );
        assert_eq!(
            to_hex_lower(&md5(b"message digest")),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );

        // Base64 & Base64url round-trips
        let sample = b"\x00\xFF\x10\x83CertLab-FreeModOS!";
        assert_eq!(base64_decode(&base64_encode(sample)).unwrap(), sample);
        assert_eq!(base64url_decode(&base64url_encode(sample)).unwrap(), sample);
    }

    #[test]
    fn x509_der_generation_parsing_all_builtin_certs_and_fs_roundtrip() {
        let mut doc = CertLabDoc::new();
        assert_eq!(doc.cert_presets.len(), 3);

        // Preset 0: store.freemodos.com TLS Leaf (RSA-2048, Valid, CA=false, 4 SANs)
        let leaf = doc.cert_parsed.as_ref().expect("leaf cert must parse");
        assert_eq!(leaf.version, 3);
        assert_eq!(leaf.subject.cn, "store.freemodos.com");
        assert_eq!(leaf.subject.o, "FreeModOS Foundation");
        assert_eq!(leaf.subject.c, "KR");
        assert_eq!(leaf.issuer.cn, "FreeModOS Official Root CA");
        assert_eq!(leaf.sig_alg_name, "sha256WithRSAEncryption");
        assert_eq!(leaf.sig_alg_oid, "1.2.840.113549.1.1.11");
        assert_eq!(leaf.pubkey_bits, 2048);
        assert!(!leaf.is_ca);
        assert_eq!(leaf.validity_status, CertValidityStatus::Valid);
        assert_eq!(leaf.san_dns.len(), 4);
        assert!(leaf.san_dns.contains(&String::from("store.freemodos.com")));
        assert!(leaf.san_dns.contains(&String::from("*.freemodos.com")));
        assert_eq!(leaf.sha256_fp.len(), 32 * 3 - 1);
        assert_eq!(leaf.sha1_fp.len(), 20 * 3 - 1);
        assert!(leaf.der_tree.len() >= 20);

        // Preset 1: FreeModOS Official Root CA (ECDSA P-384, Valid, CA=true, pathlen=1)
        doc.select_cert_preset(1);
        let root = doc.cert_parsed.as_ref().expect("root CA must parse");
        assert_eq!(root.subject.cn, "FreeModOS Official Root CA");
        assert!(root.self_signed);
        assert!(root.is_ca);
        assert_eq!(root.path_len, Some(1));
        assert_eq!(root.pubkey_bits, 384);
        assert_eq!(root.sig_alg_name, "ecdsa-with-SHA384");
        assert_eq!(root.validity_status, CertValidityStatus::Valid);

        // Preset 2: staging-expired.local (Expired!)
        doc.select_cert_preset(2);
        let expired = doc.cert_parsed.as_ref().expect("expired cert must parse");
        assert_eq!(expired.subject.cn, "staging-expired.local");
        assert_eq!(expired.validity_status, CertValidityStatus::Expired);
        assert!(!expired.is_ca);
        assert!(expired.san_dns.contains(&String::from("staging-expired.local")));

        // Raw binary DER parsing (without PEM armor) + MemoryFs save/scan/load
        let custom_der = build_x509_v3_der(&CertTemplate {
            serial: &[0x07, 0x08, 0x09],
            subject_cn: "custom-der.freemodos.internal",
            subject_o: "CertLab Unit Test",
            subject_c: "KR",
            issuer_cn: "FreeModOS Official Root CA",
            issuer_o: "FreeModOS Trust Services",
            issuer_c: "KR",
            not_before_utc: "260101000000Z",
            not_after_utc: "280101000000Z",
            key_spec: SampleKeySpec::Rsa2048,
            is_ca: false,
            path_len: None,
            san_dns: &["custom-der.freemodos.internal"],
            seed: 0x77,
        });
        let parsed_der = parse_x509(&custom_der).expect("raw DER must parse");
        assert_eq!(parsed_der.subject.cn, "custom-der.freemodos.internal");
        assert_eq!(parsed_der.serial_hex, "07:08:09");

        let mut fs = MemoryFs::new();
        fs.insert_file("/home/test_leaf.der", &custom_der);
        let count = doc.scan_home_certs(&fs).unwrap();
        assert_eq!(count, 1);
        assert_eq!(doc.cert_path, "/home/test_leaf.der");
        doc.load_cert_from_fs(&fs).unwrap();
        assert_eq!(
            doc.cert_parsed.as_ref().unwrap().subject.cn,
            "custom-der.freemodos.internal"
        );
    }

    #[test]
    fn jwt_decode_hs256_verify_tamper_expired_and_alg_none() {
        let mut doc = CertLabDoc::new();
        assert_eq!(doc.jwt_presets.len(), 3);

        // Preset 0: Valid Admin HS256
        assert!(doc.jwt_report.valid_format);
        assert_eq!(doc.jwt_report.alg, "HS256");
        assert_eq!(doc.jwt_report.sub, "usr_admin_01");
        assert_eq!(doc.jwt_report.iss, "auth.freemodos.com");
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::ValidHs256);
        assert!(!doc.jwt_report.is_expired);
        assert!(!doc.jwt_report.alg_none_vuln);

        // Wrong secret must fail verification
        let bad = inspect_jwt(&doc.jwt_token, b"wrong-secret-value");
        assert_eq!(bad.sig_status, JwtSigStatus::InvalidSignature);

        // Tampering 1 byte of signature must fail verification
        doc.tamper_jwt_signature();
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::InvalidSignature);

        // Re-signing with current secret restores VALID HS256
        doc.resign_current_jwt();
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::ValidHs256);

        // Preset 1: Expired Session
        doc.select_jwt_preset(1);
        assert!(doc.jwt_report.is_expired);
        assert_eq!(doc.jwt_report.sub, "svc_ci_runner");
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::ValidHs256);

        // Preset 2: Insecure alg:none
        doc.select_jwt_preset(2);
        assert!(doc.jwt_report.alg_none_vuln);
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::InsecureAlgNone);
        assert!(doc
            .jwt_report
            .warnings
            .iter()
            .any(|w| w.contains("alg=none")));

        // Custom HS256 token verification round-trip
        let custom = sign_hs256_jwt(
            r#"{"alg":"HS256","typ":"JWT"}"#,
            r#"{"sub":"alice","scope":"read","exp":1850000000}"#,
            DEMO_HS256_SECRET.as_bytes(),
        );
        let rep = inspect_jwt(&custom, DEMO_HS256_SECRET.as_bytes());
        assert_eq!(rep.sig_status, JwtSigStatus::ValidHs256);
        assert_eq!(rep.sub, "alice");
    }

    #[test]
    fn openssh_ed25519_fingerprint_vector_and_rsa_parsing() {
        // Construct an exact RFC 4251/OpenSSH ssh-ed25519 wire blob (51 bytes: 4+11 + 4+32)
        // with deterministic 32-byte key [0x01, 0x02, ..., 0x20]
        let mut wire = Vec::new();
        wire.extend_from_slice(&11u32.to_be_bytes());
        wire.extend_from_slice(b"ssh-ed25519");
        wire.extend_from_slice(&32u32.to_be_bytes());
        for b in 1u8..=32u8 {
            wire.push(b);
        }
        assert_eq!(wire.len(), 51);

        let expected_sha256 = format!("SHA256:{}", base64_encode_nopad(&sha256(&wire)));
        let expected_md5 = format!("MD5:{}", to_hex_colon_lower(&md5(&wire)));
        let pub_line = format!("ssh-ed25519 {} test@vector", base64_encode(&wire));

        let parsed = parse_openssh_pubkey(&pub_line).expect("valid ssh-ed25519 must parse");
        assert_eq!(parsed.key_type, "ssh-ed25519");
        assert_eq!(parsed.key_bits, 256);
        assert_eq!(parsed.comment, "test@vector");
        assert_eq!(parsed.wire_len, 51);
        assert_eq!(parsed.sha256_fp, expected_sha256);
        assert_eq!(parsed.md5_fp, expected_md5);
        assert_eq!(parsed.grade, "STRONG");

        // Mismatched outer/inner key type must be rejected
        let bad_line = format!("ssh-rsa {} bad@type", base64_encode(&wire));
        assert!(parse_openssh_pubkey(&bad_line).is_err());

        // Demo keygen produces parseable unique fingerprints
        let k1 = parse_openssh_pubkey(&generate_demo_ed25519_pubkey(100, "a@host")).unwrap();
        let k2 = parse_openssh_pubkey(&generate_demo_ed25519_pubkey(101, "b@host")).unwrap();
        assert_ne!(k1.sha256_fp, k2.sha256_fp);
        assert!(k1.sha256_fp.starts_with("SHA256:"));
        assert!(k1.md5_fp.starts_with("MD5:"));

        // Built-in RSA-2048 preset parses to exact 2048 bits
        let mut doc = CertLabDoc::new();
        doc.select_ssh_preset(1);
        let rsa = doc.ssh_parsed.as_ref().expect("RSA-2048 preset must parse");
        assert_eq!(rsa.key_type, "ssh-rsa");
        assert_eq!(rsa.key_bits, 2048);
    }

    #[test]
    fn password_entropy_pure_integer_log2_and_tiers() {
        // Pure-integer fixed-point log2 accuracy checks (+/- 2 milli-bits)
        assert_eq!(log2_x1000(1), 0);
        assert_eq!(log2_x1000(2), 1000);
        assert_eq!(log2_x1000(64), 6000);
        assert!((log2_x1000(26) as i32 - 4700).abs() <= 2);
        assert!((log2_x1000(62) as i32 - 5954).abs() <= 2);
        assert!((log2_x1000(95) as i32 - 6570).abs() <= 2);

        let empty = audit_password("");
        assert_eq!(empty.tier, PasswordTier::Empty);
        assert_eq!(empty.effective_entropy_bits, 0);

        let weak = audit_password("password123");
        assert!(weak.has_common_pattern);
        assert!(weak.has_repeat_or_seq);
        assert!(matches!(weak.tier, PasswordTier::Critical | PasswordTier::Weak));

        let fair = audit_password("BlueSky2026!");
        assert_eq!(fair.pool_size, 95);
        assert!(fair.effective_entropy_bits >= 60);

        let strong = audit_password("K9#vQ2!mZ8@rL5$xP4&tW");
        assert_eq!(strong.pool_size, 95);
        assert_eq!(strong.tier, PasswordTier::Excellent);
        assert!(strong.effective_entropy_bits >= 120);
        assert!(strong.checks.iter().all(|c| c.passed));
    }

    #[test]
    fn redacted_exports_md_pdf_json_via_memory_fs() {
        let mut doc = CertLabDoc::new();
        let mut fs = MemoryFs::new();

        let md_len = doc.export_markdown_to_fs(&mut fs).unwrap();
        let pdf_len = doc.export_pdf_to_fs(&mut fs).unwrap();
        let json_len = doc.export_json_to_fs(&mut fs).unwrap();
        assert!(md_len > 600);
        assert!(pdf_len > 1000);
        assert!(json_len > 400);

        let md_bytes = fs.read_file(EXPORT_MD_PATH, 64 * 1024).unwrap();
        let md = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md.contains("# CertLab Security Audit Report"));
        assert!(md.contains("store.freemodos.com"));
        assert!(md.contains("SHA256:"));
        assert!(md.contains("[REDACTED"));

        let pdf_bytes = fs.read_file(EXPORT_PDF_PATH, 256 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        let json_bytes = fs.read_file(EXPORT_JSON_PATH, 64 * 1024).unwrap();
        let json = core::str::from_utf8(&json_bytes).unwrap();
        assert!(json.contains("\"secret_redacted\": true"));
        assert!(json.contains("\"password_redacted\": true"));
        assert!(json.contains("\"subject_cn\": \"store.freemodos.com\""));
    }

    #[test]
    fn zero_secret_leak_across_semantic_status_and_exports() {
        let mut doc = CertLabDoc::new();
        let mut fs = MemoryFs::new();

        let hmac_canary = "CANARY_HMAC_SECRET_994411";
        let pwd_canary = "CANARY_USER_PASS_883322!#";

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_JWT_SECRET,
                SemanticAction::SetValue(hmac_canary)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PWD_INPUT,
                SemanticAction::SetValue(pwd_canary)
            ),
            SemanticOutcome::Ok
        );

        let forbidden_slices = [
            hmac_canary,
            pwd_canary,
            "CANARY_HMAC",
            "CANARY_USER",
            "994411",
            "883322",
            DEMO_HS256_SECRET,
        ];

        // 1. Check status bar never leaks
        for pat in &forbidden_slices {
            assert!(
                !doc.status.contains(pat),
                "SECRET LEAK in status bar: found '{pat}' in '{}'",
                doc.status
            );
        }

        // 2. Check UI masked helpers never return plaintext
        assert!(!doc.jwt_secret_masked().contains("CANARY"));
        assert!(doc.jwt_secret_masked().chars().all(|c| c == '*'));
        assert!(!doc.pwd_input_masked().contains("CANARY"));
        assert!(doc.pwd_input_masked().chars().all(|c| c == '*'));

        // 3. Check ALL 3 tabs of SemanticTree: Role::Password + ST_SECRET + zero leaks
        for tab in [Tab::X509, Tab::Jwt, Tab::SshPwd] {
            doc.select_tab(tab);
            let tree = build_semantic_tree(&doc);
            if tab == Tab::Jwt {
                let sec = tree.find(NID_JWT_SECRET).expect("JWT secret node missing");
                assert_eq!(sec.role, Role::Password);
                assert_ne!(sec.states & ST_SECRET, 0);
                assert!(sec.value.is_empty());
            }
            if tab == Tab::SshPwd {
                let pwd = tree.find(NID_PWD_INPUT).expect("Password node missing");
                assert_eq!(pwd.role, Role::Password);
                assert_ne!(pwd.states & ST_SECRET, 0);
                assert!(pwd.value.is_empty());
            }
            for node in tree.nodes() {
                for pat in &forbidden_slices {
                    assert!(
                        !node.label.contains(pat) && !node.value.contains(pat),
                        "SECRET LEAK in semantic node {} ({:?}): found '{pat}'",
                        node.id,
                        node.role
                    );
                }
            }
        }

        // 4. Export MD, JSON, PDF and verify ZERO leakage in raw & decompressed PDF streams
        doc.export_markdown_to_fs(&mut fs).unwrap();
        doc.export_json_to_fs(&mut fs).unwrap();
        doc.export_pdf_to_fs(&mut fs).unwrap();

        let md = String::from_utf8(fs.read_file(EXPORT_MD_PATH, 64 * 1024).unwrap()).unwrap();
        let json = String::from_utf8(fs.read_file(EXPORT_JSON_PATH, 64 * 1024).unwrap()).unwrap();
        let pdf = fs.read_file(EXPORT_PDF_PATH, 256 * 1024).unwrap();

        for pat in &forbidden_slices {
            assert!(!md.contains(pat), "SECRET LEAK in Markdown export: {pat}");
            assert!(!json.contains(pat), "SECRET LEAK in JSON export: {pat}");
            assert!(
                !pdf.windows(pat.len()).any(|w| w == pat.as_bytes()),
                "SECRET LEAK in raw PDF bytes: {pat}"
            );
        }

        // Decompress every FlateDecode stream inside the PDF and scan it too!
        let marker = b"stream\n";
        let end_marker = b"\nendstream";
        let mut cursor = 0usize;
        let mut decompressed_streams = 0usize;
        while let Some(pos) = pdf[cursor..]
            .windows(marker.len())
            .position(|w| w == marker)
        {
            let start = cursor + pos + marker.len();
            if let Some(end_rel) = pdf[start..]
                .windows(end_marker.len())
                .position(|w| w == end_marker)
            {
                let zdata = &pdf[start..start + end_rel];
                let raw_stream = zlib_decompress(zdata, 256 * 1024).unwrap();
                let stream_text = String::from_utf8_lossy(&raw_stream);
                for pat in &forbidden_slices {
                    assert!(
                        !stream_text.contains(pat),
                        "SECRET LEAK inside decompressed PDF stream: {pat}"
                    );
                }
                decompressed_streams += 1;
                cursor = start + end_rel + end_marker.len();
            } else {
                break;
            }
        }
        assert!(decompressed_streams >= 1, "PDF must contain a FlateDecode content stream");
    }

    #[test]
    fn semantic_tree_invariants_non_overlapping_and_action_routing() {
        let mut doc = CertLabDoc::new();
        let mut fs = MemoryFs::new();

        // Verify structural, count, bounds, and pairwise non-overlap invariants across ALL 3 tabs
        for (tab, exp_total, exp_inter) in [
            (Tab::X509, 50usize, 48usize),
            (Tab::Jwt, 56usize, 51usize),
            (Tab::SshPwd, 57usize, 52usize),
        ] {
            doc.select_tab(tab);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert_eq!(tree.len(), exp_total, "Tab {:?} total node count", tab);
            assert!(
                tree.len() <= 96,
                "Tab {:?} has {} nodes (> 96)",
                tab,
                tree.len()
            );
            let interactive_cnt = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert_eq!(interactive_cnt, exp_inter, "Tab {:?} interactive node count", tab);
            assert!(
                (35..=80).contains(&interactive_cnt),
                "Tab {:?} interactive count {} outside [35, 80]",
                tab,
                interactive_cnt
            );

            // Pairwise strictly non-overlapping Rect invariant across ALL semantic nodes!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    let a = nodes[i].rect;
                    let b = nodes[j].rect;
                    let disjoint =
                        a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;
                    assert!(
                        disjoint,
                        "Tab {:?}: overlapping semantic rects between node {} ('{}', {:?}) and node {} ('{}', {:?})",
                        tab,
                        nodes[i].id,
                        nodes[i].label,
                        a,
                        nodes[j].id,
                        nodes[j].label,
                        b
                    );
                }
            }
        }

        // Exercise semantic actions end-to-end across all 3 tabs
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_X509, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tab, Tab::X509);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_VIEW_DER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_view, CertSubView::Asn1Der);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_VIEW_PEM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_view, CertSubView::PemArmor);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_VERIFY_CHAIN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_CHECK_EXPIRY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CERT_PATH,
                SemanticAction::SetValue("/home/exported_leaf.pem")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_SAVE_PEM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_SCAN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_PRESET_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );

        // Tab 2 actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_JWT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tab, Tab::Jwt);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_PRESET_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert!(doc.jwt_report.alg_none_vuln);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_PRESET_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_TAMPER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::InvalidSignature);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_SIGN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::ValidHs256);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_DECODE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_TOKEN, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        doc.set_jwt_view(JwtSubView::SecurityAudit);
        assert_eq!(doc.jwt_view, JwtSubView::SecurityAudit);

        // Tab 3 actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_SSH_PWD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tab, Tab::SshPwd);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SSH_GEN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SSH_LOAD_RSA2048, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SSH_SAVE_PUB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SSH_KEY_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PWD_SAMPLE_WEAK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.pwd_audit.has_common_pattern);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PWD_SAMPLE_STRONG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pwd_audit.tier, PasswordTier::Excellent);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PWD_GEN_STRONG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PWD_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pwd_audit.length, 0);

        // Global exports & wipe
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WIPE_SECRETS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_secret_len(), 0);
        assert_eq!(doc.pwd_input_len(), 0);
    }

    #[test]
    fn hit_ui_matches_every_interactive_semantic_node_on_all_tabs() {
        let mut doc = CertLabDoc::new();
        for tab in [Tab::X509, Tab::Jwt, Tab::SshPwd] {
            doc.select_tab(tab);
            let tree = build_semantic_tree(&doc);
            for node in tree.nodes() {
                if node.id == NID_APP_CTL {
                    continue;
                }
                if (node.states & ST_INTERACTIVE) != 0 {
                    let cx = (node.rect.left + node.rect.right) / 2;
                    let cy = (node.rect.top + node.rect.bottom) / 2;
                    assert!(
                        crate::layout::hit_ui(cx, cy, tab).is_some(),
                        "Tab {:?}: interactive semantic node {} ('{}') center ({},{}) not hit by layout::hit_ui",
                        tab,
                        node.id,
                        node.label,
                        cx,
                        cy
                    );
                }
            }
        }
    }

    #[test]
    fn malformed_x509_jwt_and_ssh_inputs_fail_gracefully_without_panicking() {
        // Malformed X.509 / DER / PEM inputs
        assert!(parse_x509(b"").is_err());
        assert!(parse_x509(b"not a cert").is_err());
        assert!(parse_x509(b"\x30\x80\x00\x00").is_err()); // indefinite length
        assert!(parse_x509(b"\x30\xFF\x01").is_err()); // truncated long length
        assert!(parse_x509(b"-----BEGIN CERTIFICATE-----\n!!!bad!!!\n-----END CERTIFICATE-----").is_err());
        assert!(parse_x509(b"-----BEGIN CERTIFICATE-----\nAAAA").is_err()); // missing footer
        // Deeply nested SEQUENCE (> MAX_DER_DEPTH)
        let mut deep = Vec::new();
        for _ in 0..30 {
            deep.push(0x30);
            deep.push(0x02);
        }
        assert!(parse_x509(&deep).is_err());

        // Malformed / edge-case JWT inputs
        assert_eq!(inspect_jwt("", b"k").sig_status, JwtSigStatus::Malformed);
        assert_eq!(inspect_jwt("only.two", b"k").sig_status, JwtSigStatus::Malformed);
        assert_eq!(inspect_jwt("@@@.@@@.@@@", b"k").sig_status, JwtSigStatus::Malformed);

        // Case-insensitive alg:None detection
        let none_upper = format!(
            "{}.{}.",
            base64url_encode(br#"{"alg":"None","typ":"JWT"}"#),
            base64url_encode(br#"{"sub":"evil"}"#)
        );
        let rep_none = inspect_jwt(&none_upper, b"secret");
        assert!(rep_none.alg_none_vuln);
        assert_eq!(rep_none.sig_status, JwtSigStatus::InsecureAlgNone);

        // Empty secret on HS256 reports MissingSecret
        let hs = sign_hs256_jwt(r#"{"alg":"HS256"}"#, r#"{"sub":"u"}"#, b"key");
        assert_eq!(inspect_jwt(&hs, b"").sig_status, JwtSigStatus::MissingSecret);

        // Unsupported alg (RS256) decodes cleanly as read-only UnsupportedAlg
        let rs = format!(
            "{}.{}.{}",
            base64url_encode(br#"{"alg":"RS256","typ":"JWT"}"#),
            base64url_encode(br#"{"sub":"svc","exp":1850000000}"#),
            base64url_encode(b"sigbytes")
        );
        let rep_rs = inspect_jwt(&rs, b"any");
        assert!(rep_rs.valid_format);
        assert_eq!(rep_rs.sig_status, JwtSigStatus::UnsupportedAlg);

        // Malformed OpenSSH inputs
        assert!(parse_openssh_pubkey("").is_err());
        assert!(parse_openssh_pubkey("ssh-ed25519").is_err());
        assert!(parse_openssh_pubkey("ssh-ed25519 !!!invalid!!!").is_err());
        assert!(parse_openssh_pubkey("ssh-ed25519 AAAA").is_err());
    }

    #[test]
    fn semantic_v3_commands_all_8_actions_hierarchy_and_strict_redaction() {
        let mut doc = CertLabDoc::new();
        let mut fs = MemoryFs::new();

        // Startup lifecycle event recorded
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle event must be logged"
        );

        // Verify NID_APP_CTL + hierarchical parent_id containers on all 3 tabs
        let t_x509 = build_semantic_tree(&doc);
        t_x509.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_x509.find(NID_APP_CTL).unwrap().label, "CertLab Control");
        assert_eq!(t_x509.find(NID_CERT_BANNER).unwrap().role, Role::ScrollArea);
        assert_eq!(t_x509.find(NID_CERT_ROW_BASE).unwrap().parent_id, NID_CERT_BANNER);

        doc.select_tab(Tab::Jwt);
        let t_jwt = build_semantic_tree(&doc);
        t_jwt.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_jwt.find(NID_JWT_JSON_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(t_jwt.find(NID_JWT_HEADER_ROW_BASE).unwrap().parent_id, NID_JWT_HDR_LIST);
        assert_eq!(t_jwt.find(NID_JWT_CLAIM_ROW_BASE).unwrap().parent_id, NID_JWT_CLAIMS_LIST);

        doc.select_tab(Tab::SshPwd);
        let t_ssh = build_semantic_tree(&doc);
        t_ssh.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_ssh.find(NID_SSH_ROW_BASE).unwrap().parent_id, NID_SSH_LIST);
        assert_eq!(t_ssh.find(NID_PWD_CHECK_BASE).unwrap().parent_id, NID_PWD_LIST);

        // Command & SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Shield=ON"));

        // X.509 commands + Toggle + Scroll + Adjust + Focus
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tab x509")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tab, Tab::X509);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_VIEW_FIELDS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_view, CertSubView::Asn1Der);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_BANNER, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.cert_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CERT_BANNER, SemanticAction::Adjust("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.preset 1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_preset_idx, Some(1));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.view pem")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cert_view, CertSubView::PemArmor);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.scroll down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.verify")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.expiry")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.sha256")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.row 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.path /home/v3_test.pem")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.scan")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("cert.load")),
            SemanticOutcome::Ok
        );

        // JWT commands + Toggle + Scroll + Adjust
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tab jwt")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_VIEW_DECODED, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_view, JwtSubView::SecurityAudit);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_VIEW_AUDIT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_view, JwtSubView::Decoded);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_JSON_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.jwt_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_JWT_JSON_SCROLL, SemanticAction::Adjust("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("jwt.preset 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("jwt.tamper")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::InvalidSignature);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("jwt.sign")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_report.sig_status, JwtSigStatus::ValidHs256);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("jwt.copy")),
            SemanticOutcome::Ok
        );

        // SSH & Password commands + exports + wipe + reset
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ssh.preset rsa")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ssh.gen")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ssh.copy sha256")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ssh.copy md5")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("ssh.save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("pwd.audit strong")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export md")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export pdf")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export json")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("wipe")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.jwt_secret_len(), 0);
        assert_eq!(doc.pwd_input_len(), 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );

        // Private keys MUST be blocked and redacted (zero plaintext in status or logs)
        let priv_key_canary = "-----BEGIN RSA PRIVATE KEY-----MIIEowIBAAK_CANARY_PRIV_777-----END RSA PRIVATE KEY-----";
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(priv_key_canary)),
            SemanticOutcome::Unsupported
        );
        assert!(!doc.status.contains("CANARY_PRIV_777"));
        for e in doc.sem_log.entries() {
            assert!(!e.detail.contains("CANARY_PRIV_777") && !e.target.contains("CANARY_PRIV_777"));
        }

        // Malformed commands cleanly return Unsupported
        for bad in ["", "bogus_cmd", "tab unknown", "cert.preset 99", "export xlsx", "cert.row 99"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_strict_secret_redaction_and_ring_bounds() {
        let mut doc = CertLabDoc::new();
        let mut fs = MemoryFs::new();
        let mut logger = core::mem::replace(
            &mut doc.sem_log,
            app_semantic::SemanticLogger::new("certlab"),
        );

        let jwt_canary = "SUPER_SECRET_JWT_KEY_551234";
        let pwd_canary = "ULTRA_SECRET_PWD_669876!@";
        let priv_canary = "-----BEGIN OPENSSH PRIVATE KEY-----\nPRIVATE_BLOB_CANARY_3344";

        // 1. Dispatch jwt.secret command via SetValue fallback using build_semantic_tree_for_dispatch
        let cmd_jwt = format!("jwt.secret {jwt_canary}");
        let t1 = build_semantic_tree_for_dispatch(&doc, NID_APP_CTL, &cmd_jwt);
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                10,
                Some(SemanticAction::SetValue(&cmd_jwt)),
                &mut logger,
                100,
                Some(&t1),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // 2. Dispatch pwd.audit command with raw password
        let cmd_pwd = format!("pwd.audit {pwd_canary}");
        let t2 = build_semantic_tree_for_dispatch(&doc, NID_APP_CTL, &cmd_pwd);
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                11,
                Some(SemanticAction::Command(&cmd_pwd)),
                &mut logger,
                200,
                Some(&t2),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // 3. Dispatch private key attempt to SSH key input -> blocked & redacted
        doc.select_tab(Tab::SshPwd);
        let t3 = build_semantic_tree_for_dispatch(&doc, NID_SSH_KEY_INPUT, priv_canary);
        let _ = dispatch_action_logged(
            NID_SSH_KEY_INPUT,
            12,
            Some(SemanticAction::SetValue(priv_canary)),
            &mut logger,
            300,
            Some(&t3),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // Verify zero plaintext leakage across BOTH logger and doc.sem_log
        for log_slice in [logger.entries(), doc.sem_log.entries()] {
            for e in log_slice {
                for pat in [jwt_canary, pwd_canary, "PRIVATE_BLOB_CANARY_3344", "551234", "669876"] {
                    assert!(
                        !e.detail.contains(pat) && !e.target.contains(pat),
                        "SECRET LEAK in CertLab semantic log: found '{}' in {:?}",
                        pat,
                        e
                    );
                }
            }
        }

        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_artifact() {
        let doc = CertLabDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "certlab schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"certlab\""));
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
            "checked-in semantic.schema.json must match schema_json(&CertLabDoc::new())"
        );
    }
}
