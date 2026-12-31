//! OS-Native Semantic Control v3 tree builder, declarative command schema, zero-leak dispatch
//! sanitizer, and `OP_SEMANTIC_ACT` router for CertLab.
//!
//! Invariants enforced on every tab:
//! - Reserved `NID_APP_CTL` (`id=1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - Total nodes `<= 96` (`46-56` labeled interactive controls per tab), every interactive node
//!   carries `CAP_*` capability bits, hierarchical `parent_id` links (`Role::ScrollArea` / `Role::List`)
//! - Unique non-zero IDs, strictly in-bounds non-overlapping `Rect`s
//! - ZERO-LEAK: `NID_JWT_SECRET` and `NID_PWD_INPUT` strictly use `Role::Password` + `ST_SECRET`
//!   (empty semantic `value`), sensitive commands are marked `ST_SECRET` in `build_semantic_tree_for_dispatch`,
//!   and no private key, JWT secret, or password ever leaks into labels, values, status, or logs!
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    contains_secret_pattern, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor,
    Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_INVOKE, CAP_TOGGLE, ST_ENABLED,
    ST_INTERACTIVE, ST_SECRET, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    contains_private_key_material, now_ms, CertLabDoc, CertSubView, FocusField, JwtSubView, Tab,
};
use crate::layout::{self, APP_CTL_RECT, CERT_VISIBLE_ROWS, STATUS_RECT};

// Top Bar (10..=16) (NID_APP_CTL = 1 is reserved!)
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
pub const NID_CERT_BANNER: u32 = 40; // Role::ScrollArea parent for NID_CERT_ROW_BASE..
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
pub const NID_JWT_HDR_LIST: u32 = 97; // Role::List parent for header rows
pub const NID_JWT_CLAIMS_LIST: u32 = 98; // Role::List parent for claim rows
pub const NID_JWT_JSON_SCROLL: u32 = 99; // Role::ScrollArea for decoded JSON / audit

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
pub const NID_SSH_LIST: u32 = 129; // Role::List parent for SSH rows
pub const NID_PWD_LIST: u32 = 130; // Role::List parent for password checks

// Global status bar
pub const NID_STATUS: u32 = 140;

