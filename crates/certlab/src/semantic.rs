//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router for CertLab.
//!
//! Invariants enforced on every tab:
//! - Total nodes `<= 96` (`46-51` labeled interactive controls per tab)
//! - Unique non-zero IDs, strictly in-bounds non-overlapping `Rect`s
//! - ZERO-LEAK: `NID_JWT_SECRET` and `NID_PWD_INPUT` strictly use `Role::Password` + `ST_SECRET`
//!   (empty semantic `value`), and no secret ever appears in any node label, value, or status!
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{CertLabDoc, CertSubView, FocusField, JwtSubView, Tab};
use crate::layout::{self, CERT_VISIBLE_ROWS, STATUS_RECT};

// Top Bar (10..=16)
pub const NID_TAB_X509: u32 = 10;
pub const NID_TAB_JWT: u32 = 11;
pub const NID_TAB_SSH_PWD: u32 = 12;
pub const NID_RESET_DEMO: u32 = 13;
pub const NID_EXPORT_MD: u32 = 14;
pub const NID_EXPORT_PDF: u32 = 15;
pub const NID_EXPORT_JSON: u32 = 16;

// Left Vault (20..=39)
pub const NID_CERT_PRESET_BASE: u32 = 20; // 20..=22
pub const NID_CERT_PATH: u32 = 23;
pub const NID_CERT_LOAD: u32 = 24;
pub const NID_CERT_SCAN: u32 = 25;
pub const NID_JWT_PRESET_BASE: u32 = 26; // 26..=28
pub const NID_SSH_PRESET_BASE: u32 = 29; // 29..=30
pub const NID_SSH_GEN_DEMO: u32 = 31;
pub const NID_PWD_PRESET_BASE: u32 = 32; // 32..=34
pub const NID_LOAD_DEMO_SECRET: u32 = 35;
pub const NID_WIPE_SECRETS: u32 = 36;

// Tab 1: X.509 / PEM (40..=69)
pub const NID_CERT_BANNER: u32 = 40;
pub const NID_CERT_VIEW_FIELDS: u32 = 41;
pub const NID_CERT_VIEW_DER: u32 = 42;
pub const NID_CERT_VIEW_PEM: u32 = 43;
pub const NID_CERT_VERIFY_CHAIN: u32 = 44;
pub const NID_CERT_COPY_SHA256: u32 = 45;
pub const NID_CERT_SAVE_PEM: u32 = 46;
pub const NID_CERT_ROW_BASE: u32 = 47; // 47..=56 (10 rows)
pub const NID_CERT_SCROLL_UP: u32 = 57;
pub const NID_CERT_SCROLL_DOWN: u32 = 58;
pub const NID_CERT_CHECK_EXPIRY: u32 = 59;
pub const NID_CERT_EXPORT_MD: u32 = 60;
pub const NID_CERT_PREV: u32 = 61;
pub const NID_CERT_NEXT: u32 = 62;
pub const NID_CERT_DETAIL: u32 = 63;

// Tab 2: JWT / HS256 (70..=99)
pub const NID_JWT_BANNER: u32 = 70;
pub const NID_JWT_TOKEN: u32 = 71;
pub const NID_JWT_DECODE: u32 = 72;
pub const NID_JWT_TAMPER: u32 = 73;
pub const NID_JWT_SECRET: u32 = 74; // Role::Password + ST_SECRET
pub const NID_JWT_VERIFY: u32 = 75;
pub const NID_JWT_DEMO_KEY: u32 = 76;
pub const NID_JWT_CLEAR_KEY: u32 = 77;
pub const NID_JWT_VIEW_DECODED: u32 = 78;
pub const NID_JWT_VIEW_AUDIT: u32 = 79;
pub const NID_JWT_SIGN: u32 = 80;
pub const NID_JWT_SCROLL_UP: u32 = 81;
pub const NID_JWT_SCROLL_DOWN: u32 = 82;
pub const NID_JWT_COPY_CLAIMS: u32 = 83;
pub const NID_JWT_HEADER_ROW_BASE: u32 = 84; // 84..=87
pub const NID_JWT_CLAIM_ROW_BASE: u32 = 88; // 88..=95
pub const NID_JWT_DETAIL: u32 = 96;

