//! FileCrypt — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! bounded zero-leak semantic log integration, and `OP_SEMANTIC_ACT` router.
//! Exposes 35-80 labeled interactive controls per tab (`<= 96` total nodes),
//! enforces ZERO-LEAK `Role::Password` + `ST_SECRET` on all passphrase/key fields,
//! and guarantees strictly in-bounds, pairwise non-overlapping sibling `Rect`s.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};

pub use app_semantic::NID_APP_CTL;

use crate::crypto::to_hex;
use crate::engine::{now_ms, FileCryptDoc};
use crate::fs_ops::FileOps;
use crate::layout::{self, STATUS_RECT, VISIBLE_AUDIT_ROWS, VISIBLE_FILE_ROWS};
use crate::model::{
    safe_preview_snippet, AuditFilter, FileScope, FocusField, HashAlgo, KdfPreset, Tab,
};

// ============================================================================
// Stable Unique Non-Zero Semantic Node IDs (`NID_APP_CTL = 1` is reserved)
// ============================================================================

// Top bar (10..=17)
pub const NID_TAB_ENC: u32 = 10;
pub const NID_TAB_HASH: u32 = 11;
pub const NID_TAB_SHRED: u32 = 12;
pub const NID_KDF_FAST: u32 = 13;
pub const NID_KDF_HIGH: u32 = 14;
pub const NID_REFRESH_HOME: u32 = 15;
pub const NID_CLEAR_KEYS: u32 = 16;
pub const NID_RESET_DEMO: u32 = 17;

// Sidebar (19..=45)
pub const NID_FILE_LIST: u32 = 19;
pub const NID_SIDEBAR_HEADING: u32 = 20;
pub const NID_SCOPE_BASE: u32 = 21; // 21..=24
pub const NID_FILTER_INPUT: u32 = 25;
pub const NID_FILTER_CLEAR: u32 = 26;
pub const NID_FILE_ROW_BASE: u32 = 27; // 27..=34 (8 rows)
pub const NID_FILE_PREV: u32 = 35;
pub const NID_FILE_PAGE_LBL: u32 = 36;
pub const NID_FILE_NEXT: u32 = 37;
pub const NID_TARGET_PATH: u32 = 38;
pub const NID_OPEN_PATH: u32 = 39;
pub const NID_SYNC_HOME: u32 = 40;
pub const NID_NEW_NOTE: u32 = 41;

// Tab 0: Encrypt / Decrypt (50..=79)
pub const NID_ENC_TARGET_INFO: u32 = 50;
pub const NID_ENC_VERIFY_TAG: u32 = 51;
pub const NID_ENC_TAMPER_TEST: u32 = 52;
pub const NID_PASSPHRASE: u32 = 53;
pub const NID_GEN_PASS: u32 = 54;
pub const NID_CLEAR_PASS: u32 = 55;
pub const NID_CONFIRM_PASS: u32 = 56;
pub const NID_DEMO_KEY: u32 = 57;
pub const NID_ZEROIZE_ALL: u32 = 58;
pub const NID_STRENGTH_LBL: u32 = 59;
pub const NID_OPT_REQUIRE_CONFIRM: u32 = 60;
pub const NID_OPT_BIND_AAD: u32 = 61;
pub const NID_OPT_SAVE_HOME: u32 = 62;
pub const NID_OPT_AUTO_VERIFY: u32 = 63;
pub const NID_ENCRYPT_BTN: u32 = 64;
pub const NID_DECRYPT_BTN: u32 = 65;
pub const NID_ROUNDTRIP_BTN: u32 = 66;
pub const NID_ENC_EXPORT_AUDIT: u32 = 67;
pub const NID_AEAD_INSPECTOR: u32 = 68;
pub const NID_INSPECT_BTN: u32 = 69;
pub const NID_SELECT_OUTPUT: u32 = 70;
pub const NID_GOTO_HASH: u32 = 71;
pub const NID_GOTO_SHRED: u32 = 72;
pub const NID_COPY_TAG: u32 = 73;

// Tab 1: Hash & Sign (80..=114)
pub const NID_HASH_ALGO_BASE: u32 = 80; // 80..=83
pub const NID_RECOMPUTE_HASH: u32 = 84;
pub const NID_DIGEST_SHA256_LBL: u32 = 85;
pub const NID_COPY_SHA256: u32 = 86;
pub const NID_DIGEST_SHA512_LBL: u32 = 87;
pub const NID_COPY_SHA512: u32 = 88;
pub const NID_DIGEST_CRC32_LBL: u32 = 89;
pub const NID_COPY_CRC32: u32 = 90;
pub const NID_EXPECTED_HASH: u32 = 91;
pub const NID_FILL_EXPECTED: u32 = 92;
pub const NID_CLEAR_EXPECTED: u32 = 93;
pub const NID_COMPARE_HASH: u32 = 94;
pub const NID_EXPORT_MANIFEST: u32 = 95;
pub const NID_VERIFY_MANIFEST: u32 = 96;
pub const NID_MUTATE_EXPECTED: u32 = 97;
pub const NID_HMAC_KEY: u32 = 98;
pub const NID_HMAC_DEMO_KEY: u32 = 99;
pub const NID_HMAC_CLEAR_KEY: u32 = 100;
pub const NID_SIGN_MAC: u32 = 101;
pub const NID_VERIFY_MAC: u32 = 102;
pub const NID_LOAD_MAC: u32 = 103;
pub const NID_OPT_HMAC_FALLBACK: u32 = 104;
pub const NID_MAC_INSPECTOR: u32 = 105;
pub const NID_COPY_MAC: u32 = 106;
pub const NID_HASH_GOTO_ENC: u32 = 107;
pub const NID_HASH_GOTO_SHRED: u32 = 108;
pub const NID_HASH_EXPORT_AUDIT: u32 = 109;

// Tab 2: Secure Shred & Audit (120..=149)
pub const NID_SHRED_TARGET_LBL: u32 = 120;
pub const NID_SHRED_CONFIRM_CB: u32 = 121;
pub const NID_SHRED_UNLINK_CB: u32 = 122;
pub const NID_SHRED_VERIFY_CB: u32 = 123;
pub const NID_STAGE_SHRED: u32 = 124;
pub const NID_EXEC_SHRED: u32 = 125;
pub const NID_VERIFY_SHRED: u32 = 126;
pub const NID_DISARM_SHRED: u32 = 127;
pub const NID_SHRED_RECEIPT_LBL: u32 = 128;
pub const NID_AUDIT_FILTER_BASE: u32 = 129; // 129..=132
pub const NID_AUDIT_PREV: u32 = 133;
pub const NID_AUDIT_NEXT: u32 = 134;
pub const NID_AUDIT_CLEAR: u32 = 135;
pub const NID_AUDIT_EXPORT_TOP: u32 = 136;
pub const NID_AUDIT_ROW_BASE: u32 = 137; // 137..=142 (6 rows)
pub const NID_AUDIT_PATH: u32 = 143;
pub const NID_WRITE_AUDIT: u32 = 144;
pub const NID_AUDIT_GOTO_ENC: u32 = 145;
pub const NID_AUDIT_LIST: u32 = 146;

// Status Bar
pub const NID_STATUS: u32 = 200;

