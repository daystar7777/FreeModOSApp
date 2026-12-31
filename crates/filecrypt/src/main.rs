//! FileCrypt — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! file encryption (RFC 8439 ChaCha20-Poly1305 AEAD), multi-algorithm checksum
//! & HMAC-SHA256 signing studio, and 3-pass secure overwrite shredder.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod crypto;
mod engine;
mod fs_ops;
mod layout;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::FileCryptDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX,
        ST_INTERACTIVE, ST_SECRET,
    };
    use gui_core::Rect;
    use studio_io::{crc32, DiskFile, FsBackend, MemoryFs};

    use crate::crypto::{
        aead_decrypt, aead_encrypt, chacha20_block, chacha20_xor, decrypt_fmcrypt, encrypt_fmcrypt,
        evaluate_passphrase_strength, from_hex, hmac_sha256, parse_fmcrypt_header,
        pbkdf2_hmac_sha256, poly1305_mac, sha256, sha512_256, to_hex, zeroize_bytes,
        zeroize_string, CryptoError, FMCRYPT_HEADER_LEN, FMCRYPT_MAGIC, KDF_ITER_FAST,
    };
    use crate::engine::FileCryptDoc;
    use crate::fs_ops::FileOps;
    use crate::layout::{TITLEBAR_H, WIN_H, WIN_W};
    use crate::model::{
        CompareStatus, MacStatus, Tab, DEFAULT_AUDIT_PATH, DEFAULT_MANIFEST_PATH,
        DEFAULT_SHRED_STAGE_PATH, DEMO_SHOWCASE_KEY,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL,
        NID_AUDIT_LIST, NID_COMPARE_HASH, NID_CONFIRM_PASS, NID_DECRYPT_BTN, NID_DEMO_KEY,
        NID_ENCRYPT_BTN, NID_EXEC_SHRED, NID_EXPECTED_HASH, NID_EXPORT_MANIFEST, NID_FILE_LIST,
        NID_FILE_ROW_BASE, NID_HMAC_DEMO_KEY, NID_HMAC_KEY, NID_KDF_FAST, NID_PASSPHRASE,
        NID_SHRED_CONFIRM_CB, NID_SHRED_UNLINK_CB, NID_SIGN_MAC, NID_STAGE_SHRED, NID_TAB_ENC,
        NID_TAB_HASH, NID_TAB_SHRED, NID_VERIFY_MAC, NID_VERIFY_MANIFEST, NID_WRITE_AUDIT,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    /// Recording wrapper around `MemoryFs` to assert exact 3-pass overwrite sequence.
    struct RecordingFs {
        inner: MemoryFs,
        writes: Vec<(String, Vec<u8>)>,
        unlinks: Vec<String>,
    }

    impl RecordingFs {
        fn new() -> Self {
            Self {
                inner: MemoryFs::new(),
                writes: Vec::new(),
                unlinks: Vec::new(),
            }
        }
    }

    impl FsBackend for RecordingFs {
        fn list_dir(&self, path: &str) -> Result<Vec<DiskFile>, String> {
            self.inner.list_dir(path)
        }
        fn read_file(&self, path: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
            self.inner.read_file(path, max_bytes)
        }
        fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
            self.writes.push((String::from(path), data.to_vec()));
            self.inner.write_file(path, data)
        }
        fn mkdir(&mut self, path: &str) -> Result<(), String> {
            self.inner.mkdir(path)
        }
    }

    impl FileOps for RecordingFs {
        fn unlink_file(&mut self, path: &str) -> Result<(), String> {
            self.unlinks.push(String::from(path));
            self.inner.unlink_file(path)
        }
    }

    // ========================================================================
    // 1. Official FIPS 180-4 SHA-256, SHA-512/256 & CRC-32 Test Vectors
    // ========================================================================

    #[test]
    fn fips_180_4_sha256_and_sha512_256_and_crc32_vectors() {
        assert_eq!(
            to_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            to_hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        // FIPS 180-4 SHA-512/256 official vectors
        assert_eq!(
            to_hex(&sha512_256(b"")),
            "c672b8d1ef56ed28ab87c3622c5114069bdd3ad7b8f9737498d0c01ecef0967a"
        );
        assert_eq!(
            to_hex(&sha512_256(b"abc")),
            "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23"
        );
        assert_eq!(
            to_hex(&sha512_256(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            )),
            "3928e184fb8690f840da3988121d31be65cb9d3ef83ee6146feac861e19b563a"
        );

        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    // ========================================================================
    // 2. Official RFC 4231 HMAC-SHA256 & PBKDF2-HMAC-SHA256 Test Vectors
    // ========================================================================

    #[test]
    fn rfc_4231_hmac_sha256_and_pbkdf2_hmac_sha256_vectors() {
        // RFC 4231 Case 1
        let k1 = [0x0bu8; 20];
        assert_eq!(
            to_hex(&hmac_sha256(&k1, b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // RFC 4231 Case 2 ("Jefe")
        assert_eq!(
            to_hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        // Standard PBKDF2-HMAC-SHA256 test vectors (RFC 7914 / OpenSSL)
        let mut dk = [0u8; 32];
        pbkdf2_hmac_sha256(b"password", b"salt", 1, &mut dk);
        assert_eq!(
            to_hex(&dk),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
        pbkdf2_hmac_sha256(b"password", b"salt", 2, &mut dk);
        assert_eq!(
            to_hex(&dk),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
        pbkdf2_hmac_sha256(b"password", b"salt", 4096, &mut dk);
        assert_eq!(
            to_hex(&dk),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );
    }

    // ========================================================================
    // 3. Official RFC 8439 ChaCha20, Poly1305 & AEAD Test Vectors
    // ========================================================================

    #[test]
    fn rfc_8439_chacha20_block_and_stream_cipher_vectors() {
        // Section 2.3.2
        let key: [u8; 32] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
            0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
            0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17,
            0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
        ];
        let nonce_232: [u8; 12] = [
            0x00, 0x00, 0x00, 0x09, 0x00, 0x00, 0x00, 0x4a, 0x00, 0x00, 0x00, 0x00,
        ];
        let blk = chacha20_block(&key, 1, &nonce_232);
        let expected_blk = from_hex(
            "10f1e7e4d13b5915500fdd1fa32071c4c7d1f4c733c068030422aa9ac3d46c4e\
             d2826446079faa0914c2d705d98b02a2b5129cd1de164eb9cbd083e8a2503c4e",
        )
        .unwrap();
        assert_eq!(blk.as_slice(), expected_blk.as_slice());

        // Section 2.4.2 Sunscreen encryption
        let nonce_242: [u8; 12] = [
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4a, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut msg = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.".to_vec();
        chacha20_xor(&key, 1, &nonce_242, &mut msg);
        let expected_ct = from_hex(
            "6e2e359a2568f98041ba0728dd0d6981e97e7aec1d4360c20a27afccfd9fae0b\
             f91b65c5524733ab8f593dabcd62b3571639d624e65152ab8f530c359f0861d8\
             07ca0dbf500d6a6156a38e088a22b65e52bc514d16ccf806818ce91ab7793736\
             5af90bbf74a35be6b40b8eedf2785e42874d",
        )
        .unwrap();
        assert_eq!(msg, expected_ct);
    }

    #[test]
    fn rfc_8439_poly1305_and_aead_sunscreen_vectors() {
        // Section 2.5.2 standalone Poly1305
        let poly_key_vec = from_hex(
            "85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b",
        )
        .unwrap();
        let mut poly_key = [0u8; 32];
        poly_key.copy_from_slice(&poly_key_vec);
        let tag = poly1305_mac(&poly_key, b"Cryptographic Forum Research Group");
        assert_eq!(to_hex(&tag), "a8061dc1305136c6c22b8baf0c0127a9");

        // Section 2.8.2 full ChaCha20-Poly1305 AEAD
        let key_vec = from_hex(
            "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
        )
        .unwrap();
        let mut key = [0u8; 32];
        key.copy_from_slice(&key_vec);
        let nonce_vec = from_hex("070000004041424344454647").unwrap();
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&nonce_vec);
        let aad = from_hex("50515253c0c1c2c3c4c5c6c7").unwrap();
        let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

        let (ct, aead_tag) = aead_encrypt(&key, &nonce, &aad, plaintext);
        let expected_ct = from_hex(
            "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d6\
             3dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b36\
             92ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc\
             3ff4def08e4b7a9de576d26586cec64b6116",
        )
        .unwrap();
        assert_eq!(ct, expected_ct);
        assert_eq!(to_hex(&aead_tag), "1ae10b594f09e26a7e902ecbd0600691");

        // Decrypt back
        let pt_back = aead_decrypt(&key, &nonce, &aad, &ct, &aead_tag).unwrap();
        assert_eq!(pt_back.as_slice(), plaintext);

        // 1-bit tamper in ciphertext must fail
        let mut bad_ct = ct.clone();
        bad_ct[17] ^= 0x04;
        assert_eq!(
            aead_decrypt(&key, &nonce, &aad, &bad_ct, &aead_tag),
            Err(CryptoError::AuthFailed)
        );

        // 1-bit tamper in AAD must fail
        let mut bad_aad = aad.clone();
        bad_aad[0] ^= 0x01;
        assert_eq!(
            aead_decrypt(&key, &nonce, &bad_aad, &ct, &aead_tag),
            Err(CryptoError::AuthFailed)
        );
    }

    // ========================================================================
    // 4. `.fmcrypt` Container Round-Trip, Wrong Passphrase & 1-Bit Tamper
    // ========================================================================

    #[test]
    fn fmcrypt_roundtrip_wrong_passphrase_and_tamper_rejection() {
        let msg = b"Confidential FreeModOS Ledger Row #42: 992,410 KRW";
        let salt = [0x5Au8; 16];
        let nonce = [0xA5u8; 12];
        let (blob, hdr) =
            encrypt_fmcrypt(msg, b"Correct-Horse-Battery!99", KDF_ITER_FAST, salt, nonce, true)
                .unwrap();

        assert_eq!(&blob[0..5], FMCRYPT_MAGIC);
        assert_eq!(blob.len(), FMCRYPT_HEADER_LEN + msg.len() + 16);
        let parsed = parse_fmcrypt_header(&blob).unwrap();
        assert_eq!(parsed, hdr);
        assert!(parsed.bind_aad());

        // Valid decryption
        let (plain, _) = decrypt_fmcrypt(&blob, b"Correct-Horse-Battery!99").unwrap();
        assert_eq!(plain, msg);

        // Wrong passphrase must fail cleanly
        assert_eq!(
            decrypt_fmcrypt(&blob, b"Wrong-Passphrase!99"),
            Err(CryptoError::AuthFailed)
        );

        // 1-bit ciphertext tamper must fail cleanly
        let mut bad_ct = blob.clone();
        bad_ct[FMCRYPT_HEADER_LEN + 3] ^= 0x01;
        assert_eq!(
            decrypt_fmcrypt(&bad_ct, b"Correct-Horse-Battery!99"),
            Err(CryptoError::AuthFailed)
        );

        // 1-bit header tamper (AAD-bound salt/iter) must fail cleanly
        let mut bad_hdr = blob.clone();
        bad_hdr[14] ^= 0x80;
        assert_eq!(
            decrypt_fmcrypt(&bad_hdr, b"Correct-Horse-Battery!99"),
            Err(CryptoError::AuthFailed)
        );

        // 1-bit Poly1305 tag tamper must fail cleanly
        let mut bad_tag = blob.clone();
        let last = bad_tag.len() - 1;
        bad_tag[last] ^= 0x01;
        assert_eq!(
            decrypt_fmcrypt(&bad_tag, b"Correct-Horse-Battery!99"),
            Err(CryptoError::AuthFailed)
        );
    }

    // ========================================================================
    // 5. Showcase Initialization, Passphrase Strength & Volatile Zeroize
    // ========================================================================

    #[test]
    fn showcase_loads_4_items_and_decrypts_vault_demo() {
        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.active_tab, Tab::EncryptDecrypt);
        assert_eq!(doc.items.len(), 4);
        assert_eq!(doc.items[0].name, "quarterly_budget.csv");
        assert_eq!(doc.items[1].name, "ssh_backup.tar");
        assert_eq!(doc.items[2].name, "release_notes.md");
        assert_eq!(doc.items[3].name, "vault_demo.fmcrypt");
        assert!(doc.items[3].is_encrypted());
        assert_eq!(doc.items[0].sha256_hex.len(), 64);

        // Select vault_demo.fmcrypt, load demo key, decrypt!
        doc.select_item_by_id(4);
        doc.load_demo_passphrase();
        let dec_path = doc.decrypt_selected(&mut fs).unwrap();
        assert_eq!(dec_path, "/home/vault_demo.dec");
        let dec_bytes = fs.read_file("/home/vault_demo.dec", 4096).unwrap();
        let dec_text = core::str::from_utf8(&dec_bytes).unwrap();
        assert!(dec_text.contains("FMOS-2026-AEAD-VERIFIED"));

        // Strength estimator (pure integer)
        assert_eq!(evaluate_passphrase_strength("").score, 0);
        assert!(evaluate_passphrase_strength("abc").score < 35);
        assert!(evaluate_passphrase_strength(DEMO_SHOWCASE_KEY).score >= 85);

        // Volatile zeroization clears buffers
        let mut buf = [0xABu8; 32];
        zeroize_bytes(&mut buf);
        assert_eq!(buf, [0u8; 32]);
        let mut s = String::from("TopSecret!");
        zeroize_string(&mut s);
        assert!(s.is_empty());
    }

    // ========================================================================
    // 6. Hash Comparison, .sha256 Manifest Export/Verify & HMAC .mac Sign/Verify
    // ========================================================================

    #[test]
    fn hash_compare_manifest_and_hmac_detached_sign_verify() {
        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();

        // Expected hash compare MATCH & MISMATCH
        doc.fill_expected_with_current();
        assert_eq!(doc.compare_status, CompareStatus::Match);
        doc.mutate_expected_hash();
        assert_eq!(doc.compare_status, CompareStatus::Mismatch);

        // Export & verify /home/checksums.sha256 manifest
        let mpath = doc.export_sha256_manifest(&mut fs).unwrap();
        assert_eq!(mpath, DEFAULT_MANIFEST_PATH);
        let (ok_cnt, fail_cnt) = doc.verify_sha256_manifest(&fs).unwrap();
        assert_eq!(ok_cnt, 4);
        assert_eq!(fail_cnt, 0);

        // HMAC-SHA256 detached .mac sign & verify
        doc.select_item_by_id(1);
        doc.set_hmac_key("My-Ultra-Private-HMAC-Secret!77");
        let mac_path = doc.sign_selected_hmac(&mut fs).unwrap();
        assert_eq!(mac_path, "/home/quarterly_budget.csv.mac");
        assert_eq!(doc.mac_status, MacStatus::Signed);

        let valid = doc.verify_selected_hmac(&fs).unwrap();
        assert!(valid);
        assert_eq!(doc.mac_status, MacStatus::VerifiedOk);

        // Tamper with target data -> HMAC verify MUST fail!
        doc.items[0].data[0] ^= 0xFF;
        let tampered_ok = doc.verify_selected_hmac(&fs).unwrap();
        assert!(!tampered_ok);
        assert_eq!(doc.mac_status, MacStatus::InvalidMac);
    }

    // ========================================================================
    // 7. 3-Pass Secure Shredder on MemoryFs + RecordingFs Verification
    // ========================================================================

    #[test]
    fn secure_shred_requires_confirmation_executes_3_passes_and_supports_unlink() {
        let mut doc = FileCryptDoc::new();
        let mut rfs = RecordingFs::new();

        // Stage /home/shred_target.tmp
        let staged = doc.stage_shred_test_file(&mut rfs).unwrap();
        assert_eq!(staged, DEFAULT_SHRED_STAGE_PATH);
        let orig = rfs.read_file(&staged, 4096).unwrap();
        assert!(core::str::from_utf8(&orig).unwrap().contains("SENSITIVE_TEMP_EXPORT"));

        // Must BLOCK when confirmation checkbox is unchecked!
        assert!(!doc.shred_confirmed);
        assert!(doc.execute_secure_shred(&mut rfs).is_err());
        assert_eq!(rfs.read_file(&staged, 4096).unwrap(), orig);

        // Now arm confirmation checkbox & execute 3-pass overwrite (keep stub first)
        rfs.writes.clear();
        doc.shred_confirmed = true;
        doc.shred_unlink_after = false;
        let receipt = doc.execute_secure_shred(&mut rfs).unwrap();
        assert!(receipt.pass1_zeros_ok && receipt.pass2_ones_ok && receipt.pass3_prng_ok);
        assert!(!receipt.unlinked);
        assert!(!doc.shred_confirmed, "guard must auto-disarm after shred");

        // Verify exact 3-pass sequence recorded: Pass 1 = 0x00, Pass 2 = 0xFF, Pass 3 = ChaCha20 PRNG
        assert_eq!(rfs.writes.len(), 3);
        assert!(rfs.writes[0].1.iter().all(|&b| b == 0x00));
        assert!(rfs.writes[1].1.iter().all(|&b| b == 0xFF));
        assert_ne!(rfs.writes[2].1, orig);
        assert!(!rfs.writes[2].1.iter().all(|&b| b == 0x00));
        assert!(!rfs.writes[2].1.iter().all(|&b| b == 0xFF));

        // On-disk bytes must equal Pass 3 and contain ZERO original sensitive text
        let wiped = rfs.read_file(&staged, 4096).unwrap();
        assert_eq!(wiped, rfs.writes[2].1);
        assert!(!wiped.windows(9).any(|w| w == b"SENSITIVE"));

        // Now test -u unlink mode!
        doc.stage_shred_test_file(&mut rfs).unwrap();
        doc.shred_confirmed = true;
        doc.shred_unlink_after = true;
        let rec2 = doc.execute_secure_shred(&mut rfs).unwrap();
        assert!(rec2.unlinked);
        assert!(rfs.read_file(&staged, 4096).is_err());
        assert_eq!(rfs.unlinks.last().map(String::as_str), Some(DEFAULT_SHRED_STAGE_PATH));
    }

    // ========================================================================
    // 8. ZERO-LEAK SECRET AUDIT Across Semantic Tree, Status, Logs & Audit Report
    // ========================================================================

    #[test]
    fn zero_secret_leak_audit_across_all_surfaces() {
        let sentinel_pass = "X9#UniqueSentinelPassphrase!8821";
        let sentinel_hmac = "Z7@UniqueSentinelHmacSecret!4490";

        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();

        // Enter secrets via semantic actions (as an AI agent or user would)
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PASSPHRASE,
                SemanticAction::SetValue(sentinel_pass)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CONFIRM_PASS,
                SemanticAction::SetValue(sentinel_pass)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ENCRYPT_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch to Hash & Sign and set HMAC secret
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_HASH, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_HMAC_KEY,
                SemanticAction::SetValue(sentinel_hmac)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SIGN_MAC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Export audit report
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_SHRED, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WRITE_AUDIT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Audit ALL 3 tabs of the semantic tree for secret redaction!
        for tab in Tab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            for node in tree.nodes() {
                assert!(
                    !node.label.contains(sentinel_pass) && !node.value.contains(sentinel_pass),
                    "PASS LEAK in node {} ({:?})",
                    node.id,
                    node.role
                );
                assert!(
                    !node.label.contains(sentinel_hmac) && !node.value.contains(sentinel_hmac),
                    "HMAC LEAK in node {} ({:?})",
                    node.id,
                    node.role
                );
                if matches!(node.id, NID_PASSPHRASE | NID_CONFIRM_PASS | NID_HMAC_KEY) {
                    assert_eq!(node.role, Role::Password);
                    assert_ne!(node.states & ST_SECRET, 0);
                    assert!(node.value.is_empty(), "password node must publish empty value");
                }
            }
        }

        // Audit status bar, activity log, semantic log, and exported markdown report
        assert!(!doc.status.contains(sentinel_pass));
        assert!(!doc.status.contains(sentinel_hmac));
        for entry in &doc.audit_log {
            assert!(!entry.detail.contains(sentinel_pass));
            assert!(!entry.detail.contains(sentinel_hmac));
            assert!(!entry.target.contains(sentinel_pass));
        }
        for e in doc.sem_log.entries() {
            assert!(!e.detail.contains(sentinel_pass), "PASS LEAK in sem_log: {:?}", e);
            assert!(!e.detail.contains(sentinel_hmac), "HMAC LEAK in sem_log: {:?}", e);
            assert!(!e.target.contains(sentinel_pass), "PASS LEAK in sem_log target: {:?}", e);
            assert!(!e.target.contains(sentinel_hmac), "HMAC LEAK in sem_log target: {:?}", e);
        }
        let audit_bytes = fs.read_file(DEFAULT_AUDIT_PATH, 65_536).unwrap();
        let audit_md = core::str::from_utf8(&audit_bytes).unwrap();
        assert!(audit_md.contains("# FileCrypt Cryptographic Audit Report"));
        assert!(!audit_md.contains(sentinel_pass));
        assert!(!audit_md.contains(sentinel_hmac));
    }

    // ========================================================================
    // 9. Full OS-Native Semantic Tree Invariants (All 3 Tabs, Zero Overlap, 35-80 Controls)
    // ========================================================================

    #[test]
    fn semantic_tree_all_tabs_strict_invariants_and_zero_overlap() {
        let mut doc = FileCryptDoc::new();
        for tab in Tab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert!(
                tree.len() <= 96,
                "Tab {:?} exceeds 96 nodes: {}",
                tab,
                tree.len()
            );

            let interactive_cnt = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=80).contains(&interactive_cnt),
                "Tab {:?} interactive control count {} outside 35..=80",
                tab,
                interactive_cnt
            );

            // Every non-controller node must be strictly below titlebar and sibling nodes pairwise non-overlapping!
            let nodes = tree.nodes();
            for (i, a) in nodes.iter().enumerate() {
                if a.id != NID_APP_CTL {
                    assert!(
                        a.rect.top >= TITLEBAR_H,
                        "Tab {:?} node {} ('{}') overlaps titlebar: {:?}",
                        tab,
                        a.id,
                        a.label,
                        a.rect
                    );
                }
                for b in &nodes[i + 1..] {
                    if a.parent_id == b.id || b.parent_id == a.id {
                        continue;
                    }
                    assert!(
                        !rects_overlap(a.rect, b.rect),
                        "Tab {:?} OVERLAPPING rects: node {} ('{}') {:?} vs node {} ('{}') {:?}",
                        tab,
                        a.id,
                        a.label,
                        a.rect,
                        b.id,
                        b.label,
                        b.rect
                    );
                }
            }
        }
    }

    // ========================================================================
    // 10. End-to-End Semantic Action Workflow Across All 3 Tabs
    // ========================================================================

    #[test]
    fn semantic_actions_end_to_end_encrypt_decrypt_hash_sign_shred_audit() {
        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();

        // Tab 0: Load demo key, select vault_demo.fmcrypt (row 3), decrypt it
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILE_ROW_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEMO_KEY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DECRYPT_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file("/home/vault_demo.dec", 4096).is_ok());

        // Encrypt quarterly_budget.csv (row 0)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILE_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ENCRYPT_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file("/home/quarterly_budget.csv.fmcrypt", 8192).is_ok());

        // Tab 1: Compare hash, export & verify manifest, sign & verify HMAC
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_HASH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let target_sha = doc.items[0].sha256_hex.clone();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EXPECTED_HASH,
                SemanticAction::SetValue(&target_sha)
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COMPARE_HASH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.compare_status, CompareStatus::Match);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MANIFEST, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VERIFY_MANIFEST, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HMAC_DEMO_KEY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SIGN_MAC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_VERIFY_MAC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mac_status, MacStatus::VerifiedOk);

        // Tab 2: Stage file, toggle confirm + unlink, execute shred, export audit, switch back to Tab 0
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_SHRED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE_SHRED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHRED_CONFIRM_CB, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHRED_UNLINK_CB, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXEC_SHRED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.last_shred_receipt.as_ref().unwrap().unlinked);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WRITE_AUDIT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file(DEFAULT_AUDIT_PATH, 65_536).is_ok());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_ENC, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_tab, Tab::EncryptDecrypt);
    }

    // ========================================================================
    // 11. Pointer Hit-Testing Alignment With Every Interactive Semantic Control
    // ========================================================================

    #[test]
    fn layout_hit_ui_aligns_with_every_interactive_semantic_node_on_all_tabs() {
        let mut doc = FileCryptDoc::new();
        for tab in Tab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            let vis_files = doc.visible_file_count();
            let vis_audit = doc.visible_audit_count();
            for node in tree.nodes() {
                if (node.states & ST_INTERACTIVE) == 0
                    || node.id == NID_APP_CTL
                    || node.role == Role::ScrollArea
                {
                    continue;
                }
                let cx = (node.rect.left + node.rect.right) / 2;
                let cy = (node.rect.top + node.rect.bottom) / 2;
                assert!(
                    crate::layout::hit_ui(cx, cy, tab, vis_files, vis_audit).is_some(),
                    "Tab {:?} interactive node {} ('{}') center ({cx},{cy}) did not hit any UiTarget",
                    tab,
                    node.id,
                    node.label
                );
            }
        }
    }

    // ========================================================================
    // 12. KDF High 4096, Tamper Test, Round-Trip & /home Directory Sync
    // ========================================================================

    #[test]
    fn kdf_high_4096_tamper_test_roundtrip_and_scope_filters() {
        use crate::model::{AuditFilter, FileScope, KdfPreset};
        use crate::semantic::{
            NID_AUDIT_FILTER_BASE, NID_ENC_TAMPER_TEST, NID_ENC_VERIFY_TAG, NID_FILTER_INPUT,
            NID_KDF_HIGH, NID_REFRESH_HOME, NID_ROUNDTRIP_BTN, NID_SCOPE_BASE,
        };

        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/extra_disk.txt", b"Disk payload on /home");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REFRESH_HOME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.items.iter().any(|it| it.name == "extra_disk.txt"));

        // Switch KDF to High 4096 and run Round-Trip Self-Test
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_KDF_HIGH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.kdf_preset, KdfPreset::High4096);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ROUNDTRIP_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            doc.last_inspected_header.as_ref().unwrap().iterations,
            4096
        );

        // Verify Tag & 1-Bit Tamper Test
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ENC_TAMPER_TEST, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.last_aead_note.contains("TAMPER TEST PASSED"));
        doc.select_item_by_id(4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ENC_VERIFY_TAG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.last_aead_note.contains("POLY1305 TAG AUTHENTIC"));

        // Scope & Search Filter
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SCOPE_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scope, FileScope::Encrypted);
        assert!(doc.filtered_item_indices().len() >= 2);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_FILTER_INPUT,
                SemanticAction::SetValue("vault")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_item_indices().len(), 1);

        // Audit filter on Tab 2
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_SHRED, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_AUDIT_FILTER_BASE + 1,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.audit_filter, AuditFilter::Aead);
        assert!(!doc.filtered_audit_indices().is_empty());
    }

    #[test]
    fn report_semantic_node_counts_for_summary() {
        let mut doc = FileCryptDoc::new();
        for tab in Tab::ALL {
            doc.active_tab = tab;
            let tree = build_semantic_tree(&doc);
            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            std::println!(
                "SEMANTIC_COUNT tab={:?} total={} interactive={}",
                tab,
                tree.len(),
                interactive
            );
            assert!(tree.len() <= 96);
            assert!((35..=80).contains(&interactive));
        }
    }

    // ========================================================================
    // 13. Semantic Control v3 Commands, SetValue Fallback, Scroll & Adjust
    // ========================================================================

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();

        let t0 = build_semantic_tree(&doc);
        t0.assert_valid_v3(WIN_W, WIN_H);
        let ctl = t0.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        let fl = t0.find(NID_FILE_LIST).expect("NID_FILE_LIST missing");
        assert_eq!(fl.role, Role::ScrollArea);
        assert_ne!(fl.states & CAP_SCROLL, 0);

        // Adjust KDF preset via SemanticAction::Adjust
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_KDF_FAST, SemanticAction::Adjust("4096")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.kdf_preset, crate::model::KdfPreset::High4096);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_KDF_FAST, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.kdf_preset, crate::model::KdfPreset::Fast1024);

        // Scroll file list & audit list
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILE_LIST, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILE_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // Execute comprehensive NID_APP_CTL command suite
        for cmd in [
            "kdf fast",
            "new.note",
            "sync",
            "refresh",
            "scope all",
            "filter clear",
            "file.select vault_demo.fmcrypt",
            "pass.demo",
            "verify_tag",
            "decrypt",
            "inspect",
            "inspect output",
            "file.select quarterly_budget.csv",
            "pass.generate",
            "opt confirm on",
            "opt aad on",
            "encrypt",
            "tamper_test",
            "roundtrip",
            "tab hash",
            "hash sha512",
            "hash sha256",
            "hash recompute",
            "expected fill",
            "hash compare",
            "manifest export",
            "manifest verify",
            "hmac.demo",
            "mac sign",
            "mac verify",
            "mac load",
            "tab shred",
            "shred stage",
            "shred arm",
            "shred unlink on",
            "shred verify_p3 on",
            "shred exec",
            "shred verify",
            "audit filter aead",
            "audit filter all",
            "audit scroll down",
            "audit scroll top",
            "audit export /home/cmd_audit.md",
            "zeroize",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "filecrypt command failed: {cmd}"
            );
        }

        // Scroll audit list directly via NID_AUDIT_LIST
        let t_shred = build_semantic_tree(&doc);
        t_shred.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_shred.find(NID_AUDIT_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUDIT_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("tab encrypt")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_tab, Tab::EncryptDecrypt);

        // Reject malformed or unlabelled secret commands cleanly
        for bad in ["", "unknown_verb", "tab invalid", "kdf 999", "pass.set raw_unlabelled", "hmac.set raw_unlabelled", "shred bogus"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        assert!(fs.read_file("/home/cmd_audit.md", 65_536).is_ok());
    }

    // ========================================================================
    // 14. Bounded Semantic Log v1 + Strict Passphrase/Key Redaction Verification
    // ========================================================================

    #[test]
    fn semantic_logger_bounded_and_passphrase_redaction_strict() {
        let secret_pw = "Vault-Ultra-Secret-Pass#9091!";
        let secret_hmac = "Hmac-Ultra-Secret-Key#7721!";

        let mut doc = FileCryptDoc::new();
        let mut fs = MemoryFs::new();
        let mut logger = SemanticLogger::new("filecrypt");

        // 1. SetValue on Role::Password nodes MUST redact automatically in dispatch_action_logged
        let t_enc = build_semantic_tree(&doc);
        assert_eq!(
            dispatch_action_logged(
                NID_PASSPHRASE,
                1,
                Some(SemanticAction::SetValue(secret_pw)),
                &mut logger,
                1000,
                Some(&t_enc),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // 2. Command pass.set password=<SECRET> & hmac.set secret=<SECRET> MUST also redact!
        let cmd_pw = format!("pass.set password={secret_pw}");
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                2,
                Some(SemanticAction::SetValue(&cmd_pw)),
                &mut logger,
                1100,
                Some(&t_enc),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        let cmd_hmac = format!("hmac.set secret={secret_hmac}");
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                3,
                Some(SemanticAction::Command(&cmd_hmac)),
                &mut logger,
                1200,
                Some(&t_enc),
                |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // 3. Verify ZERO occurrences of either secret across both logger & doc.sem_log & doc.status!
        for e in logger.entries().iter().chain(doc.sem_log.entries().iter()) {
            assert!(!e.detail.contains(secret_pw), "secret_pw leaked in log: {:?}", e);
            assert!(!e.detail.contains(secret_hmac), "secret_hmac leaked in log: {:?}", e);
            assert!(!e.target.contains(secret_pw), "secret_pw leaked in target: {:?}", e);
            assert!(!e.target.contains(secret_hmac), "secret_hmac leaked in target: {:?}", e);
        }
        assert!(!doc.status.contains(secret_pw));
        assert!(!doc.status.contains(secret_hmac));

        // 4. Standard bounded + redaction contract check
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    // ========================================================================
    // 15. Compact Semantic Control v3 JSON Schema (<= 8 KiB & Checked-In Sync)
    // ========================================================================

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = FileCryptDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "filecrypt schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"filecrypt\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "filecrypt schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in filecrypt/semantic.schema.json must match schema_json(&FileCryptDoc::new())"
        );
    }
}