// Tab 3: SSH & Password (100..=135)
pub const NID_SSH_KEY_INPUT: u32 = 100;
pub const NID_SSH_PARSE: u32 = 101;
pub const NID_SSH_GEN: u32 = 102;
pub const NID_SSH_ROW_BASE: u32 = 103; // 103..=107
pub const NID_SSH_LOAD_ED25519: u32 = 108;
pub const NID_SSH_LOAD_RSA2048: u32 = 109;
pub const NID_SSH_COPY_SHA256: u32 = 110;
pub const NID_SSH_COPY_MD5: u32 = 111;
pub const NID_SSH_SAVE_PUB: u32 = 112;
pub const NID_PWD_INPUT: u32 = 113; // Role::Password + ST_SECRET
pub const NID_PWD_AUDIT: u32 = 114;
pub const NID_PWD_CLEAR: u32 = 115;
pub const NID_PWD_GEN_STRONG: u32 = 116;
pub const NID_PWD_METER: u32 = 117;
pub const NID_PWD_CHECK_BASE: u32 = 118; // 118..=123
pub const NID_PWD_SAMPLE_WEAK: u32 = 124;
pub const NID_PWD_SAMPLE_FAIR: u32 = 125;
pub const NID_PWD_SAMPLE_STRONG: u32 = 126;
pub const NID_PWD_WIPE: u32 = 127;
pub const NID_PWD_SHIELD: u32 = 128;

// Global status bar
pub const NID_STATUS: u32 = 140;

/// Build the bounded (`<= 96` nodes, `46-51` interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &CertLabDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Navigation & Export Bar (7 interactive controls)
    tree.tab(
        NID_TAB_X509,
        layout::tab_x509_rect(),
        "Tab: X.509 / PEM Inspector",
        doc.tab == Tab::X509,
        false,
    );
    tree.tab(
        NID_TAB_JWT,
        layout::tab_jwt_rect(),
        "Tab: JWT Decoder & HS256 Verifier",
        doc.tab == Tab::Jwt,
        false,
    );
    tree.tab(
        NID_TAB_SSH_PWD,
        layout::tab_ssh_pwd_rect(),
        "Tab: SSH Keys & Password Auditor",
        doc.tab == Tab::SshPwd,
        false,
    );
    tree.button(
        NID_RESET_DEMO,
        layout::reset_demo_rect(),
        "Reset Demo Samples",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MD,
        layout::export_md_rect(),
        "Export Security Audit Markdown",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export A4 Audit Report PDF",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_JSON,
        layout::export_json_rect(),
        "Export Redacted JSON Report",
        true,
        false,
    );

    // 2. Persistent Left Security Vault (17 interactive controls)
    for (i, preset) in doc.cert_presets.iter().enumerate().take(3) {
        let lbl = format!("Cert Preset: {} [{}]", preset.short_name, preset.badge);
        tree.list_item(
            NID_CERT_PRESET_BASE + i as u32,
            layout::cert_preset_rect(i),
            &lbl,
            preset.badge,
            doc.tab == Tab::X509 && doc.cert_preset_idx == Some(i),
        );
    }
    tree.textbox(
        NID_CERT_PATH,
        layout::cert_path_input_rect(),
        "Certificate File Path (.pem/.crt/.der)",
        &doc.cert_path,
        doc.focus == FocusField::CertPath,
    );
    tree.button(
        NID_CERT_LOAD,
        layout::load_cert_btn_rect(),
        "Load Certificate File",
        true,
        false,
    );
    tree.button(
        NID_CERT_SCAN,
        layout::scan_home_btn_rect(),
        "Scan /home Certificates",
        true,
        false,
    );

    for (i, preset) in doc.jwt_presets.iter().enumerate().take(3) {
        let lbl = format!("JWT Preset: {} [{}]", preset.title, preset.badge);
        tree.list_item(
            NID_JWT_PRESET_BASE + i as u32,
            layout::jwt_preset_rect(i),
            &lbl,
            preset.badge,
            doc.tab == Tab::Jwt && doc.jwt_preset_idx == Some(i),
        );
    }

    for (i, preset) in doc.ssh_presets.iter().enumerate().take(2) {
        let lbl = format!("SSH Preset: {} [{}]", preset.label, preset.badge);
        tree.list_item(
            NID_SSH_PRESET_BASE + i as u32,
            layout::ssh_preset_rect(i),
            &lbl,
            preset.badge,
            doc.tab == Tab::SshPwd && doc.ssh_preset_idx == Some(i),
        );
    }
    tree.button(
        NID_SSH_GEN_DEMO,
        layout::gen_demo_ssh_rect(),
        "Generate Demo Ed25519 SSH Key",
        true,
        false,
    );
    let pwd_preset_names = ["Weak Password Sample", "Fair Password Sample", "Strong Password Sample"];
    for (i, &name) in pwd_preset_names.iter().enumerate() {
        tree.button(
            NID_PWD_PRESET_BASE + i as u32,
            layout::pwd_preset_rect(i),
            name,
            true,
            false,
        );
    }
    tree.button(
        NID_LOAD_DEMO_SECRET,
        layout::load_demo_secret_rect(),
        "Load Demo HMAC Key (Masked)",
        true,
        false,
    );
    tree.button(
        NID_WIPE_SECRETS,
        layout::wipe_secrets_rect(),
        "Wipe All Secrets From Memory",
        true,
        false,
    );

    // 3. Active Tab Workspace
    match doc.tab {
        Tab::X509 => build_x509_nodes(doc, &mut tree),
        Tab::Jwt => build_jwt_nodes(doc, &mut tree),
        Tab::SshPwd => build_ssh_pwd_nodes(doc, &mut tree),
    }

    // 4. Global Status Bar (guaranteed zero-leak)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);
    tree
}