/// Complete zero-leak declarative Semantic Control v3 command surface for FileCrypt.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<encrypt|hash|shred>",
        summary: "Switch active studio tab",
    },
    CommandSpec {
        verb: "kdf",
        args: "<fast|high|1024|4096>",
        summary: "Set PBKDF2 iterations preset",
    },
    CommandSpec {
        verb: "scope",
        args: "<all|demo|home|encrypted>",
        summary: "Filter sidebar file scope",
    },
    CommandSpec {
        verb: "filter",
        args: "<query|clear>",
        summary: "Filter workspace files",
    },
    CommandSpec {
        verb: "file.select",
        args: "<id|row|name>",
        summary: "Select workspace file",
    },
    CommandSpec {
        verb: "file.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll workspace file list",
    },
    CommandSpec {
        verb: "open",
        args: "<path>",
        summary: "Open /home file into workspace",
    },
    CommandSpec {
        verb: "sync",
        args: "",
        summary: "Sync selected file to /home",
    },
    CommandSpec {
        verb: "refresh",
        args: "",
        summary: "Refresh /home directory listing",
    },
    CommandSpec {
        verb: "new.note",
        args: "",
        summary: "Create /home/secret_note.txt",
    },
    CommandSpec {
        verb: "reset_demo",
        args: "",
        summary: "Reset 4-item showcase workspace",
    },
    CommandSpec {
        verb: "pass.set",
        args: "password=<SECRET>",
        summary: "Set masked passphrase (redacted)",
    },
    CommandSpec {
        verb: "confirm.set",
        args: "password=<SECRET>",
        summary: "Set masked confirm key (redacted)",
    },
    CommandSpec {
        verb: "pass.generate",
        args: "",
        summary: "Generate CSPRNG passphrase",
    },
    CommandSpec {
        verb: "pass.demo",
        args: "",
        summary: "Load demo vault passphrase",
    },
    CommandSpec {
        verb: "pass.clear",
        args: "",
        summary: "Zeroize passphrase buffers",
    },
    CommandSpec {
        verb: "hmac.set",
        args: "secret=<SECRET>",
        summary: "Set masked HMAC key (redacted)",
    },
    CommandSpec {
        verb: "hmac.demo",
        args: "",
        summary: "Load demo HMAC signing key",
    },
    CommandSpec {
        verb: "zeroize",
        args: "",
        summary: "Zeroize all secret buffers",
    },
    CommandSpec {
        verb: "opt",
        args: "<confirm|aad|save_home|auto_verify|hmac_fallback> <on|off|toggle>",
        summary: "Toggle encryption/HMAC option",
    },
    CommandSpec {
        verb: "encrypt",
        args: "",
        summary: "ChaCha20-Poly1305 AEAD encrypt",
    },
    CommandSpec {
        verb: "decrypt",
        args: "",
        summary: "Decrypt .fmcrypt container",
    },
    CommandSpec {
        verb: "verify_tag",
        args: "",
        summary: "Verify Poly1305 AEAD tag",
    },
    CommandSpec {
        verb: "tamper_test",
        args: "",
        summary: "Run 1-bit ciphertext tamper test",
    },
    CommandSpec {
        verb: "roundtrip",
        args: "",
        summary: "Run AEAD round-trip self-test",
    },
    CommandSpec {
        verb: "inspect",
        args: "[output]",
        summary: "Inspect container or select output",
    },
    CommandSpec {
        verb: "hash",
        args: "<sha256|sha512|crc32|hmac|recompute|compare>",
        summary: "Set algo, recompute, or compare",
    },
    CommandSpec {
        verb: "expected",
        args: "<hex|fill|clear|flip>",
        summary: "Set, fill, clear, or flip digest",
    },
    CommandSpec {
        verb: "manifest",
        args: "<export|verify>",
        summary: "Export or verify SHA-256 manifest",
    },
    CommandSpec {
        verb: "mac",
        args: "<sign|verify|load>",
        summary: "Sign, verify, or load .mac file",
    },
    CommandSpec {
        verb: "shred",
        args: "<stage|arm|disarm|exec|verify|unlink|verify_p3>",
        summary: "Control 3-pass secure shredder",
    },
    CommandSpec {
        verb: "audit",
        args: "<filter|scroll|clear|export> [arg]",
        summary: "Filter, scroll, clear, or export audit",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh non-secret status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FileCrypt.
pub fn schema_json(doc: &FileCryptDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("filecrypt", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced during a semantic action closure into the live logger.
#[allow(dead_code)]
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

/// Build the bounded (`<= 96` nodes, `35-80` interactive controls) zero-leak OS-Native Semantic UI v3 Tree.
pub fn build_semantic_tree(doc: &FileCryptDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`) — strictly non-secret summary!
    let sel_name = doc
        .selected_item()
        .map(|it| it.name.as_str())
        .unwrap_or("None");
    let ctl_summary = format!(
        "{} | {} | {} | {} files | KEYS MASKED",
        doc.active_tab.short_name(),
        sel_name,
        doc.kdf_preset.short_badge(),
        doc.items.len()
    );
    tree.app_control(layout::app_control_rect(), "FileCrypt Control", &ctl_summary);

    // 1. Top Bar (8 interactive controls)
    for (i, tab) in Tab::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_TAB_ENC + i as u32,
            layout::tab_rect(i),
            tab.label(),
            doc.active_tab == tab,
            false,
        );
    }
    tree.button(
        NID_KDF_FAST,
        layout::kdf_fast_rect(),
        "PBKDF2 Fast Preset (1024 iterations)",
        true,
        doc.kdf_preset == KdfPreset::Fast1024,
    );
    tree.button(
        NID_KDF_HIGH,
        layout::kdf_high_rect(),
        "PBKDF2 High Preset (4096 iterations)",
        true,
        doc.kdf_preset == KdfPreset::High4096,
    );
    tree.button(
        NID_REFRESH_HOME,
        layout::refresh_home_rect(),
        "Refresh /home Directory",
        true,
        false,
    );
    tree.button(
        NID_CLEAR_KEYS,
        layout::clear_keys_rect(),
        "Zeroize All Secret Keys",
        true,
        false,
    );
    tree.button(
        NID_RESET_DEMO,
        layout::reset_demo_rect(),
        "Reset Showcase Demo Files",
        true,
        false,
    );

    // 2. Left Sidebar — Workspace & /home File Browser
    tree.heading(
        NID_SIDEBAR_HEADING,
        layout::sidebar_heading_rect(),
        "Workspace & /home Files",
    );
    for (i, scope) in FileScope::ALL.iter().copied().enumerate() {
        let lbl = format!("Filter Scope: {}", scope.label());
        tree.button(
            NID_SCOPE_BASE + i as u32,
            layout::scope_rect(i),
            &lbl,
            true,
            doc.scope == scope,
        );
    }
    tree.textbox(
        NID_FILTER_INPUT,
        layout::filter_input_rect(),
        "Filter Workspace Files",
        &doc.file_filter,
        doc.focus == FocusField::FileFilter,
    );
    tree.button(
        NID_FILTER_CLEAR,
        layout::filter_clear_rect(),
        "Clear File Filter",
        !doc.file_filter.is_empty(),
        false,
    );

    let filtered = doc.filtered_item_indices();
    let vis_files = filtered
        .len()
        .saturating_sub(doc.file_scroll)
        .min(VISIBLE_FILE_ROWS);
    let page_txt = format!(
        "{}-{} / {}",
        if filtered.is_empty() { 0 } else { doc.file_scroll + 1 },
        doc.file_scroll + vis_files,
        filtered.len()
    );
    tree.scrollarea(
        NID_FILE_LIST,
        layout::file_list_rect(),
        "Workspace File List",
        &page_txt,
    );
    for row in 0..vis_files {
        let item = &doc.items[filtered[doc.file_scroll + row]];
        let sha_short = &item.sha256_hex[..item.sha256_hex.len().min(12)];
        let val = format!(
            "[{}] {} B | sha256:{}",
            item.badge_tag(),
            item.data.len(),
            sha_short
        );
        tree.list_item_in(
            NID_FILE_ROW_BASE + row as u32,
            NID_FILE_LIST,
            layout::file_row_rect(row),
            &item.name,
            &val,
            item.id == doc.selected_id,
        );
    }

    tree.button(
        NID_FILE_PREV,
        layout::file_prev_rect(),
        "Previous File Page",
        doc.file_scroll > 0,
        false,
    );
    tree.label_val(
        NID_FILE_PAGE_LBL,
        layout::file_page_label_rect(),
        "Files",
        &page_txt,
    );
    tree.button(
        NID_FILE_NEXT,
        layout::file_next_rect(),
        "Next File Page",
        doc.file_scroll + VISIBLE_FILE_ROWS < filtered.len(),
        false,
    );
    tree.textbox(
        NID_TARGET_PATH,
        layout::target_path_rect(),
        "Target /home File Path",
        &doc.target_path_input,
        doc.focus == FocusField::TargetPath,
    );
    tree.button(
        NID_OPEN_PATH,
        layout::open_path_rect(),
        "Open /home File Path",
        true,
        false,
    );
    tree.button(
        NID_SYNC_HOME,
        layout::sync_home_rect(),
        "Sync Selected File to /home",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_NEW_NOTE,
        layout::new_note_rect(),
        "Create Sample /home Note",
        true,
        false,
    );

    // 3. Active Tab Main Area
    match doc.active_tab {
        Tab::EncryptDecrypt => build_tab_encrypt(doc, &mut tree),
        Tab::HashSign => build_tab_hash(doc, &mut tree),
        Tab::ShredAudit => build_tab_shred(doc, &mut tree),
    }

    // 4. Bottom Status Bar (strictly non-secret)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn build_tab_encrypt(doc: &FileCryptDoc, tree: &mut SemanticTree) {
    let target_val = if let Some(it) = doc.selected_item() {
        format!(
            "{} ({} B) | {} | SHA-256:{}...",
            it.name,
            it.data.len(),
            it.aead_state.badge(),
            &it.sha256_hex[..it.sha256_hex.len().min(16)]
        )
    } else {
        String::from("No file selected")
    };
    tree.label_val(
        NID_ENC_TARGET_INFO,
        layout::enc_target_info_rect(),
        "Selected Target",
        &target_val,
    );
    tree.button(
        NID_ENC_VERIFY_TAG,
        layout::enc_verify_tag_rect(),
        "Verify AEAD Poly1305 Tag",
        true,
        false,
    );
    tree.button(
        NID_ENC_TAMPER_TEST,
        layout::enc_tamper_test_rect(),
        "1-Bit Ciphertext Tamper Test",
        true,
        false,
    );

    // ZERO-LEAK SECRET INPUTS: Role::Password + ST_SECRET, empty semantic value!
    tree.password(
        NID_PASSPHRASE,
        layout::passphrase_input_rect(),
        "Encryption Passphrase (Secret)",
        doc.focus == FocusField::Passphrase,
    );
    tree.button(
        NID_GEN_PASS,
        layout::gen_pass_rect(),
        "Generate Strong CSPRNG Passphrase",
        true,
        false,
    );
    tree.button(
        NID_CLEAR_PASS,
        layout::clear_pass_rect(),
        "Clear Passphrase Buffers",
        true,
        false,
    );
    tree.password(
        NID_CONFIRM_PASS,
        layout::confirm_input_rect(),
        "Confirm Passphrase (Secret)",
        doc.focus == FocusField::ConfirmPassphrase,
    );
    tree.button(
        NID_DEMO_KEY,
        layout::demo_key_rect(),
        "Load Demo Vault Key",
        true,
        false,
    );
    tree.button(
        NID_ZEROIZE_ALL,
        layout::zeroize_all_rect(),
        "Volatile-Zeroize All Keys",
        true,
        false,
    );

    let st = doc.passphrase_strength();
    let strength_val = format!(
        "{} ({}/100, ~{} bits) | Match:{} | {}",
        st.label,
        st.score,
        st.entropy_bits,
        if doc.passphrases_match() { "YES" } else { "NO" },
        doc.kdf_preset.short_badge()
    );
    tree.label_val(
        NID_STRENGTH_LBL,
        layout::strength_label_rect(),
        "Passphrase Strength",
        &strength_val,
    );

    tree.checkbox(
        NID_OPT_REQUIRE_CONFIRM,
        layout::opt_require_confirm_rect(),
        "Require Passphrase Confirm Match",
        doc.require_confirm,
        true,
    );
    tree.checkbox(
        NID_OPT_BIND_AAD,
        layout::opt_bind_aad_rect(),
        "Bind FMCR1 Header as AAD",
        doc.bind_header_aad,
        true,
    );
    tree.checkbox(
        NID_OPT_SAVE_HOME,
        layout::opt_save_home_rect(),
        "Save Output File to /home",
        doc.save_output_to_home,
        true,
    );
    tree.checkbox(
        NID_OPT_AUTO_VERIFY,
        layout::opt_auto_verify_rect(),
        "Auto-Verify After Encrypt",
        doc.auto_verify_roundtrip,
        true,
    );

    tree.button(
        NID_ENCRYPT_BTN,
        layout::encrypt_btn_rect(),
        "Encrypt Selected File to .fmcrypt",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_DECRYPT_BTN,
        layout::decrypt_btn_rect(),
        "Decrypt .fmcrypt to .dec",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_ROUNDTRIP_BTN,
        layout::roundtrip_btn_rect(),
        "Run AEAD Round-Trip Self-Test",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_ENC_EXPORT_AUDIT,
        layout::enc_export_audit_rect(),
        "Export Audit Report (.md)",
        true,
        false,
    );

    let insp_val = if let Some(hdr) = &doc.last_inspected_header {
        format!(
            "{} | FMCR1 PBKDF2-{} | Nonce:{} | Tag:{}",
            doc.last_inspected_name,
            hdr.iterations,
            &to_hex(&hdr.nonce)[..12],
            &to_hex(&hdr.tag)[..16]
        )
    } else if let Some(it) = doc.selected_item() {
        safe_preview_snippet(&it.data, 72)
    } else {
        String::from("No FMCR1 container inspected")
    };
    tree.label_val(
        NID_AEAD_INSPECTOR,
        layout::aead_inspector_label_rect(),
        "AEAD Tag & Nonce Inspector",
        &insp_val,
    );

    tree.button(
        NID_INSPECT_BTN,
        layout::inspect_btn_rect(),
        "Inspect Container Header",
        true,
        false,
    );
    tree.button(
        NID_SELECT_OUTPUT,
        layout::select_output_rect(),
        "Select Last Output File",
        doc.last_output_item_id.is_some(),
        false,
    );
    tree.button(
        NID_GOTO_HASH,
        layout::goto_hash_rect(),
        "Open in Hash & Sign Tab",
        true,
        false,
    );
    tree.button(
        NID_GOTO_SHRED,
        layout::goto_shred_rect(),
        "Open in Secure Shred Tab",
        true,
        false,
    );
    tree.button(
        NID_COPY_TAG,
        layout::copy_tag_rect(),
        "Copy Poly1305 Tag Hex",
        doc.last_inspected_header.is_some(),
        false,
    );
}

fn build_tab_hash(doc: &FileCryptDoc, tree: &mut SemanticTree) {
    for (i, algo) in HashAlgo::ALL.iter().copied().enumerate() {
        let lbl = format!("Digest Algorithm: {}", algo.label());
        tree.button(
            NID_HASH_ALGO_BASE + i as u32,
            layout::hash_algo_rect(i),
            &lbl,
            true,
            doc.hash_algo == algo,
        );
    }
    tree.button(
        NID_RECOMPUTE_HASH,
        layout::recompute_hash_rect(),
        "Recompute All Checksums",
        doc.selected_item().is_some(),
        false,
    );

    let (s256, s512, c32) = match doc.selected_item() {
        Some(it) => (
            it.sha256_hex.as_str(),
            it.sha512_256_hex.as_str(),
            it.crc32_hex.as_str(),
        ),
        None => ("-", "-", "-"),
    };
    tree.label_val(
        NID_DIGEST_SHA256_LBL,
        layout::digest_sha256_label_rect(),
        "SHA-256",
        s256,
    );
    tree.button(
        NID_COPY_SHA256,
        layout::copy_sha256_rect(),
        "Copy SHA-256 Hex",
        doc.selected_item().is_some(),
        false,
    );
    tree.label_val(
        NID_DIGEST_SHA512_LBL,
        layout::digest_sha512_label_rect(),
        "SHA-512/256",
        s512,
    );
    tree.button(
        NID_COPY_SHA512,
        layout::copy_sha512_rect(),
        "Copy SHA-512/256 Hex",
        doc.selected_item().is_some(),
        false,
    );
    tree.label_val(
        NID_DIGEST_CRC32_LBL,
        layout::digest_crc32_label_rect(),
        "CRC-32",
        c32,
    );
    tree.button(
        NID_COPY_CRC32,
        layout::copy_crc32_rect(),
        "Copy CRC-32 Hex",
        doc.selected_item().is_some(),
        false,
    );

    tree.textbox(
        NID_EXPECTED_HASH,
        layout::expected_hash_input_rect(),
        "Expected Hash Hex",
        &doc.expected_hash_input,
        doc.focus == FocusField::ExpectedHash,
    );
    tree.button(
        NID_FILL_EXPECTED,
        layout::fill_expected_rect(),
        "Fill Expected With Current Hash",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_CLEAR_EXPECTED,
        layout::clear_expected_rect(),
        "Clear Expected Hash",
        !doc.expected_hash_input.is_empty(),
        false,
    );
    let cmp_lbl = format!("Compare Digest ({})", doc.compare_status.badge());
    tree.button(
        NID_COMPARE_HASH,
        layout::compare_hash_rect(),
        &cmp_lbl,
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MANIFEST,
        layout::export_manifest_rect(),
        "Export /home/checksums.sha256 Manifest",
        true,
        false,
    );
    tree.button(
        NID_VERIFY_MANIFEST,
        layout::verify_manifest_rect(),
        "Verify /home/checksums.sha256",
        true,
        false,
    );
    tree.button(
        NID_MUTATE_EXPECTED,
        layout::mutate_expected_rect(),
        "Flip Expected Bit (Mismatch Test)",
        true,
        false,
    );

    // ZERO-LEAK SECRET HMAC KEY: Role::Password + ST_SECRET!
    tree.password(
        NID_HMAC_KEY,
        layout::hmac_key_input_rect(),
        "HMAC-SHA256 Signing Key (Secret)",
        doc.focus == FocusField::HmacKey,
    );
    tree.button(
        NID_HMAC_DEMO_KEY,
        layout::hmac_demo_key_rect(),
        "Load Demo HMAC Key",
        true,
        false,
    );
    tree.button(
        NID_HMAC_CLEAR_KEY,
        layout::hmac_clear_key_rect(),
        "Zeroize HMAC Key",
        true,
        false,
    );
    tree.button(
        NID_SIGN_MAC,
        layout::sign_mac_rect(),
        "Sign Detached .mac (HMAC-SHA256)",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_VERIFY_MAC,
        layout::verify_mac_rect(),
        "Verify Detached .mac Signature",
        doc.selected_item().is_some(),
        false,
    );
    tree.button(
        NID_LOAD_MAC,
        layout::load_mac_rect(),
        "Load .mac Signature File",
        doc.selected_item().is_some(),
        false,
    );
    tree.checkbox(
        NID_OPT_HMAC_FALLBACK,
        layout::opt_hmac_fallback_rect(),
        "Use Passphrase If HMAC Key Empty",
        doc.hmac_fallback_passphrase,
        true,
    );

    let mac_val = if doc.last_mac_hex.is_empty() {
        format!("Status: {} | Click Sign -> .mac", doc.mac_status.badge())
    } else {
        format!(
            "{} | {} | MAC:{}...",
            doc.mac_status.badge(),
            doc.last_mac_target,
            &doc.last_mac_hex[..doc.last_mac_hex.len().min(24)]
        )
    };
    tree.label_val(
        NID_MAC_INSPECTOR,
        layout::mac_inspector_label_rect(),
        "HMAC-SHA256 Detached Signature",
        &mac_val,
    );

    tree.button(
        NID_COPY_MAC,
        layout::copy_mac_rect(),
        "Copy HMAC Tag Hex",
        !doc.last_mac_hex.is_empty(),
        false,
    );
    tree.button(
        NID_HASH_GOTO_ENC,
        layout::hash_goto_enc_rect(),
        "Go to Encrypt / Decrypt Tab",
        true,
        false,
    );
    tree.button(
        NID_HASH_GOTO_SHRED,
        layout::hash_goto_shred_rect(),
        "Go to Secure Shred Tab",
        true,
        false,
    );
    tree.button(
        NID_HASH_EXPORT_AUDIT,
        layout::hash_export_audit_rect(),
        "Export Audit Report (.md)",
        true,
        false,
    );
}

fn build_tab_shred(doc: &FileCryptDoc, tree: &mut SemanticTree) {
    let target_val = if let Some(it) = doc.selected_item() {
        format!(
            "{} ({} B, {}) | Guard: {}",
            it.path,
            it.data.len(),
            if it.on_disk { "on /home" } else { "workspace only" },
            if doc.shred_confirmed { "ARMED" } else { "LOCKED" }
        )
    } else {
        String::from("No file selected")
    };
    tree.label_val(
        NID_SHRED_TARGET_LBL,
        layout::shred_target_label_rect(),
        "3-Pass Shred Target",
        &target_val,
    );

    tree.checkbox(
        NID_SHRED_CONFIRM_CB,
        layout::shred_confirm_cb_rect(),
        "Confirm 3-Pass Destructive Shred",
        doc.shred_confirmed,
        true,
    );
    tree.checkbox(
        NID_SHRED_UNLINK_CB,
        layout::shred_unlink_cb_rect(),
        "Unlink After Wipe (-u)",
        doc.shred_unlink_after,
        true,
    );
    tree.checkbox(
        NID_SHRED_VERIFY_CB,
        layout::shred_verify_cb_rect(),
        "Verify Pass-3 Hash",
        doc.shred_verify_pass3,
        true,
    );

    tree.button(
        NID_STAGE_SHRED,
        layout::stage_shred_rect(),
        "Stage /home Test File for Shred",
        true,
        false,
    );
    tree.button(
        NID_EXEC_SHRED,
        layout::exec_shred_rect(),
        "Execute 3-Pass Secure Shred",
        true,
        doc.shred_confirmed,
    );
    tree.button(
        NID_VERIFY_SHRED,
        layout::verify_shred_rect(),
        "Verify Wiped Disk Bytes",
        doc.last_shred_receipt.is_some(),
        false,
    );
    tree.button(
        NID_DISARM_SHRED,
        layout::disarm_shred_rect(),
        "Disarm Shred Safety Guard",
        doc.shred_confirmed,
        false,
    );

    let receipt_val = if let Some(rec) = &doc.last_shred_receipt {
        format!(
            "{} | {} B | P1:{} P2:{} P3:{} ({}...) | unlinked={}",
            rec.target_path,
            rec.bytes_wiped,
            rec.pass1_zeros_ok,
            rec.pass2_ones_ok,
            rec.pass3_prng_ok,
            rec.pass3_sha256_prefix,
            rec.unlinked
        )
    } else {
        String::from("No shred executed yet — 0x00 -> 0xFF -> ChaCha20 PRNG")
    };
    tree.label_val(
        NID_SHRED_RECEIPT_LBL,
        layout::shred_receipt_label_rect(),
        "Shred Receipt",
        &receipt_val,
    );

    for (i, flt) in AuditFilter::ALL.iter().copied().enumerate() {
        let lbl = format!("Audit Filter: {}", flt.label());
        tree.button(
            NID_AUDIT_FILTER_BASE + i as u32,
            layout::audit_filter_rect(i),
            &lbl,
            true,
            doc.audit_filter == flt,
        );
    }
    let audit_idx = doc.filtered_audit_indices();
    tree.button(
        NID_AUDIT_PREV,
        layout::audit_prev_rect(),
        "Newer Audit Entries",
        doc.audit_scroll > 0,
        false,
    );
    tree.button(
        NID_AUDIT_NEXT,
        layout::audit_next_rect(),
        "Older Audit Entries",
        doc.audit_scroll + VISIBLE_AUDIT_ROWS < audit_idx.len(),
        false,
    );
    tree.button(
        NID_AUDIT_CLEAR,
        layout::audit_clear_rect(),
        "Clear Activity Log",
        true,
        false,
    );
    tree.button(
        NID_AUDIT_EXPORT_TOP,
        layout::audit_export_top_rect(),
        "Export Audit (.md)",
        true,
        false,
    );

    let vis_audit = audit_idx
        .len()
        .saturating_sub(doc.audit_scroll)
        .min(VISIBLE_AUDIT_ROWS);
    let audit_val = format!("{} events (offset {})", audit_idx.len(), doc.audit_scroll);
    tree.scrollarea(
        NID_AUDIT_LIST,
        layout::audit_list_rect(),
        "Cryptographic Audit Log",
        &audit_val,
    );
    for row in 0..vis_audit {
        let entry = &doc.audit_log[audit_idx[doc.audit_scroll + row]];
        let lbl = format!(
            "#{} [{}] {}",
            entry.seq,
            entry.category.tag(),
            entry.target
        );
        tree.list_item_in(
            NID_AUDIT_ROW_BASE + row as u32,
            NID_AUDIT_LIST,
            layout::audit_row_rect(row),
            &lbl,
            &entry.detail,
            entry.seq == doc.selected_audit_seq,
        );
    }

    tree.textbox(
        NID_AUDIT_PATH,
        layout::audit_path_input_rect(),
        "Audit Report Export Path",
        &doc.audit_path_input,
        doc.focus == FocusField::AuditPath,
    );
    tree.button(
        NID_WRITE_AUDIT,
        layout::write_audit_btn_rect(),
        "Write Audit Markdown Report",
        true,
        false,
    );
    tree.button(
        NID_AUDIT_GOTO_ENC,
        layout::audit_goto_enc_rect(),
        "Open Encrypt / Decrypt Tab",
        true,
        false,
    );
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!cur)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_file_scroll(doc: &mut FileCryptDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = doc.filtered_item_indices().len();
    let max_scroll = total.saturating_sub(VISIBLE_FILE_ROWS);
    if verb_eq(s, "up") {
        doc.file_scroll = doc.file_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        doc.file_scroll = (doc.file_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.file_scroll = doc.file_scroll.saturating_sub(VISIBLE_FILE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.file_scroll = (doc.file_scroll + VISIBLE_FILE_ROWS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.file_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.file_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, doc.file_scroll as i32, 1, 0, max_scroll as i32)
    {
        doc.file_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("File list scroll {}/{}", doc.file_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_audit_scroll(doc: &mut FileCryptDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = doc.filtered_audit_indices().len();
    let max_scroll = total.saturating_sub(VISIBLE_AUDIT_ROWS);
    if verb_eq(s, "up") {
        doc.audit_scroll = doc.audit_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        doc.audit_scroll = (doc.audit_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.audit_scroll = doc.audit_scroll.saturating_sub(VISIBLE_AUDIT_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.audit_scroll = (doc.audit_scroll + VISIBLE_AUDIT_ROWS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.audit_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.audit_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, doc.audit_scroll as i32, 1, 0, max_scroll as i32)
    {
        doc.audit_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Audit scroll {}/{}", doc.audit_scroll, max_scroll);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command against `FileCryptDoc` and `FileOps`.
/// Strictly zero-leak: passphrases and HMAC keys MUST use `password=<SECRET>` / `secret=<SECRET>`
/// and are NEVER written to `status`, `audit_log`, or `sem_log`.
pub fn execute_command<F: FileOps>(
    doc: &mut FileCryptDoc,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let ts = now_ms();
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.empty", "filecrypt", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tab") {
        let t = args.trim();
        let tab = if verb_eq(t, "encrypt") || verb_eq(t, "decrypt") || verb_eq(t, "enc") || t == "0" {
            Tab::EncryptDecrypt
        } else if verb_eq(t, "hash") || verb_eq(t, "sign") || t == "1" {
            Tab::HashSign
        } else if verb_eq(t, "shred") || verb_eq(t, "audit") || t == "2" {
            Tab::ShredAudit
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.active_tab = tab;
        doc.focus = FocusField::None;
        doc.status = format!("Switched to {}", tab.label());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", tab.short_name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "kdf") {
        let t = args.trim();
        if verb_eq(t, "fast") || t == "1024" {
            doc.kdf_preset = KdfPreset::Fast1024;
        } else if verb_eq(t, "high") || t == "4096" {
            doc.kdf_preset = KdfPreset::High4096;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!("KDF set to {}", doc.kdf_preset.short_badge());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "kdf", doc.kdf_preset.short_badge(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scope") {
        let t = args.trim();
        let sc = if verb_eq(t, "all") {
            FileScope::All
        } else if verb_eq(t, "demo") {
            FileScope::Demo
        } else if verb_eq(t, "home") || verb_eq(t, "/home") {
            FileScope::HomeDisk
        } else if verb_eq(t, "encrypted") || verb_eq(t, "aead") {
            FileScope::Encrypted
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.scope = sc;
        doc.file_scroll = 0;
        doc.status = format!("File scope: {}", sc.label());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "scope", sc.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() || verb_eq(q, "clear") {
            doc.file_filter.clear();
            doc.file_scroll = 0;
            doc.status = String::from("Cleared file filter");
        } else {
            doc.file_filter = String::from(q);
            doc.file_scroll = 0;
            doc.status = format!("Filtered files ({} match)", doc.filtered_item_indices().len());
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "filter", "files", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.select") || verb_eq(verb, "select") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(num) = q.parse::<u32>() {
            if doc.select_item_by_id(num) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.select", &format!("#{num}"), "ok");
                return SemanticOutcome::Ok;
            }
            if doc.select_visible_row(num as usize) {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.select", &format!("row={num}"), "ok");
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::NotFound;
        }
        if let Some(id) = doc
            .items
            .iter()
            .find(|it| it.name.eq_ignore_ascii_case(q) || it.path.eq_ignore_ascii_case(q))
            .map(|it| it.id)
        {
            doc.select_item_by_id(id);
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.select", q, &format!("#{id}"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "file.scroll") {
        let out = handle_file_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.scroll", "Workspace File List", args);
        }
        return out;
    }

    if verb_eq(verb, "open") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote_if_wrapped(args));
        if !p.is_empty() {
            doc.target_path_input = String::from(p);
        }
        let _ = doc.open_target_path(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "open", &doc.target_path_input.clone(), "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sync") {
        let _ = doc.sync_selected_to_home(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "sync", "home", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "refresh") {
        doc.refresh_home_dir(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "refresh", "/home", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new.note") {
        let _ = doc.create_sample_home_note(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "new.note", "/home/secret_note.txt", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset_demo") {
        doc.reset_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset_demo", "workspace", "ok");
        return SemanticOutcome::Ok;
    }

    // ZERO-LEAK SECRET COMMANDS: require `password=` or `secret=` so `app_semantic` redacts
    // the raw command line automatically, and NEVER echo secret args anywhere!
    if verb_eq(verb, "pass.set") {
        let Some(pw) = parse_kv_arg(args, "password") else {
            doc.status = String::from("Usage: pass.set password=<SECRET> (or SetValue on Password node)");
            return SemanticOutcome::Unsupported;
        };
        doc.set_passphrase(pw);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "confirm.set") {
        let Some(pw) = parse_kv_arg(args, "password") else {
            doc.status = String::from("Usage: confirm.set password=<SECRET>");
            return SemanticOutcome::Unsupported;
        };
        doc.set_confirm_passphrase(pw);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pass.generate") || verb_eq(verb, "keygen") {
        doc.generate_strong_passphrase();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pass.demo") {
        doc.load_demo_passphrase();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pass.clear") {
        doc.clear_passphrases();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hmac.set") {
        let Some(k) = parse_kv_arg(args, "secret").or_else(|| parse_kv_arg(args, "password")) else {
            doc.status = String::from("Usage: hmac.set secret=<SECRET> (or SetValue on HMAC Key node)");
            return SemanticOutcome::Unsupported;
        };
        doc.set_hmac_key(k);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hmac.demo") {
        doc.load_demo_hmac_key();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hmac.clear") {
        doc.clear_hmac_key();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zeroize") {
        doc.zeroize_all_secrets();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "opt") {
        let (name, val) = parse_command_line(args);
        if verb_eq(name, "confirm") || verb_eq(name, "require_confirm") {
            let Some(v) = parse_bool_toggle(val, doc.require_confirm) else {
                return SemanticOutcome::Unsupported;
            };
            doc.require_confirm = v;
        } else if verb_eq(name, "aad") || verb_eq(name, "bind_aad") {
            let Some(v) = parse_bool_toggle(val, doc.bind_header_aad) else {
                return SemanticOutcome::Unsupported;
            };
            doc.bind_header_aad = v;
        } else if verb_eq(name, "save_home") {
            let Some(v) = parse_bool_toggle(val, doc.save_output_to_home) else {
                return SemanticOutcome::Unsupported;
            };
            doc.save_output_to_home = v;
        } else if verb_eq(name, "auto_verify") {
            let Some(v) = parse_bool_toggle(val, doc.auto_verify_roundtrip) else {
                return SemanticOutcome::Unsupported;
            };
            doc.auto_verify_roundtrip = v;
        } else if verb_eq(name, "hmac_fallback") {
            let Some(v) = parse_bool_toggle(val, doc.hmac_fallback_passphrase) else {
                return SemanticOutcome::Unsupported;
            };
            doc.hmac_fallback_passphrase = v;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!("Updated option {name}");
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "opt", name, if val.is_empty() { "toggle" } else { val });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "encrypt") {
        let _ = doc.encrypt_selected(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "encrypt", "aead", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "decrypt") {
        let _ = doc.decrypt_selected(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "decrypt", "aead", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "verify_tag") {
        let _ = doc.verify_selected_aead_tag();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "verify_tag", "aead", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tamper_test") {
        doc.run_tamper_test();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tamper_test", "aead", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "roundtrip") {
        doc.run_roundtrip_selftest(fs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "roundtrip", "aead", "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "inspect") {
        if verb_eq(args.trim(), "output") {
            doc.select_last_output();
        } else {
            doc.inspect_selected_container();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "inspect", "container", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hash") {
        let t = args.trim();
        if verb_eq(t, "sha256") || verb_eq(t, "sha-256") {
            doc.hash_algo = HashAlgo::Sha256;
            doc.status = String::from("Active digest algorithm: SHA-256");
        } else if verb_eq(t, "sha512") || verb_eq(t, "sha512_256") || verb_eq(t, "sha-512/256") {
            doc.hash_algo = HashAlgo::Sha512_256;
            doc.status = String::from("Active digest algorithm: SHA-512/256");
        } else if verb_eq(t, "crc32") || verb_eq(t, "crc-32") {
            doc.hash_algo = HashAlgo::Crc32;
            doc.status = String::from("Active digest algorithm: CRC-32");
        } else if verb_eq(t, "hmac") || verb_eq(t, "hmac-sha256") {
            doc.hash_algo = HashAlgo::HmacSha256;
            doc.status = String::from("Active digest algorithm: HMAC-SHA256");
        } else if verb_eq(t, "recompute") {
            doc.recompute_selected_hashes();
        } else if verb_eq(t, "compare") {
            doc.compare_expected_hash();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "hash", t, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "expected") {
        let t = args.trim();
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(t, "fill") {
            doc.fill_expected_with_current();
        } else if verb_eq(t, "clear") {
            doc.clear_expected_hash();
        } else if verb_eq(t, "flip") || verb_eq(t, "mutate") {
            doc.mutate_expected_hash();
        } else {
            doc.expected_hash_input = String::from(unquote_if_wrapped(t));
            doc.compare_expected_hash();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "expected", doc.compare_status.badge(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "manifest") {
        let t = args.trim();
        if verb_eq(t, "export") {
            let _ = doc.export_sha256_manifest(fs);
        } else if verb_eq(t, "verify") {
            let _ = doc.verify_sha256_manifest(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "manifest", t, "ran");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mac") {
        let t = args.trim();
        if verb_eq(t, "sign") {
            let _ = doc.sign_selected_hmac(fs);
        } else if verb_eq(t, "verify") {
            let _ = doc.verify_selected_hmac(fs);
        } else if verb_eq(t, "load") {
            doc.load_mac_for_selected(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "mac", t, doc.mac_status.badge());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shred") {
        let (sub, sub_arg) = parse_command_line(args);
        if verb_eq(sub, "stage") {
            let _ = doc.stage_shred_test_file(fs);
        } else if verb_eq(sub, "arm") {
            doc.shred_confirmed = true;
            doc.status = String::from("3-pass shredder ARMED — ready for explicit execution");
        } else if verb_eq(sub, "disarm") {
            doc.shred_confirmed = false;
            doc.status = String::from("Shredder safety guard disarmed");
        } else if verb_eq(sub, "exec") {
            let _ = doc.execute_secure_shred(fs);
        } else if verb_eq(sub, "verify") {
            doc.verify_shredded_bytes(fs);
        } else if verb_eq(sub, "unlink") {
            let Some(v) = parse_bool_toggle(sub_arg, doc.shred_unlink_after) else {
                return SemanticOutcome::Unsupported;
            };
            doc.shred_unlink_after = v;
            doc.status = format!("Unlink after 3-pass wipe: {}", if v { "ON" } else { "OFF" });
        } else if verb_eq(sub, "verify_p3") {
            let Some(v) = parse_bool_toggle(sub_arg, doc.shred_verify_pass3) else {
                return SemanticOutcome::Unsupported;
            };
            doc.shred_verify_pass3 = v;
            doc.status = format!("Verify Pass-3 hash: {}", if v { "ON" } else { "OFF" });
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "shred", sub, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "audit") {
        let (sub, sub_arg) = parse_command_line(args);
        if verb_eq(sub, "filter") {
            let f = if verb_eq(sub_arg, "all") {
                AuditFilter::All
            } else if verb_eq(sub_arg, "aead") {
                AuditFilter::Aead
            } else if verb_eq(sub_arg, "hash") || verb_eq(sub_arg, "hash_mac") {
                AuditFilter::HashMac
            } else if verb_eq(sub_arg, "shred") {
                AuditFilter::Shred
            } else {
                return SemanticOutcome::Unsupported;
            };
            doc.audit_filter = f;
            doc.audit_scroll = 0;
            doc.status = format!("Audit filter: {}", f.label());
        } else if verb_eq(sub, "scroll") {
            let out = handle_audit_scroll(doc, sub_arg);
            if out != SemanticOutcome::Ok {
                return out;
            }
        } else if verb_eq(sub, "clear") {
            doc.clear_audit_log();
        } else if verb_eq(sub, "export") {
            let p = unquote_if_wrapped(sub_arg);
            if !p.is_empty() && p.starts_with('/') {
                doc.audit_path_input = String::from(p);
            }
            let _ = doc.export_audit_report(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "audit", sub, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): tab kdf file.select pass.generate pass.demo encrypt decrypt verify_tag tamper_test hash manifest mac shred audit zeroize",
            COMMANDS.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "filecrypt", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let j = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON (zero-leak)",
            COMMANDS.len(),
            j.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "filecrypt", &format!("{}B", j.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let name = doc
            .selected_item()
            .map(|it| it.name.as_str())
            .unwrap_or("None");
        doc.status = format!(
            "{} | {} | {} | {} items | {} audit | KEYS MASKED",
            doc.active_tab.short_name(),
            name,
            doc.kdf_preset.short_badge(),
            doc.items.len(),
            doc.audit_log.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "filecrypt", "refreshed");
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unsupported");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `FileCryptDoc` and `FileOps`.
pub fn handle_semantic_act<F: FileOps>(
    doc: &mut FileCryptDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root Command Controller (`NID_APP_CTL = 1`) + Top bar
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                return execute_command(doc, fs, cmd);
            }
            SemanticAction::Invoke => return execute_command(doc, fs, "status"),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_TAB_ENC | NID_TAB_HASH | NID_TAB_SHRED => {
            if matches!(
                action,
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus
            ) {
                doc.active_tab = Tab::from_index((node_id - NID_TAB_ENC) as usize);
                doc.focus = FocusField::None;
                doc.status = format!("Switched to {}", doc.active_tab.label());
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_KDF_FAST => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.kdf_preset = KdfPreset::Fast1024;
                doc.status = String::from("KDF set to PBKDF2-HMAC-SHA256 (1024 iterations, fast)");
                return SemanticOutcome::Ok;
            }
            SemanticAction::Adjust(arg) => {
                let cur = doc.kdf_preset.iterations() as i32;
                let Some(v) = parse_adjust_delta(arg, cur, 3072, 1024, 4096) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.kdf_preset = if v >= 2560 {
                    KdfPreset::High4096
                } else {
                    KdfPreset::Fast1024
                };
                doc.status = format!("KDF adjusted to {}", doc.kdf_preset.short_badge());
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_KDF_HIGH => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.kdf_preset = KdfPreset::High4096;
                doc.status = String::from("KDF set to PBKDF2-HMAC-SHA256 (4096 iterations, high)");
                return SemanticOutcome::Ok;
            }
            SemanticAction::Adjust(arg) => {
                let cur = doc.kdf_preset.iterations() as i32;
                let Some(v) = parse_adjust_delta(arg, cur, 3072, 1024, 4096) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.kdf_preset = if v >= 2560 {
                    KdfPreset::High4096
                } else {
                    KdfPreset::Fast1024
                };
                doc.status = format!("KDF adjusted to {}", doc.kdf_preset.short_badge());
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_REFRESH_HOME => {
            if matches!(action, SemanticAction::Invoke) {
                doc.refresh_home_dir(fs);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_CLEAR_KEYS | NID_ZEROIZE_ALL => {
            if matches!(action, SemanticAction::Invoke) {
                doc.zeroize_all_secrets();
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_RESET_DEMO => {
            if matches!(action, SemanticAction::Invoke) {
                doc.reset_showcase();
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_FILE_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                return handle_file_scroll(doc, arg);
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        _ => {}
    }

    // Sidebar
    if (NID_SCOPE_BASE..NID_SCOPE_BASE + 4).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            doc.scope = FileScope::from_index((node_id - NID_SCOPE_BASE) as usize);
            doc.file_scroll = 0;
            doc.status = format!("File scope: {}", doc.scope.label());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + VISIBLE_FILE_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_FILE_ROW_BASE) as usize;
        if row >= doc.visible_file_count() {
            return SemanticOutcome::NotFound;
        }
        if matches!(
            action,
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus
        ) {
            doc.focus = FocusField::None;
            doc.select_visible_row(row);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_FILTER_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FileFilter;
                return SemanticOutcome::Ok;
            }
            SemanticAction::SetValue(v) => {
                doc.file_filter = String::from(v.trim());
                doc.file_scroll = 0;
                doc.focus = FocusField::FileFilter;
                doc.status = format!("Filtered files ({} match)", doc.filtered_item_indices().len());
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_FILTER_CLEAR => {
            if matches!(action, SemanticAction::Invoke) {
                doc.file_filter.clear();
                doc.file_scroll = 0;
                doc.status = String::from("Cleared file filter");
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_FILE_PREV => {
            if matches!(action, SemanticAction::Invoke) {
                doc.file_scroll = doc.file_scroll.saturating_sub(VISIBLE_FILE_ROWS);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_FILE_NEXT => {
            if matches!(action, SemanticAction::Invoke) {
                let total = doc.filtered_item_indices().len();
                if doc.file_scroll + VISIBLE_FILE_ROWS < total {
                    doc.file_scroll += VISIBLE_FILE_ROWS;
                }
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_TARGET_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TargetPath;
                return SemanticOutcome::Ok;
            }
            SemanticAction::SetValue(v) => {
                doc.target_path_input = String::from(v.trim());
                doc.focus = FocusField::TargetPath;
                doc.status = format!("Target path: {}", doc.target_path_input);
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_OPEN_PATH => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.open_target_path(fs);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_SYNC_HOME => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.sync_selected_to_home(fs);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        NID_NEW_NOTE => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.create_sample_home_note(fs);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        _ => {}
    }

    // Tab-specific routes
    match doc.active_tab {
        Tab::EncryptDecrypt => handle_tab_encrypt(doc, fs, node_id, action),
        Tab::HashSign => handle_tab_hash(doc, fs, node_id, action),
        Tab::ShredAudit => handle_tab_shred(doc, fs, node_id, action),
    }
}

fn handle_tab_encrypt<F: FileOps>(
    doc: &mut FileCryptDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_ENC_VERIFY_TAG => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.verify_selected_aead_tag();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_ENC_TAMPER_TEST => {
            if matches!(action, SemanticAction::Invoke) {
                doc.run_tamper_test();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_PASSPHRASE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Passphrase;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.set_passphrase(v);
                doc.focus = FocusField::Passphrase;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GEN_PASS => {
            if matches!(action, SemanticAction::Invoke) {
                doc.generate_strong_passphrase();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CLEAR_PASS => {
            if matches!(action, SemanticAction::Invoke) {
                doc.clear_passphrases();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CONFIRM_PASS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ConfirmPassphrase;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.set_confirm_passphrase(v);
                doc.focus = FocusField::ConfirmPassphrase;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO_KEY => {
            if matches!(action, SemanticAction::Invoke) {
                doc.load_demo_passphrase();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_OPT_REQUIRE_CONFIRM => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.require_confirm = !doc.require_confirm;
                doc.status = format!(
                    "Require confirm match: {}",
                    if doc.require_confirm { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_OPT_BIND_AAD => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.bind_header_aad = !doc.bind_header_aad;
                doc.status = format!(
                    "Bind FMCR1 header as AAD: {}",
                    if doc.bind_header_aad { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_OPT_SAVE_HOME => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.save_output_to_home = !doc.save_output_to_home;
                doc.status = format!(
                    "Save output to /home: {}",
                    if doc.save_output_to_home { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_OPT_AUTO_VERIFY => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.auto_verify_roundtrip = !doc.auto_verify_roundtrip;
                doc.status = format!(
                    "Auto-verify after encrypt: {}",
                    if doc.auto_verify_roundtrip { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_ENCRYPT_BTN => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.encrypt_selected(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_DECRYPT_BTN => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.decrypt_selected(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_ROUNDTRIP_BTN => {
            if matches!(action, SemanticAction::Invoke) {
                doc.run_roundtrip_selftest(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_ENC_EXPORT_AUDIT => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.export_audit_report(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_INSPECT_BTN => {
            if matches!(action, SemanticAction::Invoke) {
                doc.inspect_selected_container();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SELECT_OUTPUT => {
            if matches!(action, SemanticAction::Invoke) {
                doc.select_last_output();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_GOTO_HASH => {
            if matches!(action, SemanticAction::Invoke) {
                doc.active_tab = Tab::HashSign;
                doc.focus = FocusField::None;
                doc.status = String::from("Switched to 2. Hash & Sign");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_GOTO_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.active_tab = Tab::ShredAudit;
                doc.focus = FocusField::None;
                doc.status = String::from("Switched to 3. Secure Shred & Audit");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COPY_TAG => {
            if matches!(action, SemanticAction::Invoke) {
                doc.copy_inspected_tag_hex();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_tab_hash<F: FileOps>(
    doc: &mut FileCryptDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if (NID_HASH_ALGO_BASE..NID_HASH_ALGO_BASE + 4).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            doc.hash_algo = HashAlgo::from_index((node_id - NID_HASH_ALGO_BASE) as usize);
            doc.status = format!("Active digest algorithm: {}", doc.hash_algo.label());
            if !doc.expected_hash_input.trim().is_empty() {
                doc.compare_expected_hash();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_RECOMPUTE_HASH => {
            if matches!(action, SemanticAction::Invoke) {
                doc.recompute_selected_hashes();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COPY_SHA256 => {
            if matches!(action, SemanticAction::Invoke) {
                doc.copy_digest(HashAlgo::Sha256);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COPY_SHA512 => {
            if matches!(action, SemanticAction::Invoke) {
                doc.copy_digest(HashAlgo::Sha512_256);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COPY_CRC32 => {
            if matches!(action, SemanticAction::Invoke) {
                doc.copy_digest(HashAlgo::Crc32);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPECTED_HASH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ExpectedHash;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.expected_hash_input = String::from(v.trim());
                doc.focus = FocusField::ExpectedHash;
                doc.compare_expected_hash();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILL_EXPECTED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.fill_expected_with_current();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CLEAR_EXPECTED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.clear_expected_hash();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COMPARE_HASH => {
            if matches!(action, SemanticAction::Invoke) {
                doc.compare_expected_hash();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_MANIFEST => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.export_sha256_manifest(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_VERIFY_MANIFEST => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.verify_sha256_manifest(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_MUTATE_EXPECTED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.mutate_expected_hash();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_HMAC_KEY => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::HmacKey;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.set_hmac_key(v);
                doc.focus = FocusField::HmacKey;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HMAC_DEMO_KEY => {
            if matches!(action, SemanticAction::Invoke) {
                doc.load_demo_hmac_key();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_HMAC_CLEAR_KEY => {
            if matches!(action, SemanticAction::Invoke) {
                doc.clear_hmac_key();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SIGN_MAC => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.sign_selected_hmac(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_VERIFY_MAC => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.verify_selected_hmac(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_LOAD_MAC => {
            if matches!(action, SemanticAction::Invoke) {
                doc.load_mac_for_selected(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_OPT_HMAC_FALLBACK => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.hmac_fallback_passphrase = !doc.hmac_fallback_passphrase;
                doc.status = format!(
                    "Use passphrase if HMAC key empty: {}",
                    if doc.hmac_fallback_passphrase { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_COPY_MAC => {
            if matches!(action, SemanticAction::Invoke) {
                doc.copy_digest(HashAlgo::HmacSha256);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_HASH_GOTO_ENC => {
            if matches!(action, SemanticAction::Invoke) {
                doc.active_tab = Tab::EncryptDecrypt;
                doc.focus = FocusField::None;
                doc.status = String::from("Switched to 1. Encrypt / Decrypt");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_HASH_GOTO_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.active_tab = Tab::ShredAudit;
                doc.focus = FocusField::None;
                doc.status = String::from("Switched to 3. Secure Shred & Audit");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_HASH_EXPORT_AUDIT => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.export_audit_report(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_tab_shred<F: FileOps>(
    doc: &mut FileCryptDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if node_id == NID_AUDIT_LIST {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_audit_scroll(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    if (NID_AUDIT_FILTER_BASE..NID_AUDIT_FILTER_BASE + 4).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            doc.audit_filter = AuditFilter::from_index((node_id - NID_AUDIT_FILTER_BASE) as usize);
            doc.audit_scroll = 0;
            doc.status = format!("Audit filter: {}", doc.audit_filter.label());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if (NID_AUDIT_ROW_BASE..NID_AUDIT_ROW_BASE + VISIBLE_AUDIT_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_AUDIT_ROW_BASE) as usize;
        let idx_list = doc.filtered_audit_indices();
        let Some(&entry_idx) = idx_list.get(doc.audit_scroll + row) else {
            return SemanticOutcome::NotFound;
        };
        if matches!(
            action,
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus
        ) {
            let e = &doc.audit_log[entry_idx];
            doc.selected_audit_seq = e.seq;
            doc.status = format!("#{} [{}] {} — {}", e.seq, e.category.tag(), e.target, e.detail);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_SHRED_CONFIRM_CB => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.shred_confirmed = !doc.shred_confirmed;
                doc.status = if doc.shred_confirmed {
                    String::from("3-pass shredder ARMED — ready for explicit execution")
                } else {
                    String::from("3-pass shredder safety guard LOCKED")
                };
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SHRED_UNLINK_CB => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.shred_unlink_after = !doc.shred_unlink_after;
                doc.status = format!(
                    "Unlink after 3-pass wipe (-u): {}",
                    if doc.shred_unlink_after { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_SHRED_VERIFY_CB => {
            if matches!(action, SemanticAction::Toggle | SemanticAction::Invoke) {
                doc.shred_verify_pass3 = !doc.shred_verify_pass3;
                doc.status = format!(
                    "Verify Pass-3 ChaCha20 hash: {}",
                    if doc.shred_verify_pass3 { "ON" } else { "OFF" }
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_STAGE_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.stage_shred_test_file(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXEC_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.execute_secure_shred(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_VERIFY_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.verify_shredded_bytes(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_DISARM_SHRED => {
            if matches!(action, SemanticAction::Invoke) {
                doc.shred_confirmed = false;
                doc.status = String::from("Shredder safety guard disarmed");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_AUDIT_PREV => {
            if matches!(action, SemanticAction::Invoke) {
                doc.audit_scroll = doc.audit_scroll.saturating_sub(VISIBLE_AUDIT_ROWS);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_AUDIT_NEXT => {
            if matches!(action, SemanticAction::Invoke) {
                let total = doc.filtered_audit_indices().len();
                if doc.audit_scroll + VISIBLE_AUDIT_ROWS < total {
                    doc.audit_scroll += VISIBLE_AUDIT_ROWS;
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_AUDIT_CLEAR => {
            if matches!(action, SemanticAction::Invoke) {
                doc.clear_audit_log();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_AUDIT_EXPORT_TOP | NID_WRITE_AUDIT => {
            if matches!(action, SemanticAction::Invoke) {
                let _ = doc.export_audit_report(fs);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_AUDIT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::AuditPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.audit_path_input = String::from(v.trim());
                doc.focus = FocusField::AuditPath;
                doc.status = format!("Audit export path: {}", doc.audit_path_input);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_AUDIT_GOTO_ENC => {
            if matches!(action, SemanticAction::Invoke) {
                doc.active_tab = Tab::EncryptDecrypt;
                doc.focus = FocusField::None;
                doc.status = String::from("Switched to 1. Encrypt / Decrypt");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