/// Complete declarative Semantic Control v3 command surface for CertLab.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<x509|jwt|ssh>",
        summary: "Switch active security workbench tab",
    },
    CommandSpec {
        verb: "cert.preset",
        args: "<0..2|prev|next>",
        summary: "Load built-in X.509 certificate preset",
    },
    CommandSpec {
        verb: "cert.view",
        args: "<fields|der|pem>",
        summary: "Switch X.509 inspector view",
    },
    CommandSpec {
        verb: "cert.path",
        args: "<path>",
        summary: "Set certificate file path",
    },
    CommandSpec {
        verb: "cert.load",
        args: "[path]",
        summary: "Load and parse PEM/DER certificate",
    },
    CommandSpec {
        verb: "cert.scan",
        args: "",
        summary: "Scan /home for certificate files",
    },
    CommandSpec {
        verb: "cert.save",
        args: "[path]",
        summary: "Save active certificate as PEM",
    },
    CommandSpec {
        verb: "cert.verify",
        args: "",
        summary: "Audit X.509 certificate trust chain",
    },
    CommandSpec {
        verb: "cert.expiry",
        args: "",
        summary: "Audit certificate validity window",
    },
    CommandSpec {
        verb: "cert.sha256",
        args: "",
        summary: "Copy X.509 SHA-256 fingerprint",
    },
    CommandSpec {
        verb: "cert.row",
        args: "<0..9>",
        summary: "Select X.509 inspector row",
    },
    CommandSpec {
        verb: "cert.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll X.509 DER/PEM inspector",
    },
    CommandSpec {
        verb: "jwt.preset",
        args: "<0..2>",
        summary: "Load built-in JWT sample token",
    },
    CommandSpec {
        verb: "jwt.token",
        args: "<compact_jwt>",
        summary: "Set and decode compact JWT token",
    },
    CommandSpec {
        verb: "jwt.decode",
        args: "",
        summary: "Decode and verify active JWT",
    },
    CommandSpec {
        verb: "jwt.secret",
        args: "<secret=VAL|demo|clear>",
        summary: "Set masked HS256 secret (redacted)",
    },
    CommandSpec {
        verb: "jwt.sign",
        args: "",
        summary: "Re-sign JWT payload with HS256",
    },
    CommandSpec {
        verb: "jwt.tamper",
        args: "",
        summary: "Tamper signature byte for test",
    },
    CommandSpec {
        verb: "jwt.view",
        args: "<decoded|audit>",
        summary: "Switch JWT decoded or audit view",
    },
    CommandSpec {
        verb: "jwt.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll JWT decoded JSON viewport",
    },
    CommandSpec {
        verb: "jwt.copy",
        args: "",
        summary: "Copy decoded JWT claims JSON",
    },
    CommandSpec {
        verb: "ssh.preset",
        args: "<0|1|ed25519|rsa>",
        summary: "Load OpenSSH public key sample",
    },
    CommandSpec {
        verb: "ssh.key",
        args: "<openssh_pubkey>",
        summary: "Parse custom OpenSSH public key",
    },
    CommandSpec {
        verb: "ssh.gen",
        args: "",
        summary: "Generate demo Ed25519 public key",
    },
    CommandSpec {
        verb: "ssh.save",
        args: "",
        summary: "Save active SSH public key (.pub)",
    },
    CommandSpec {
        verb: "ssh.copy",
        args: "<sha256|md5>",
        summary: "Copy SSH SHA256 or MD5 fingerprint",
    },
    CommandSpec {
        verb: "pwd.audit",
        args: "<password=VAL|weak|fair|strong|gen|clear>",
        summary: "Audit password entropy (redacted)",
    },
    CommandSpec {
        verb: "wipe",
        args: "",
        summary: "Zero-leak wipe all secrets",
    },
    CommandSpec {
        verb: "export",
        args: "<md|pdf|json>",
        summary: "Export redacted audit report",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset all CertLab demo samples",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active security summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CertLab.
pub fn schema_json(doc: &CertLabDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("certlab", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Detect whether a semantic command/arg string may carry a JWT secret, password, or private key.
pub fn is_sensitive_command_text(raw: &str) -> bool {
    if contains_secret_pattern(raw) || contains_private_key_material(raw) {
        return true;
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "jwt.secret") || verb_eq(verb, "jwt.key") {
        let trimmed = args.trim();
        return !(trimmed.is_empty()
            || verb_eq(trimmed, "demo")
            || verb_eq(trimmed, "clear"));
    }
    if verb_eq(verb, "pwd.audit") || verb_eq(verb, "pwd.set") || verb_eq(verb, "pwd.check") {
        let trimmed = args.trim();
        return !(trimmed.is_empty()
            || verb_eq(trimmed, "weak")
            || verb_eq(trimmed, "fair")
            || verb_eq(trimmed, "strong")
            || verb_eq(trimmed, "gen")
            || verb_eq(trimmed, "clear"));
    }
    false
}

/// Build a semantic tree snapshot for `dispatch_semantic_act_logged` / `dispatch_action_logged`
/// that automatically flags `node_id` with `ST_SECRET` whenever `raw_arg` carries secret
/// material (JWT secrets, passwords, or private keys), guaranteeing ZERO plaintext log leakage.
pub fn build_semantic_tree_for_dispatch(
    doc: &CertLabDoc,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(doc);
    if !is_sensitive_command_text(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            states,
            n.rect,
            &n.label,
            &n.value,
        );
    }
    masked
}

fn push_toggle_btn(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

/// Build the bounded (`<= 96` nodes, `48-56` interactive controls) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &CertLabDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1, strictly zero-leak summary)
    let cert_cn = doc
        .cert_parsed
        .as_ref()
        .map(|c| c.subject.cn.as_str())
        .unwrap_or("none");
    let ctl_summary = format!(
        "tab={} | cert={} | jwt={} | pwd={} | shield=zero-leak",
        doc.tab.label(),
        cert_cn,
        doc.jwt_report.sig_status.badge(),
        doc.pwd_audit.tier.label()
    );
    tree.app_control(APP_CTL_RECT, "CertLab Control", &ctl_summary);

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
    let pwd_preset_names = [
        "Weak Password Sample",
        "Fair Password Sample",
        "Strong Password Sample",
    ];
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
            "CN={} | v{} | {} | {} | CA={} | scroll={}",
            c.subject.cn,
            c.version,
            c.validity_status.badge(),
            c.pubkey_alg_name,
            if c.is_ca { "TRUE" } else { "FALSE" },
            doc.cert_scroll
        ),
        Err(e) => format!("Parse Error: {e}"),
    };
    tree.scrollarea(
        NID_CERT_BANNER,
        layout::cert_banner_rect(),
        "X.509 Inspector View",
        &banner_val,
    );

    push_toggle_btn(
        tree,
        NID_CERT_VIEW_FIELDS,
        layout::cert_view_fields_rect(),
        "View X.509 Fields",
        doc.cert_view == CertSubView::Fields,
    );
    push_toggle_btn(
        tree,
        NID_CERT_VIEW_DER,
        layout::cert_view_der_rect(),
        "View ASN.1 DER Tree",
        doc.cert_view == CertSubView::Asn1Der,
    );
    push_toggle_btn(
        tree,
        NID_CERT_VIEW_PEM,
        layout::cert_view_pem_rect(),
        "View PEM Armor",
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

    // 10 interactive rows (children of NID_CERT_BANNER ScrollArea)
    match doc.cert_view {
        CertSubView::Fields => {
            let rows = doc.cert_field_rows();
            for i in 0..CERT_VISIBLE_ROWS {
                let (lbl, val) = rows
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| (format!("Field {}", i + 1), String::from("-")));
                tree.list_item_in(
                    NID_CERT_ROW_BASE + i as u32,
                    NID_CERT_BANNER,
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
                tree.list_item_in(
                    NID_CERT_ROW_BASE + i as u32,
                    NID_CERT_BANNER,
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
                let raw_line = lines.get(abs_i).copied().unwrap_or("-");
                let line = if contains_private_key_material(raw_line) {
                    "[REDACTED]"
                } else {
                    raw_line
                };
                tree.list_item_in(
                    NID_CERT_ROW_BASE + i as u32,
                    NID_CERT_BANNER,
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

    push_toggle_btn(
        tree,
        NID_JWT_VIEW_DECODED,
        layout::jwt_view_decoded_rect(),
        "Decoded JSON View",
        doc.jwt_view == JwtSubView::Decoded,
    );
    push_toggle_btn(
        tree,
        NID_JWT_VIEW_AUDIT,
        layout::jwt_view_audit_rect(),
        "Security Audit View",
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

    tree.list(
        NID_JWT_HDR_LIST,
        layout::jwt_hdr_list_rect(),
        "JWT Header Fields",
        "4 fields",
    );
    let h_rows = doc.jwt_header_rows();
    for (i, (k, v)) in h_rows.iter().enumerate() {
        tree.list_item_in(
            NID_JWT_HEADER_ROW_BASE + i as u32,
            NID_JWT_HDR_LIST,
            layout::jwt_header_row_rect(i),
            &format!("JWT Header: {k}"),
            v,
            doc.jwt_selected_row == i,
        );
    }

    let json_scroll_val = format!(
        "{} | line {}",
        if doc.jwt_view == JwtSubView::Decoded {
            "Decoded JSON"
        } else {
            "Security Audit"
        },
        doc.jwt_scroll + 1
    );
    tree.scrollarea(
        NID_JWT_JSON_SCROLL,
        layout::jwt_header_json_rect(),
        "JWT Decoded JSON Scroll",
        &json_scroll_val,
    );

    tree.list(
        NID_JWT_CLAIMS_LIST,
        layout::jwt_claims_list_rect(),
        "JWT Payload Claims",
        "8 claims",
    );
    let c_rows = doc.jwt_claim_rows();
    for (i, (k, v)) in c_rows.iter().enumerate() {
        tree.list_item_in(
            NID_JWT_CLAIM_ROW_BASE + i as u32,
            NID_JWT_CLAIMS_LIST,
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
    let ssh_preview = if contains_private_key_material(&doc.ssh_input) {
        String::from("[REDACTED]")
    } else if doc.ssh_input.len() > 72 {
        format!("{}...", &doc.ssh_input[..69])
    } else {
        doc.ssh_input.clone()
    };
    tree.list(
        NID_SSH_LIST,
        layout::ssh_list_hdr_rect(),
        "OpenSSH Key Fields",
        "5 rows",
    );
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
        tree.list_item_in(
            NID_SSH_ROW_BASE + i as u32,
            NID_SSH_LIST,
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

    tree.list(
        NID_PWD_LIST,
        layout::pwd_list_hdr_rect(),
        "Password Policy Checks",
        "6 checks",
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
        tree.list_item_in(
            NID_PWD_CHECK_BASE + i as u32,
            NID_PWD_LIST,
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

/// Execute a Semantic Control v3 command string against CertLab state (with strict redaction!).
pub fn execute_command(
    doc: &mut CertLabDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "certlab", "empty command");
        return SemanticOutcome::Unsupported;
    }

    // Immediate private key interception regardless of verb
    if contains_private_key_material(raw) {
        doc.status = String::from("Private key material blocked and redacted by Zero-Leak Shield");
        doc.sem_log.log_secret(
            now_ms(),
            LogActor::Agent,
            NID_APP_CTL,
            "private_key.blocked",
            "CertLab Control",
        );
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "certlab", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: certlab v{} | {} cmds | {}B",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "schema",
            "certlab",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let cert_cn = doc
            .cert_parsed
            .as_ref()
            .map(|c| c.subject.cn.as_str())
            .unwrap_or("none");
        let summary = format!(
            "Tab={} | Cert={} | JWT={} | Pwd={} | Shield=ON",
            doc.tab.label(),
            cert_cn,
            doc.jwt_report.sig_status.badge(),
            doc.pwd_audit.tier.label()
        );
        doc.status = summary.clone();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "certlab", &summary);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "x509") || verb_eq(tok, "cert") || verb_eq(tok, "pem") {
            doc.select_tab(Tab::X509);
        } else if verb_eq(tok, "jwt") || verb_eq(tok, "hs256") {
            doc.select_tab(Tab::Jwt);
        } else if verb_eq(tok, "ssh") || verb_eq(tok, "pwd") || verb_eq(tok, "ssh_pwd") {
            doc.select_tab(Tab::SshPwd);
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "tab", tok, "unknown tab");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "tab", doc.tab.label(), "switched");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.preset") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "prev") {
            doc.prev_cert_preset();
        } else if verb_eq(tok, "next") {
            doc.next_cert_preset();
        } else if let Ok(idx) = tok.parse::<usize>() {
            if idx >= doc.cert_presets.len() {
                doc.sem_log
                    .log_error(now_ms(), NID_APP_CTL, "cert.preset", tok, "out of range");
                return SemanticOutcome::Unsupported;
            }
            doc.select_cert_preset(idx);
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "cert.preset", tok, "invalid preset");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.preset", tok, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.view") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "fields") {
            doc.set_cert_view(CertSubView::Fields);
        } else if verb_eq(tok, "der") || verb_eq(tok, "asn1") {
            doc.set_cert_view(CertSubView::Asn1Der);
        } else if verb_eq(tok, "pem") {
            doc.set_cert_view(CertSubView::PemArmor);
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "cert.view", tok, "unknown view");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.view", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.cert_path = String::from(p);
        doc.status = format!("Certificate path set: {}", doc.cert_path);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.path", p, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.cert_path = String::from(p);
        }
        return match doc.load_cert_from_fs(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Load cert failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "cert.scan") {
        return match doc.scan_home_certs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Scan /home failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "cert.save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.cert_path = String::from(p);
        }
        return match doc.save_current_pem(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Save PEM failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "cert.verify") {
        doc.verify_cert_chain();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.verify", "x509", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.expiry") {
        doc.check_cert_expiry();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.expiry", "x509", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.sha256") {
        let _ = doc.copy_cert_sha256();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.sha256", "x509", "copied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.row") {
        let (tok, _) = parse_command_line(args);
        let Ok(row) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if row >= CERT_VISIBLE_ROWS {
            return SemanticOutcome::Unsupported;
        }
        doc.tab = Tab::X509;
        doc.select_cert_row(row);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "cert.row", tok, "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cert.scroll") {
        doc.tab = Tab::X509;
        return if doc.scroll_cert_arg(args) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "cert.scroll", "x509", args.trim());
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "jwt.preset") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= doc.jwt_presets.len() {
            return SemanticOutcome::Unsupported;
        }
        doc.select_jwt_preset(idx);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "jwt.preset", tok, doc.jwt_report.sig_status.badge());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.token") {
        let tok = parse_kv_arg(args, "token").unwrap_or(args).trim();
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_jwt_token(tok);
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "jwt.token",
            "jwt",
            doc.jwt_report.sig_status.badge(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.decode") || verb_eq(verb, "jwt.verify") {
        doc.decode_jwt();
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "jwt.decode",
            "jwt",
            doc.jwt_report.sig_status.badge(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.secret") {
        doc.tab = Tab::Jwt;
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(trimmed, "demo") {
            doc.load_demo_jwt_secret();
        } else if verb_eq(trimmed, "clear") {
            doc.clear_jwt_secret();
        } else {
            let val = parse_kv_arg(args, "secret").unwrap_or(trimmed);
            doc.set_jwt_secret(val);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.sign") {
        doc.resign_current_jwt();
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "jwt.sign",
            "jwt",
            doc.jwt_report.sig_status.badge(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.tamper") {
        doc.tamper_jwt_signature();
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "jwt.tamper",
            "jwt",
            doc.jwt_report.sig_status.badge(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.view") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "decoded") {
            doc.set_jwt_view(JwtSubView::Decoded);
        } else if verb_eq(tok, "audit") {
            doc.set_jwt_view(JwtSubView::SecurityAudit);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "jwt.view", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.scroll") {
        doc.tab = Tab::Jwt;
        return if doc.scroll_jwt_arg(args) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "jwt.scroll", "jwt", args.trim());
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "jwt.copy") {
        let _ = doc.copy_jwt_claims();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "jwt.copy", "jwt", "copied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ssh.preset") {
        let (tok, _) = parse_command_line(args);
        if tok == "0" || verb_eq(tok, "ed25519") {
            doc.select_ssh_preset(0);
        } else if tok == "1" || verb_eq(tok, "rsa") || verb_eq(tok, "rsa2048") {
            doc.select_ssh_preset(1);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "ssh.preset", tok, "loaded");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ssh.key") {
        let key = args.trim();
        if key.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_ssh_key(key);
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "ssh.key",
            "ssh",
            if doc.ssh_parsed.is_ok() { "parsed" } else { "error" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ssh.gen") {
        doc.generate_next_demo_ssh();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "ssh.gen", "ed25519", "generated");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ssh.save") {
        return match doc.save_current_ssh_pub(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Save SSH .pub failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "ssh.copy") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "sha256") || tok.is_empty() {
            let _ = doc.copy_ssh_sha256();
        } else if verb_eq(tok, "md5") {
            let _ = doc.copy_ssh_md5();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "ssh.copy", tok, "copied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pwd.audit") {
        doc.tab = Tab::SshPwd;
        let trimmed = args.trim();
        if trimmed.is_empty() {
            doc.status = format!(
                "Password audited (redacted): {} chars, {}.{} bits [{}]",
                doc.pwd_audit.length,
                doc.pwd_audit.effective_entropy_tenths / 10,
                doc.pwd_audit.effective_entropy_tenths % 10,
                doc.pwd_audit.tier.label()
            );
            doc.sem_log.log_secret(
                now_ms(),
                LogActor::Agent,
                NID_PWD_INPUT,
                "pwd.audit",
                "Password Input",
            );
            return SemanticOutcome::Ok;
        }
        if verb_eq(trimmed, "weak") {
            doc.load_password_preset(0);
        } else if verb_eq(trimmed, "fair") || verb_eq(trimmed, "moderate") {
            doc.load_password_preset(1);
        } else if verb_eq(trimmed, "strong") {
            doc.load_password_preset(2);
        } else if verb_eq(trimmed, "gen") {
            doc.generate_strong_password();
        } else if verb_eq(trimmed, "clear") {
            doc.clear_password();
        } else {
            let val = parse_kv_arg(args, "password").unwrap_or(trimmed);
            doc.set_password_input(val);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wipe") {
        doc.wipe_all_secrets();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (tok, _) = parse_command_line(args);
        let res = if verb_eq(tok, "md") || verb_eq(tok, "markdown") {
            doc.export_markdown_to_fs(fs)
        } else if verb_eq(tok, "pdf") {
            doc.export_pdf_to_fs(fs)
        } else if verb_eq(tok, "json") {
            doc.export_json_to_fs(fs)
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "export", tok, "unknown format");
            return SemanticOutcome::Unsupported;
        };
        return match res {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "reset") {
        doc.reset_all_demos();
        return SemanticOutcome::Ok;
    }

    doc.sem_log
        .log_error(now_ms(), NID_APP_CTL, verb, "certlab", "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming Semantic Control v3 `OP_SEMANTIC_ACT` directly against `CertLabDoc`
/// and `FsBackend`, handling ALL 8 `SemanticAction` variants + `SetValue` fallback on `NID_APP_CTL`.
pub fn handle_semantic_act(
    doc: &mut CertLabDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);

    match node_id {
        // Reserved Root Command/Action Controller
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => match doc.tab {
                Tab::X509 => {
                    if doc.scroll_cert_arg(dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                Tab::Jwt => {
                    if doc.scroll_jwt_arg(dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                Tab::SshPwd => SemanticOutcome::Unsupported,
            },
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },

        // Top bar
        NID_TAB_X509 if is_click || matches!(action, SemanticAction::Focus) => {
            doc.select_tab(Tab::X509);
            SemanticOutcome::Ok
        }
        NID_TAB_JWT if is_click || matches!(action, SemanticAction::Focus) => {
            doc.select_tab(Tab::Jwt);
            SemanticOutcome::Ok
        }
        NID_TAB_SSH_PWD if is_click || matches!(action, SemanticAction::Focus) => {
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
        NID_CERT_BANNER => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_cert_arg(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.tab = Tab::X509;
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CERT_VIEW_FIELDS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_cert_view(CertSubView::Fields);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                let next = match doc.cert_view {
                    CertSubView::Fields => CertSubView::Asn1Der,
                    CertSubView::Asn1Der => CertSubView::PemArmor,
                    CertSubView::PemArmor => CertSubView::Fields,
                };
                doc.set_cert_view(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CERT_VIEW_DER => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_cert_view(CertSubView::Asn1Der);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                let next = if doc.cert_view == CertSubView::Asn1Der {
                    CertSubView::Fields
                } else {
                    CertSubView::Asn1Der
                };
                doc.set_cert_view(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CERT_VIEW_PEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_cert_view(CertSubView::PemArmor);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                let next = if doc.cert_view == CertSubView::PemArmor {
                    CertSubView::Fields
                } else {
                    CertSubView::PemArmor
                };
                doc.set_cert_view(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_JWT_VIEW_DECODED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_jwt_view(JwtSubView::Decoded);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                let next = if doc.jwt_view == JwtSubView::Decoded {
                    JwtSubView::SecurityAudit
                } else {
                    JwtSubView::Decoded
                };
                doc.set_jwt_view(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JWT_VIEW_AUDIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_jwt_view(JwtSubView::SecurityAudit);
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                let next = if doc.jwt_view == JwtSubView::SecurityAudit {
                    JwtSubView::Decoded
                } else {
                    JwtSubView::SecurityAudit
                };
                doc.set_jwt_view(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_JWT_JSON_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_jwt_arg(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.tab = Tab::Jwt;
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            doc.sem_log.log_secret(
                now_ms(),
                LogActor::Agent,
                NID_PWD_INPUT,
                "pwd.audit",
                "Password Input",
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

        NID_CERT_DETAIL
        | NID_JWT_BANNER
        | NID_JWT_DETAIL
        | NID_JWT_HDR_LIST
        | NID_JWT_CLAIMS_LIST
        | NID_SSH_LIST
        | NID_PWD_LIST
        | NID_PWD_METER
        | NID_PWD_SHIELD
        | NID_STATUS => SemanticOutcome::Unsupported,

        _ => SemanticOutcome::NotFound,
    }
}