fn build_x509_nodes(doc: &CertLabDoc, tree: &mut SemanticTree) {
    let banner_val = match &doc.cert_parsed {
        Ok(c) => format!(
            "CN={} | v{} | {} | {} | CA={}",
            c.subject.cn,
            c.version,
            c.validity_status.badge(),
            c.pubkey_alg_name,
            if c.is_ca { "TRUE" } else { "FALSE" }
        ),
        Err(e) => format!("Parse Error: {e}"),
    };
    tree.label_val(
        NID_CERT_BANNER,
        layout::cert_banner_rect(),
        "Certificate Summary",
        &banner_val,
    );

    tree.button(
        NID_CERT_VIEW_FIELDS,
        layout::cert_view_fields_rect(),
        "View X.509 Fields",
        true,
        doc.cert_view == CertSubView::Fields,
    );
    tree.button(
        NID_CERT_VIEW_DER,
        layout::cert_view_der_rect(),
        "View ASN.1 DER Tree",
        true,
        doc.cert_view == CertSubView::Asn1Der,
    );
    tree.button(
        NID_CERT_VIEW_PEM,
        layout::cert_view_pem_rect(),
        "View PEM Armor",
        true,
        doc.cert_view == CertSubView::PemArmor,
    );
    tree.button(
        NID_CERT_VERIFY_CHAIN,
        layout::cert_verify_chain_rect(),
        "Verify Certificate Chain",
        true,
        false,
    );
    tree.button(
        NID_CERT_COPY_SHA256,
        layout::cert_copy_sha256_rect(),
        "Copy SHA-256 Fingerprint",
        doc.cert_parsed.is_ok(),
        false,
    );
    tree.button(
        NID_CERT_SAVE_PEM,
        layout::cert_save_pem_rect(),
        "Save Certificate (.pem)",
        true,
        false,
    );

    // 10 interactive rows (Fields / ASN.1 DER / PEM)
    match doc.cert_view {
        CertSubView::Fields => {
            let rows = doc.cert_field_rows();
            for i in 0..CERT_VISIBLE_ROWS {
                let (lbl, val) = rows
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("Field {}", i + 1), String::from("-")));
                tree.list_item(
                    NID_CERT_ROW_BASE + i as u32,
                    layout::cert_row_rect(i),
                    &lbl,
                    &val,
                    doc.cert_selected_row == i,
                );
            }
        }
        CertSubView::Asn1Der => {
            let der_rows = doc
                .cert_parsed
                .as_ref()
                .map(|c| c.der_tree.as_slice())
                .unwrap_or(&[]);
            for i in 0..CERT_VISIBLE_ROWS {
                let abs_i = doc.cert_scroll + i;
                let (lbl, val) = if let Some(r) = der_rows.get(abs_i) {
                    (
                        format!("DER @0x{:03X} {}", r.offset, r.tag_name),
                        format!("{}B: {}", r.length, r.preview),
                    )
                } else {
                    (format!("DER Row {}", abs_i + 1), String::from("-"))
                };
                tree.list_item(
                    NID_CERT_ROW_BASE + i as u32,
                    layout::cert_row_rect(i),
                    &lbl,
                    &val,
                    doc.cert_selected_row == i,
                );
            }
        }
        CertSubView::PemArmor => {
            let lines: Vec<&str> = doc.cert_raw_pem.lines().collect();
            for i in 0..CERT_VISIBLE_ROWS {
                let abs_i = doc.cert_scroll + i;
                let line = lines.get(abs_i).copied().unwrap_or("-");
                tree.list_item(
                    NID_CERT_ROW_BASE + i as u32,
                    layout::cert_row_rect(i),
                    &format!("PEM Line {}", abs_i + 1),
                    line,
                    doc.cert_selected_row == i,
                );
            }
        }
    }

    tree.button(
        NID_CERT_SCROLL_UP,
        layout::cert_scroll_up_rect(),
        "Scroll Inspector Up",
        doc.cert_scroll > 0,
        false,
    );
    tree.button(
        NID_CERT_SCROLL_DOWN,
        layout::cert_scroll_down_rect(),
        "Scroll Inspector Down",
        true,
        false,
    );
    tree.button(
        NID_CERT_CHECK_EXPIRY,
        layout::cert_check_expiry_rect(),
        "Check Certificate Expiry",
        true,
        false,
    );
    tree.button(
        NID_CERT_EXPORT_MD,
        layout::cert_export_md_rect(),
        "Export Cert Audit Markdown",
        true,
        false,
    );
    tree.button(
        NID_CERT_PREV,
        layout::cert_prev_rect(),
        "Previous Certificate Preset",
        true,
        false,
    );
    tree.button(
        NID_CERT_NEXT,
        layout::cert_next_rect(),
        "Next Certificate Preset",
        true,
        false,
    );

    tree.label_val(
        NID_CERT_DETAIL,
        layout::cert_detail_box_rect(),
        "Selected Field Detail",
        &doc.cert_detail_note,
    );
}

fn build_jwt_nodes(doc: &CertLabDoc, tree: &mut SemanticTree) {
    let r = &doc.jwt_report;
    let banner_val = format!(
        "alg={} | {} | sub={} | exp={}",
        r.alg,
        r.sig_status.badge(),
        r.sub,
        if r.is_expired { "EXPIRED" } else { "ACTIVE" }
    );
    tree.label_val(
        NID_JWT_BANNER,
        layout::jwt_banner_rect(),
        "JWT Verification Summary",
        &banner_val,
    );

    let tok_preview = if doc.jwt_token.len() > 80 {
        format!("{}...", &doc.jwt_token[..77])
    } else {
        doc.jwt_token.clone()
    };
    tree.textbox(
        NID_JWT_TOKEN,
        layout::jwt_token_input_rect(),
        "JWT Compact Token",
        &tok_preview,
        doc.focus == FocusField::JwtToken,
    );
    tree.button(
        NID_JWT_DECODE,
        layout::jwt_decode_btn_rect(),
        "Decode JWT",
        true,
        false,
    );
    tree.button(
        NID_JWT_TAMPER,
        layout::jwt_tamper_btn_rect(),
        "Tamper Signature Byte",
        true,
        false,
    );

    // STRICT ZERO-LEAK: Role::Password + ST_SECRET, empty value!
    tree.password(
        NID_JWT_SECRET,
        layout::jwt_secret_input_rect(),
        "JWT HMAC-SHA256 Secret (Masked)",
        doc.focus == FocusField::JwtSecret,
    );
    tree.button(
        NID_JWT_VERIFY,
        layout::jwt_verify_btn_rect(),
        "Verify HS256 Signature",
        true,
        false,
    );
    tree.button(
        NID_JWT_DEMO_KEY,
        layout::jwt_demo_key_btn_rect(),
        "Use Demo Key",
        true,
        false,
    );
    tree.button(
        NID_JWT_CLEAR_KEY,
        layout::jwt_clear_key_btn_rect(),
        "Clear Secret",
        true,
        false,
    );

    tree.button(
        NID_JWT_VIEW_DECODED,
        layout::jwt_view_decoded_rect(),
        "Decoded JSON View",
        true,
        doc.jwt_view == JwtSubView::Decoded,
    );
    tree.button(
        NID_JWT_VIEW_AUDIT,
        layout::jwt_view_audit_rect(),
        "Security Audit View",
        true,
        doc.jwt_view == JwtSubView::SecurityAudit,
    );
    tree.button(
        NID_JWT_SIGN,
        layout::jwt_sign_btn_rect(),
        "Sign Payload HS256",
        true,
        false,
    );
    tree.button(
        NID_JWT_SCROLL_UP,
        layout::jwt_scroll_up_rect(),
        "Scroll JWT Up",
        doc.jwt_scroll > 0,
        false,
    );
    tree.button(
        NID_JWT_SCROLL_DOWN,
        layout::jwt_scroll_down_rect(),
        "Scroll JWT Down",
        true,
        false,
    );
    tree.button(
        NID_JWT_COPY_CLAIMS,
        layout::jwt_copy_claims_rect(),
        "Copy Decoded Claims",
        true,
        false,
    );

    let h_rows = doc.jwt_header_rows();
    for (i, (k, v)) in h_rows.iter().enumerate() {
        tree.list_item(
            NID_JWT_HEADER_ROW_BASE + i as u32,
            layout::jwt_header_row_rect(i),
            &format!("JWT Header: {k}"),
            v,
            doc.jwt_selected_row == i,
        );
    }

    let c_rows = doc.jwt_claim_rows();
    for (i, (k, v)) in c_rows.iter().enumerate() {
        tree.list_item(
            NID_JWT_CLAIM_ROW_BASE + i as u32,
            layout::jwt_claim_row_rect(i),
            &format!("JWT Claim: {k}"),
            v,
            doc.jwt_selected_row == 4 + i,
        );
    }

    tree.label_val(
        NID_JWT_DETAIL,
        layout::jwt_detail_box_rect(),
        "JWT Inspector Detail",
        &doc.jwt_detail_note,
    );
}

fn build_ssh_pwd_nodes(doc: &CertLabDoc, tree: &mut SemanticTree) {
    let ssh_preview = if doc.ssh_input.len() > 72 {
        format!("{}...", &doc.ssh_input[..69])
    } else {
        doc.ssh_input.clone()
    };
    tree.textbox(
        NID_SSH_KEY_INPUT,
        layout::ssh_key_input_rect(),
        "OpenSSH Public Key Input",
        &ssh_preview,
        doc.focus == FocusField::SshKey,
    );
    tree.button(
        NID_SSH_PARSE,
        layout::ssh_parse_btn_rect(),
        "Parse SSH Key",
        true,
        false,
    );
    tree.button(
        NID_SSH_GEN,
        layout::ssh_gen_btn_rect(),
        "Generate Ed25519 Demo Key",
        true,
        false,
    );

    let ssh_rows = doc.ssh_result_rows();
    for (i, (k, v)) in ssh_rows.iter().enumerate() {
        tree.list_item(
            NID_SSH_ROW_BASE + i as u32,
            layout::ssh_row_rect(i),
            &format!("SSH {k}"),
            v,
            doc.ssh_selected_row == i,
        );
    }

    tree.button(
        NID_SSH_LOAD_ED25519,
        layout::ssh_load_ed25519_rect(),
        "Load Ed25519 Sample",
        true,
        doc.ssh_preset_idx == Some(0),
    );
    tree.button(
        NID_SSH_LOAD_RSA2048,
        layout::ssh_load_rsa2048_rect(),
        "Load RSA-2048 Sample",
        true,
        doc.ssh_preset_idx == Some(1),
    );
    tree.button(
        NID_SSH_COPY_SHA256,
        layout::ssh_copy_sha256_rect(),
        "Copy SSH SHA256 Fingerprint",
        doc.ssh_parsed.is_ok(),
        false,
    );
    tree.button(
        NID_SSH_COPY_MD5,
        layout::ssh_copy_md5_rect(),
        "Copy SSH MD5 Fingerprint",
        doc.ssh_parsed.is_ok(),
        false,
    );
    tree.button(
        NID_SSH_SAVE_PUB,
        layout::ssh_save_pub_rect(),
        "Save SSH Public Key (.pub)",
        true,
        false,
    );

    // STRICT ZERO-LEAK: Role::Password + ST_SECRET, empty value!
    tree.password(
        NID_PWD_INPUT,
        layout::pwd_input_rect(),
        "Password Entropy Auditor Input (Masked)",
        doc.focus == FocusField::PwdInput,
    );
    tree.button(
        NID_PWD_AUDIT,
        layout::pwd_audit_btn_rect(),
        "Audit Password Entropy",
        true,
        false,
    );
    tree.button(
        NID_PWD_CLEAR,
        layout::pwd_clear_btn_rect(),
        "Clear Password Input",
        true,
        false,
    );
    tree.button(
        NID_PWD_GEN_STRONG,
        layout::pwd_gen_strong_btn_rect(),
        "Generate Strong Masked Password",
        true,
        false,
    );

    let pa = &doc.pwd_audit;
    let meter_val = format!(
        "{} | {}.{} bits | Pool {} | Len {} | {}",
        pa.tier.label(),
        pa.effective_entropy_tenths / 10,
        pa.effective_entropy_tenths % 10,
        pa.pool_size,
        pa.length,
        pa.tier.crack_resistance()
    );
    tree.label_val(
        NID_PWD_METER,
        layout::pwd_meter_rect(),
        "Password Strength Meter",
        &meter_val,
    );

    for (i, chk) in pa.checks.iter().enumerate().take(6) {
        let state = if chk.passed { "PASS" } else { "FAIL" };
        tree.list_item(
            NID_PWD_CHECK_BASE + i as u32,
            layout::pwd_check_row_rect(i),
            &format!("Check: {}", chk.label),
            state,
            doc.pwd_selected_check == i,
        );
    }

    tree.button(
        NID_PWD_SAMPLE_WEAK,
        layout::pwd_sample_weak_rect(),
        "Test Weak Sample",
        true,
        false,
    );
    tree.button(
        NID_PWD_SAMPLE_FAIR,
        layout::pwd_sample_fair_rect(),
        "Test Moderate Sample",
        true,
        false,
    );
    tree.button(
        NID_PWD_SAMPLE_STRONG,
        layout::pwd_sample_strong_rect(),
        "Test Strong Sample",
        true,
        false,
    );
    tree.button(
        NID_PWD_WIPE,
        layout::pwd_wipe_btn_rect(),
        "Wipe Password Buffer",
        true,
        false,
    );
    tree.label(
        NID_PWD_SHIELD,
        layout::pwd_shield_banner_rect(),
        "Zero-Leak Shield Active: Masked in UI and Redacted Everywhere",
    );
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `CertLabDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut CertLabDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);

    match node_id {
        // Top bar
        NID_TAB_X509 if is_click => {
            doc.select_tab(Tab::X509);
            SemanticOutcome::Ok
        }
        NID_TAB_JWT if is_click => {
            doc.select_tab(Tab::Jwt);
            SemanticOutcome::Ok
        }
        NID_TAB_SSH_PWD if is_click => {
            doc.select_tab(Tab::SshPwd);
            SemanticOutcome::Ok
        }
        NID_RESET_DEMO if is_click => {
            doc.reset_all_demos();
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD | NID_CERT_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_JSON if is_click => {
            if let Err(e) = doc.export_json_to_fs(fs) {
                doc.status = format!("JSON export failed: {e}");
            }
            SemanticOutcome::Ok
        }

        // Left vault
        id if (NID_CERT_PRESET_BASE..NID_CERT_PRESET_BASE + 3).contains(&id) && is_click => {
            doc.select_cert_preset((id - NID_CERT_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_CERT_PATH => match action {
            SemanticAction::SetValue(v) => {
                doc.cert_path = String::from(v.trim());
                doc.status = format!("Certificate path set: {}", doc.cert_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::CertPath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CERT_LOAD if is_click => {
            if let Err(e) = doc.load_cert_from_fs(fs) {
                doc.status = format!("Load cert failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_CERT_SCAN if is_click => {
            if let Err(e) = doc.scan_home_certs(fs) {
                doc.status = format!("Scan /home failed: {e}");
            }
            SemanticOutcome::Ok
        }
        id if (NID_JWT_PRESET_BASE..NID_JWT_PRESET_BASE + 3).contains(&id) && is_click => {
            doc.select_jwt_preset((id - NID_JWT_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SSH_PRESET_BASE..NID_SSH_PRESET_BASE + 2).contains(&id) && is_click => {
            doc.select_ssh_preset((id - NID_SSH_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_SSH_GEN_DEMO | NID_SSH_GEN if is_click => {
            doc.generate_next_demo_ssh();
            SemanticOutcome::Ok
        }
        id if (NID_PWD_PRESET_BASE..NID_PWD_PRESET_BASE + 3).contains(&id) && is_click => {
            doc.load_password_preset((id - NID_PWD_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_LOAD_DEMO_SECRET | NID_JWT_DEMO_KEY if is_click => {
            doc.load_demo_jwt_secret();
            SemanticOutcome::Ok
        }
        NID_WIPE_SECRETS if is_click => {
            doc.wipe_all_secrets();
            SemanticOutcome::Ok
        }

        // Tab 1: X.509
        NID_CERT_VIEW_FIELDS if is_click => {
            doc.set_cert_view(CertSubView::Fields);
            SemanticOutcome::Ok
        }
        NID_CERT_VIEW_DER if is_click => {
            doc.set_cert_view(CertSubView::Asn1Der);
            SemanticOutcome::Ok
        }
        NID_CERT_VIEW_PEM if is_click => {
            doc.set_cert_view(CertSubView::PemArmor);
            SemanticOutcome::Ok
        }
        NID_CERT_VERIFY_CHAIN if is_click => {
            doc.verify_cert_chain();
            SemanticOutcome::Ok
        }
        NID_CERT_COPY_SHA256 if is_click => {
            let _ = doc.copy_cert_sha256();
            SemanticOutcome::Ok
        }
        NID_CERT_SAVE_PEM if is_click => {
            if let Err(e) = doc.save_current_pem(fs) {
                doc.status = format!("Save PEM failed: {e}");
            }
            SemanticOutcome::Ok
        }
        id if (NID_CERT_ROW_BASE..NID_CERT_ROW_BASE + CERT_VISIBLE_ROWS as u32).contains(&id)
            && is_click =>
        {
            doc.select_cert_row((id - NID_CERT_ROW_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_CERT_SCROLL_UP if is_click => {
            doc.scroll_cert(-4);
            SemanticOutcome::Ok
        }
        NID_CERT_SCROLL_DOWN if is_click => {
            doc.scroll_cert(4);
            SemanticOutcome::Ok
        }
        NID_CERT_CHECK_EXPIRY if is_click => {
            doc.check_cert_expiry();
            SemanticOutcome::Ok
        }
        NID_CERT_PREV if is_click => {
            doc.prev_cert_preset();
            SemanticOutcome::Ok
        }
        NID_CERT_NEXT if is_click => {
            doc.next_cert_preset();
            SemanticOutcome::Ok
        }

        // Tab 2: JWT
        NID_JWT_TOKEN => match action {
            SemanticAction::SetValue(v) => {
                doc.set_jwt_token(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.tab = Tab::Jwt;
                doc.focus = FocusField::JwtToken;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JWT_DECODE | NID_JWT_VERIFY if is_click => {
            doc.decode_jwt();
            SemanticOutcome::Ok
        }
        NID_JWT_TAMPER if is_click => {
            doc.tamper_jwt_signature();
            SemanticOutcome::Ok
        }
        NID_JWT_SECRET => match action {
            SemanticAction::SetValue(v) => {
                doc.set_jwt_secret(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.tab = Tab::Jwt;
                doc.focus = FocusField::JwtSecret;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JWT_CLEAR_KEY if is_click => {
            doc.clear_jwt_secret();
            SemanticOutcome::Ok
        }
        NID_JWT_VIEW_DECODED if is_click => {
            doc.set_jwt_view(JwtSubView::Decoded);
            SemanticOutcome::Ok
        }
        NID_JWT_VIEW_AUDIT if is_click => {
            doc.set_jwt_view(JwtSubView::SecurityAudit);
            SemanticOutcome::Ok
        }
        NID_JWT_SIGN if is_click => {
            doc.resign_current_jwt();
            SemanticOutcome::Ok
        }
        NID_JWT_SCROLL_UP if is_click => {
            doc.scroll_jwt(-3);
            SemanticOutcome::Ok
        }
        NID_JWT_SCROLL_DOWN if is_click => {
            doc.scroll_jwt(3);
            SemanticOutcome::Ok
        }
        NID_JWT_COPY_CLAIMS if is_click => {
            let _ = doc.copy_jwt_claims();
            SemanticOutcome::Ok
        }
        id if (NID_JWT_HEADER_ROW_BASE..NID_JWT_HEADER_ROW_BASE + 4).contains(&id) && is_click => {
            doc.select_jwt_row((id - NID_JWT_HEADER_ROW_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_JWT_CLAIM_ROW_BASE..NID_JWT_CLAIM_ROW_BASE + 8).contains(&id) && is_click => {
            doc.select_jwt_row(4 + (id - NID_JWT_CLAIM_ROW_BASE) as usize);
            SemanticOutcome::Ok
        }

        // Tab 3: SSH & Password
        NID_SSH_KEY_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_ssh_key(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.tab = Tab::SshPwd;
                doc.focus = FocusField::SshKey;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SSH_PARSE if is_click => {
            doc.parse_ssh();
            SemanticOutcome::Ok
        }
        id if (NID_SSH_ROW_BASE..NID_SSH_ROW_BASE + 5).contains(&id) && is_click => {
            doc.select_ssh_row((id - NID_SSH_ROW_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_SSH_LOAD_ED25519 if is_click => {
            doc.select_ssh_preset(0);
            SemanticOutcome::Ok
        }
        NID_SSH_LOAD_RSA2048 if is_click => {
            doc.select_ssh_preset(1);
            SemanticOutcome::Ok
        }
        NID_SSH_COPY_SHA256 if is_click => {
            let _ = doc.copy_ssh_sha256();
            SemanticOutcome::Ok
        }
        NID_SSH_COPY_MD5 if is_click => {
            let _ = doc.copy_ssh_md5();
            SemanticOutcome::Ok
        }
        NID_SSH_SAVE_PUB if is_click => {
            if let Err(e) = doc.save_current_ssh_pub(fs) {
                doc.status = format!("Save SSH .pub failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_PWD_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_password_input(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.tab = Tab::SshPwd;
                doc.focus = FocusField::PwdInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PWD_AUDIT if is_click => {
            doc.tab = Tab::SshPwd;
            doc.status = format!(
                "Password audited (redacted): {} chars, {}.{} bits [{}]",
                doc.pwd_audit.length,
                doc.pwd_audit.effective_entropy_tenths / 10,
                doc.pwd_audit.effective_entropy_tenths % 10,
                doc.pwd_audit.tier.label()
            );
            SemanticOutcome::Ok
        }
        NID_PWD_CLEAR | NID_PWD_WIPE if is_click => {
            doc.clear_password();
            SemanticOutcome::Ok
        }
        NID_PWD_GEN_STRONG if is_click => {
            doc.generate_strong_password();
            SemanticOutcome::Ok
        }
        id if (NID_PWD_CHECK_BASE..NID_PWD_CHECK_BASE + 6).contains(&id) && is_click => {
            doc.select_pwd_check((id - NID_PWD_CHECK_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_PWD_SAMPLE_WEAK if is_click => {
            doc.load_password_preset(0);
            SemanticOutcome::Ok
        }
        NID_PWD_SAMPLE_FAIR if is_click => {
            doc.load_password_preset(1);
            SemanticOutcome::Ok
        }
        NID_PWD_SAMPLE_STRONG if is_click => {
            doc.load_password_preset(2);
            SemanticOutcome::Ok
        }

        _ => SemanticOutcome::NotFound,
    }
}
