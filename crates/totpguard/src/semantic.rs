//! TotpGuard — OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative schema generator, and strict zero-leak `OP_SEMANTIC_ACT` router.
//!
//! ZERO-LEAK SECURITY INVARIANTS:
//! - `NID_PASS_INPUT` and `NID_EDIT_SECRET` ALWAYS use `tree.password(...)` (`Role::Password`
//!   + `ST_SECRET`, empty semantic value).
//! - NEVER publish raw Base32 seeds, raw `otpauth://` URIs, recovery keys, or master passphrases
//!   in any semantic node label/value, `NID_APP_CTL` summary, `semantic.schema.json`, status bar,
//!   or `SemanticLogger` entry!
//! - `build_semantic_tree_for_dispatch` marks `NID_APP_CTL` with `ST_SECRET` whenever the
//!   command/payload carries passphrases, Base32 seeds, `otpauth://` URIs, or recovery keys so
//!   `dispatch_action_logged` / `dispatch_semantic_act_logged` ALWAYS redacts to `"[REDACTED]"`.
//! - When `doc.locked == true`, omit all account list items, hide all OTP codes and QR status,
//!   and expose only locked-vault unlock controls + `NID_APP_CTL`.

use alloc::{format, string::String, vec::Vec};
#[cfg(test)]
use app_semantic::{dispatch_action_logged, SemanticLogger};
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SELECT, ST_ENABLED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::crypto::zeroize_string;
use crate::layout;
use crate::model::{FilterCategory, FocusField, VaultDoc, VISIBLE_ACCOUNTS};
use crate::otp::{Category, HashAlgo, OtpType};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved)
pub const NID_SAVE_VAULT: u32 = 10;
pub const NID_LOAD_VAULT: u32 = 11;
pub const NID_EXPORT_JSON: u32 = 12;
pub const NID_UNDO: u32 = 13;
pub const NID_REDO: u32 = 14;
pub const NID_LIVE_CLOCK: u32 = 15;
pub const NID_STEP_10S: u32 = 16;
pub const NID_STEP_30S: u32 = 17;
pub const NID_PASS_INPUT: u32 = 18;
pub const NID_LOCK_UNLOCK: u32 = 19;

pub const NID_LOCKED_PANEL: u32 = 20;
pub const NID_UNLOCK_MAIN: u32 = 21;
pub const NID_ACCOUNT_LIST: u32 = 23;

pub const NID_SEARCH_INPUT: u32 = 24;
pub const NID_CLEAR_SEARCH: u32 = 25;
pub const NID_CAT_ALL: u32 = 26;
pub const NID_CAT_WORK: u32 = 27;
pub const NID_CAT_CLOUD: u32 = 28;
pub const NID_CAT_PERSONAL: u32 = 29;
pub const NID_ACCOUNT_BASE: u32 = 30; // 30..=35 (up to 6 visible rows, children of NID_ACCOUNT_LIST)
pub const NID_LIST_PREV: u32 = 36;
pub const NID_LIST_NEXT: u32 = 37;
pub const NID_NEW_FORM: u32 = 38;
pub const NID_DUP_ACCOUNT: u32 = 39;
pub const NID_DEL_ACCOUNT: u32 = 40;

pub const NID_ACTIVE_CODE_PANEL: u32 = 42;
pub const NID_COPY_CODE: u32 = 43;
pub const NID_COUNTER_OR_NEXT: u32 = 44;
pub const NID_SHOW_QR: u32 = 45;
pub const NID_QR_PANEL: u32 = 46;

pub const NID_EDIT_ISSUER: u32 = 50;
pub const NID_EDIT_ACCOUNT: u32 = 51;
pub const NID_EDIT_SECRET: u32 = 52;
pub const NID_GEN_SEED: u32 = 53;
pub const NID_IMPORT_URI: u32 = 54;

pub const NID_TYPE_TOTP: u32 = 55;
pub const NID_TYPE_HOTP: u32 = 56;
pub const NID_ALGO_SHA1: u32 = 57;
pub const NID_ALGO_SHA256: u32 = 58;
pub const NID_DIGITS_6: u32 = 59;
pub const NID_DIGITS_8: u32 = 60;
pub const NID_PERIOD_30: u32 = 61;
pub const NID_PERIOD_60: u32 = 62;
pub const NID_FORM_CAT_WORK: u32 = 63;
pub const NID_FORM_CAT_CLOUD: u32 = 64;
pub const NID_FORM_CAT_PERSONAL: u32 = 65;

pub const NID_ADD_ACCOUNT: u32 = 66;
pub const NID_UPDATE_ACCOUNT: u32 = 67;
pub const NID_CLEAR_FORM: u32 = 68;

pub const NID_STATUS: u32 = 90;

/// Declarative Semantic Control v3 command catalog for TotpGuard (`NID_APP_CTL`, zero secrets).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "select", args: "<idx|issuer>", summary: "Select account by row or issuer" },
    CommandSpec { verb: "search", args: "<query>", summary: "Search accounts by issuer/email" },
    CommandSpec { verb: "search.clear", args: "", summary: "Clear account search filter" },
    CommandSpec { verb: "filter", args: "<all|work|cloud|personal>", summary: "Filter vault by category" },
    CommandSpec { verb: "scroll", args: "<up|down|top|bottom>", summary: "Scroll account vault list" },
    CommandSpec { verb: "copy", args: "", summary: "Copy active account 2FA code" },
    CommandSpec { verb: "verify", args: "<code> [window=N]", summary: "Verify TOTP/HOTP code (const-time)" },
    CommandSpec { verb: "clock.live", args: "<on|off|toggle>", summary: "Toggle live 1Hz TOTP clock" },
    CommandSpec { verb: "clock.step", args: "<+N|secs>", summary: "Advance TOTP clock in seconds" },
    CommandSpec { verb: "hotp.next", args: "", summary: "Increment HOTP counter or +30s" },
    CommandSpec { verb: "qr", args: "<show|hide|toggle>", summary: "Toggle zero-leak QR preview" },
    CommandSpec { verb: "account.new", args: "", summary: "Clear form for new 2FA account" },
    CommandSpec { verb: "account.add", args: "issuer=<N> [account=<E>] [type=totp|hotp] [algo=sha1|sha256] [digits=6|8] [period=30|60] [cat=...]", summary: "Add 2FA account (secrets redacted)" },
    CommandSpec { verb: "account.update", args: "[issuer=<N>] [account=<E>] [cat=...]", summary: "Update selected account metadata" },
    CommandSpec { verb: "account.dup", args: "", summary: "Duplicate selected account" },
    CommandSpec { verb: "account.del", args: "", summary: "Delete account and zeroize seed" },
    CommandSpec { verb: "seed.gen", args: "", summary: "Generate 160-bit masked Base32 seed" },
    CommandSpec { verb: "import", args: "<otpauth_uri>", summary: "Import otpauth URI (redacted)" },
    CommandSpec { verb: "passphrase", args: "<masked_input>", summary: "Set masked master passphrase" },
    CommandSpec { verb: "lock", args: "[masked_pass]", summary: "Encrypt vault and zeroize RAM" },
    CommandSpec { verb: "unlock", args: "[masked_pass]", summary: "Decrypt and unlock vault" },
    CommandSpec { verb: "vault.save", args: "", summary: "Save encrypted .totp.enc vault" },
    CommandSpec { verb: "vault.load", args: "", summary: "Load and verify encrypted vault" },
    CommandSpec { verb: "export.redacted", args: "", summary: "Export zero-secret JSON inventory" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last vault edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone vault edit" },
    CommandSpec { verb: "help", args: "", summary: "List commands in status bar" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema stats" },
    CommandSpec { verb: "status", args: "", summary: "Report non-secret vault status" },
];

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
    }
    false
}

fn looks_like_base32_secret_token(tok: &str) -> bool {
    let clean: Vec<u8> = tok
        .bytes()
        .filter(|&b| !matches!(b, b'-' | b'=' | b'"' | b'\''))
        .collect();
    if clean.len() < 12 {
        return false;
    }
    let all_b32 = clean
        .iter()
        .all(|&b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b));
    if !all_b32 {
        return false;
    }
    let has_digit = clean.iter().any(|&b| (b'2'..=b'7').contains(&b));
    has_digit || clean.len() >= 16
}

/// Strictly detect ANY sensitive TotpGuard command or payload (passphrases, Base32 seeds,
/// `otpauth://` URIs, recovery codes, or credential key=value pairs) so zero secrets ever
/// reach `SemanticLogger`, `doc.status`, or the semantic tree.
pub fn is_sensitive_totp_payload(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    if contains_secret_pattern(raw) || contains_ascii_ci(raw, "otpauth://") {
        return true;
    }
    for key in [
        "pass=",
        "passphrase=",
        "seed=",
        "uri=",
        "otpauth=",
        "recovery=",
        "recovery_code=",
        "backup=",
        "key=",
    ] {
        if contains_ascii_ci(raw, key) {
            return true;
        }
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "passphrase")
        || verb_eq(verb, "pass")
        || verb_eq(verb, "password")
        || verb_eq(verb, "secret")
        || verb_eq(verb, "seed")
        || verb_eq(verb, "import")
        || verb_eq(verb, "uri")
        || verb_eq(verb, "recovery")
    {
        return true;
    }
    if !args.is_empty()
        && (verb_eq(verb, "unlock")
            || verb_eq(verb, "lock")
            || verb_eq(verb, "account.add")
            || verb_eq(verb, "account.update")
            || verb_eq(verb, "add")
            || verb_eq(verb, "update")
            || verb_eq(verb, "vault.save")
            || verb_eq(verb, "vault.load"))
    {
        return true;
    }
    for tok in raw.split(|c: char| c.is_whitespace() || matches!(c, '?' | '&' | '=' | ',' | ';')) {
        if looks_like_base32_secret_token(tok) {
            return true;
        }
    }
    false
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`, zero secrets) for TotpGuard.
pub fn schema_json(doc: &VaultDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("totpguard", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_select_btn(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

/// Build the bounded (`<= 120` nodes) OS-Native Semantic Control v3 tree for `TotpGuard`.
pub fn build_semantic_tree(doc: &VaultDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, zero secrets!)
    let ctl_summary = if doc.locked {
        String::from("LOCKED | vault encrypted | secrets zeroized")
    } else {
        let sel = doc
            .selected_account()
            .map(|a| a.issuer.as_str())
            .unwrap_or("none");
        format!(
            "UNLOCKED | {} accts | sel={} | filter={} | {}",
            doc.accounts.len(),
            sel,
            doc.filter_cat.as_str(),
            if doc.live_clock { "live" } else { "paused" }
        )
    };
    tree.app_control(layout::app_control_rect(), "TotpGuard Control", &ctl_summary);

    if doc.locked {
        // Locked mode: expose ONLY unlock / load controls & masked passphrase field.
        tree.button(NID_LOAD_VAULT, layout::load_vault_rect(), "Load Encrypted Vault", true, false);
        tree.password(
            NID_PASS_INPUT,
            layout::pass_input_rect(),
            "Vault Master Passphrase",
            doc.focus == FocusField::Passphrase,
        );
        tree.button(NID_LOCK_UNLOCK, layout::lock_unlock_rect(), "Unlock Vault", true, true);
        tree.panel(
            NID_LOCKED_PANEL,
            layout::locked_info_rect(),
            "Vault Locked",
            "All 2FA codes, seeds, and QR matrices are encrypted and zeroized",
        );
        tree.button(NID_UNLOCK_MAIN, layout::unlock_main_rect(), "Unlock Vault Now", true, true);
        tree.label_val(NID_STATUS, layout::STATUS_RECT, "Status", &doc.status);
        return tree;
    }

    // 1. Top Toolbar (10 interactive nodes)
    tree.button(NID_SAVE_VAULT, layout::save_vault_rect(), "Save Encrypted Vault", true, false);
    tree.button(NID_LOAD_VAULT, layout::load_vault_rect(), "Load Encrypted Vault", true, false);
    tree.button(NID_EXPORT_JSON, layout::export_json_rect(), "Export Redacted JSON", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.checkbox(
        NID_LIVE_CLOCK,
        layout::live_clock_rect(),
        "Live 1Hz TOTP Clock",
        doc.live_clock,
        true,
    );
    tree.push(
        NID_STEP_10S,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
        layout::step_10s_rect(),
        "Step Clock +10s",
        "",
    );
    tree.push(
        NID_STEP_30S,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
        layout::step_30s_rect(),
        "Step Clock +30s",
        "",
    );
    // STRICT ZERO-LEAK: Role::Password + ST_SECRET, empty semantic value!
    tree.password(
        NID_PASS_INPUT,
        layout::pass_input_rect(),
        "Vault Master Passphrase",
        doc.focus == FocusField::Passphrase,
    );
    tree.button(NID_LOCK_UNLOCK, layout::lock_unlock_rect(), "Lock Vault", true, false);

    // 2. Left Column — Search, Category Filters, Scrollable Account List, Actions
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search 2FA Accounts",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::clear_search_rect(),
        "Clear Search Filter",
        !doc.search_query.is_empty(),
        false,
    );
    tree.tab(
        NID_CAT_ALL,
        layout::cat_all_rect(),
        "Category: All",
        doc.filter_cat == FilterCategory::All,
        false,
    );
    tree.tab(
        NID_CAT_WORK,
        layout::cat_work_rect(),
        "Category: Work",
        doc.filter_cat == FilterCategory::Work,
        false,
    );
    tree.tab(
        NID_CAT_CLOUD,
        layout::cat_cloud_rect(),
        "Category: Cloud",
        doc.filter_cat == FilterCategory::Cloud,
        false,
    );
    tree.tab(
        NID_CAT_PERSONAL,
        layout::cat_personal_rect(),
        "Category: Personal",
        doc.filter_cat == FilterCategory::Personal,
        false,
    );

    let filtered_total = doc.filtered_indices().len();
    let vis = doc.visible_account_indices();
    let list_val = if filtered_total == 0 {
        String::from("0 accounts")
    } else {
        format!(
            "{}-{} of {} accounts",
            doc.list_scroll + 1,
            doc.list_scroll + vis.len(),
            filtered_total
        )
    };
    tree.scrollarea(
        NID_ACCOUNT_LIST,
        layout::account_list_rect(),
        "2FA Accounts List",
        &list_val,
    );

    for (row, &idx) in vis.iter().enumerate() {
        let acc = &doc.accounts[idx];
        let code = acc.formatted_code(doc.unix_secs);
        let tail = match acc.otp_type {
            OtpType::Totp => format!("{}s", acc.remaining_secs(doc.unix_secs)),
            OtpType::Hotp => format!("#{}", acc.counter),
        };
        let val = format!("{} | {} | {}", code, acc.otp_type.badge(), tail);
        tree.list_item_in(
            NID_ACCOUNT_BASE + row as u32,
            NID_ACCOUNT_LIST,
            layout::account_row_rect(row),
            &acc.issuer,
            &val,
            acc.id == doc.selected_id,
        );
    }

    tree.button(NID_LIST_PREV, layout::list_prev_rect(), "Previous Page", doc.list_scroll > 0, false);
    tree.button(
        NID_LIST_NEXT,
        layout::list_next_rect(),
        "Next Page",
        doc.list_scroll + VISIBLE_ACCOUNTS < filtered_total,
        false,
    );
    tree.button(NID_NEW_FORM, layout::new_form_rect(), "New Account Form", true, false);
    tree.button(
        NID_DUP_ACCOUNT,
        layout::dup_account_rect(),
        "Duplicate Account",
        doc.selected_account().is_some(),
        false,
    );
    tree.button(
        NID_DEL_ACCOUNT,
        layout::del_account_rect(),
        "Delete Account",
        doc.selected_account().is_some(),
        false,
    );

    // 3. Center Column — Active Token Readout, Copy, HOTP/+30s, QR Toggle & QR Panel
    let (hero_val, is_hotp) = if let Some(acc) = doc.selected_account() {
        let code = acc.formatted_code(doc.unix_secs);
        let next = acc.formatted_next_code(doc.unix_secs);
        let meta = match acc.otp_type {
            OtpType::Totp => format!(
                "{} | {} | {}s left | Next {}",
                acc.issuer,
                code,
                acc.remaining_secs(doc.unix_secs),
                next
            ),
            OtpType::Hotp => format!("{} | {} | Counter #{} | Next {}", acc.issuer, code, acc.counter, next),
        };
        (meta, acc.otp_type == OtpType::Hotp)
    } else {
        (String::from("No account selected"), false)
    };
    tree.panel(
        NID_ACTIVE_CODE_PANEL,
        layout::active_code_panel_rect(),
        "Active 2FA Code",
        &hero_val,
    );
    tree.button(
        NID_COPY_CODE,
        layout::copy_code_rect(),
        "Copy Current 2FA Code",
        doc.selected_account().is_some(),
        false,
    );
    let step_lbl = if is_hotp {
        "Increment HOTP Counter"
    } else {
        "Preview Next TOTP (+30s)"
    };
    tree.button(
        NID_COUNTER_OR_NEXT,
        layout::counter_or_next_rect(),
        step_lbl,
        doc.selected_account().is_some(),
        false,
    );
    tree.checkbox(
        NID_SHOW_QR,
        layout::show_qr_rect(),
        "Show QR Preview",
        doc.show_qr,
        doc.selected_account().is_some(),
    );
    let qr_val = if doc.show_qr {
        if let Some(mat) = &doc.cached_qr {
            format!("Visible: QR v{} ({}x{}) ECC-L (URI redacted)", mat.version, mat.size, mat.size)
        } else {
            String::from("Unavailable")
        }
    } else {
        String::from("Hidden (Zero-Leak Mode)")
    };
    tree.panel(NID_QR_PANEL, layout::qr_display_rect(), "QR Provisioning Preview", &qr_val);

    // 4. Right Column — Account Editor & `otpauth://` Provisioning Form
    tree.textbox(
        NID_EDIT_ISSUER,
        layout::edit_issuer_rect(),
        "Issuer Name",
        &doc.form_issuer,
        doc.focus == FocusField::Issuer,
    );
    tree.textbox(
        NID_EDIT_ACCOUNT,
        layout::edit_account_rect(),
        "Account Email",
        &doc.form_account,
        doc.focus == FocusField::Account,
    );
    // STRICT ZERO-LEAK: Role::Password + ST_SECRET, empty semantic value!
    tree.password(
        NID_EDIT_SECRET,
        layout::edit_secret_rect(),
        "Base32 Secret or otpauth URI",
        doc.focus == FocusField::Secret,
    );
    tree.button(NID_GEN_SEED, layout::gen_seed_rect(), "Generate 160-bit Seed", true, false);
    tree.button(NID_IMPORT_URI, layout::import_uri_rect(), "Import otpauth URI", true, false);

    push_select_btn(&mut tree, NID_TYPE_TOTP, layout::type_totp_rect(), "Type: TOTP", doc.form_type == OtpType::Totp);
    push_select_btn(&mut tree, NID_TYPE_HOTP, layout::type_hotp_rect(), "Type: HOTP", doc.form_type == OtpType::Hotp);
    push_select_btn(&mut tree, NID_ALGO_SHA1, layout::algo_sha1_rect(), "Hash: SHA-1", doc.form_algo == HashAlgo::Sha1);
    push_select_btn(&mut tree, NID_ALGO_SHA256, layout::algo_sha256_rect(), "Hash: SHA-256", doc.form_algo == HashAlgo::Sha256);
    push_select_btn(&mut tree, NID_DIGITS_6, layout::digits_6_rect(), "6 Digits", doc.form_digits == 6);
    push_select_btn(&mut tree, NID_DIGITS_8, layout::digits_8_rect(), "8 Digits", doc.form_digits == 8);
    push_select_btn(&mut tree, NID_PERIOD_30, layout::period_30_rect(), "Period: 30s", doc.form_period == 30);
    push_select_btn(&mut tree, NID_PERIOD_60, layout::period_60_rect(), "Period: 60s", doc.form_period == 60);

    push_select_btn(&mut tree, NID_FORM_CAT_WORK, layout::form_cat_work_rect(), "Form: Work", doc.form_category == Category::Work);
    push_select_btn(&mut tree, NID_FORM_CAT_CLOUD, layout::form_cat_cloud_rect(), "Form: Cloud", doc.form_category == Category::Cloud);
    push_select_btn(&mut tree, NID_FORM_CAT_PERSONAL, layout::form_cat_personal_rect(), "Form: Personal", doc.form_category == Category::Personal);

    tree.button(NID_ADD_ACCOUNT, layout::add_account_rect(), "Add New 2FA Account", true, false);
    tree.button(
        NID_UPDATE_ACCOUNT,
        layout::update_account_rect(),
        "Update Selected Account",
        doc.selected_account().is_some(),
        false,
    );
    tree.button(NID_CLEAR_FORM, layout::clear_form_rect(), "Clear Account Form", true, false);

    // 5. Status Bar
    tree.label_val(NID_STATUS, layout::STATUS_RECT, "Status", &doc.status);

    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` whenever the target is a secret input OR the incoming
/// command/value payload carries passphrases, Base32 seeds, `otpauth://` URIs, or recovery keys.
pub fn build_semantic_tree_for_dispatch(
    doc: &VaultDoc,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(doc);
    let force_secret = node_id == NID_PASS_INPUT
        || node_id == NID_EDIT_SECRET
        || is_sensitive_totp_payload(raw_arg);
    if !force_secret {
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

fn handle_list_scroll(doc: &mut VaultDoc, raw: &str) -> SemanticOutcome {
    if doc.locked {
        return SemanticOutcome::Unsupported;
    }
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.filtered_indices().len().saturating_sub(VISIBLE_ACCOUNTS);
    if verb_eq(s, "up") {
        doc.scroll_list(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_list(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_list(-(VISIBLE_ACCOUNTS as isize));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_list(VISIBLE_ACCOUNTS as isize);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.list_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.list_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, doc.list_scroll as i32, 1, 0, max_scroll as i32) {
        doc.list_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Accounts scroll {}/{}", doc.list_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn parse_category_arg(s: &str) -> Option<Category> {
    if verb_eq(s, "work") {
        Some(Category::Work)
    } else if verb_eq(s, "cloud") {
        Some(Category::Cloud)
    } else if verb_eq(s, "personal") {
        Some(Category::Personal)
    } else {
        None
    }
}

fn execute_command(
    doc: &mut VaultDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
    clock_mix: u64,
) -> (SemanticOutcome, Option<String>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }

    // Commands available in BOTH locked and unlocked states
    if verb_eq(verb, "passphrase") || verb_eq(verb, "pass") {
        if args.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        let val = parse_kv_arg(args, "pass")
            .or_else(|| parse_kv_arg(args, "value"))
            .unwrap_or(args);
        zeroize_string(&mut doc.passphrase_input);
        doc.passphrase_input.push_str(val);
        doc.focus = FocusField::Passphrase;
        doc.status = String::from("Master passphrase updated (masked)");
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "lock") {
        if !args.is_empty() {
            let val = parse_kv_arg(args, "pass")
                .or_else(|| parse_kv_arg(args, "passphrase"))
                .unwrap_or(args);
            zeroize_string(&mut doc.passphrase_input);
            doc.passphrase_input.push_str(val);
        }
        doc.lock_vault(clock_mix);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "unlock") {
        if !args.is_empty() {
            let val = parse_kv_arg(args, "pass")
                .or_else(|| parse_kv_arg(args, "passphrase"))
                .unwrap_or(args);
            zeroize_string(&mut doc.passphrase_input);
            doc.passphrase_input.push_str(val);
        }
        let _ = doc.unlock_vault();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "vault.load") {
        if !args.is_empty() {
            let val = parse_kv_arg(args, "pass").unwrap_or(args);
            zeroize_string(&mut doc.passphrase_input);
            doc.passphrase_input.push_str(val);
        }
        if let Err(e) = doc.load_vault_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes JSON", COMMANDS.len(), s.len());
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "status") {
        let log_tail = doc.sem_log.summary_text();
        if doc.locked {
            doc.status = format!(
                "LOCKED | secrets zeroized | log: {}",
                if log_tail.is_empty() { "idle" } else { log_tail.as_str() }
            );
        } else {
            let sel = doc
                .selected_account()
                .map(|a| a.issuer.as_str())
                .unwrap_or("none");
            doc.status = format!(
                "UNLOCKED | {} accts | sel={} | filter={} | epoch={} | log: {}",
                doc.accounts.len(),
                sel,
                doc.filter_cat.as_str(),
                doc.unix_secs,
                if log_tail.is_empty() { "idle" } else { log_tail.as_str() }
            );
        }
        return (SemanticOutcome::Ok, None);
    }

    // All remaining commands require unlocked vault
    if doc.locked {
        doc.status = String::from("Vault is locked — unlock first");
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "select") {
        let target = parse_kv_arg(args, "issuer")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args)
            .trim();
        if target.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        if let Ok(row) = target.parse::<usize>() {
            return if doc.select_visible_row(row) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::Unsupported, None)
            };
        }
        let low = target.to_ascii_lowercase();
        let found = doc
            .accounts
            .iter()
            .find(|a| a.issuer.to_ascii_lowercase().contains(&low) || a.account.to_ascii_lowercase().contains(&low))
            .map(|a| a.id);
        if let Some(id) = found {
            doc.selected_id = id;
            doc.hide_qr();
            doc.sync_form_from_selected();
            let iss = doc.selected_account().map(|a| a.issuer.clone()).unwrap_or_default();
            doc.status = format!("Selected {iss}");
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q").unwrap_or(args).trim();
        doc.set_search_query(q);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "search.clear") {
        doc.clear_search();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "filter") {
        let c = parse_kv_arg(args, "cat").unwrap_or(args).trim();
        let fc = if verb_eq(c, "all") {
            FilterCategory::All
        } else if verb_eq(c, "work") {
            FilterCategory::Work
        } else if verb_eq(c, "cloud") {
            FilterCategory::Cloud
        } else if verb_eq(c, "personal") {
            FilterCategory::Personal
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_filter_cat(fc);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "scroll") {
        return (handle_list_scroll(doc, args), None);
    }

    if verb_eq(verb, "copy") {
        let copied = doc.copy_selected_code();
        return (SemanticOutcome::Ok, copied);
    }

    if verb_eq(verb, "verify") {
        let code_tok = parse_kv_arg(args, "code").unwrap_or_else(|| parse_command_line(args).0);
        if code_tok.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        let win = parse_kv_arg(args, "window")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(1);
        return match doc.verify_selected_code(code_tok, win) {
            Ok(_) => (SemanticOutcome::Ok, None),
            Err(_) => (SemanticOutcome::Unsupported, None),
        };
    }

    if verb_eq(verb, "clock.live") {
        let t = args.trim();
        let next = if t.is_empty() || verb_eq(t, "toggle") {
            !doc.live_clock
        } else if verb_eq(t, "on") || t == "1" || verb_eq(t, "true") {
            true
        } else if verb_eq(t, "off") || t == "0" || verb_eq(t, "false") {
            false
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        if doc.live_clock != next {
            doc.toggle_live_clock();
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "clock.step") {
        let raw_s = parse_kv_arg(args, "secs").unwrap_or(args).trim();
        let clean = raw_s.strip_prefix('+').unwrap_or(raw_s).strip_suffix('s').unwrap_or(raw_s);
        let Ok(secs) = clean.parse::<u64>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if secs == 0 || secs > 86_400 {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.step_clock_secs(secs);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "hotp.next") {
        doc.increment_hotp_or_step();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "qr") {
        let t = args.trim();
        let next = if t.is_empty() || verb_eq(t, "toggle") {
            !doc.show_qr
        } else if verb_eq(t, "show") || verb_eq(t, "on") || t == "1" {
            true
        } else if verb_eq(t, "hide") || verb_eq(t, "off") || t == "0" {
            false
        } else {
            return (SemanticOutcome::Unsupported, None);
        };
        if doc.show_qr != next {
            doc.toggle_show_qr();
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "account.new") {
        doc.prepare_new_form();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "account.add") || verb_eq(verb, "add") {
        if let Some(iss) = parse_kv_arg(args, "issuer") {
            doc.form_issuer = String::from(iss);
        }
        if let Some(acc) = parse_kv_arg(args, "account") {
            doc.form_account = String::from(acc);
        }
        if let Some(sec) = parse_kv_arg(args, "secret").or_else(|| parse_kv_arg(args, "seed")) {
            zeroize_string(&mut doc.form_secret_input);
            doc.form_secret_input.push_str(sec);
        }
        if let Some(tp) = parse_kv_arg(args, "type") {
            if verb_eq(tp, "hotp") {
                doc.form_type = OtpType::Hotp;
            } else if verb_eq(tp, "totp") {
                doc.form_type = OtpType::Totp;
            } else {
                zeroize_string(&mut doc.form_secret_input);
                return (SemanticOutcome::Unsupported, None);
            }
        }
        if let Some(al) = parse_kv_arg(args, "algo") {
            if let Some(parsed) = HashAlgo::parse(al) {
                doc.form_algo = parsed;
            } else {
                zeroize_string(&mut doc.form_secret_input);
                return (SemanticOutcome::Unsupported, None);
            }
        }
        if let Some(d) = parse_kv_arg(args, "digits") {
            match d {
                "6" => doc.form_digits = 6,
                "8" => doc.form_digits = 8,
                _ => {
                    zeroize_string(&mut doc.form_secret_input);
                    return (SemanticOutcome::Unsupported, None);
                }
            }
        }
        if let Some(p) = parse_kv_arg(args, "period") {
            match p {
                "30" => doc.form_period = 30,
                "60" => doc.form_period = 60,
                _ => {
                    zeroize_string(&mut doc.form_secret_input);
                    return (SemanticOutcome::Unsupported, None);
                }
            }
        }
        if let Some(cat) = parse_kv_arg(args, "cat") {
            if let Some(c) = parse_category_arg(cat) {
                doc.form_category = c;
            } else {
                zeroize_string(&mut doc.form_secret_input);
                return (SemanticOutcome::Unsupported, None);
            }
        }
        let res = doc.add_account_from_form(clock_mix);
        zeroize_string(&mut doc.form_secret_input);
        return match res {
            Ok(()) => (SemanticOutcome::Ok, None),
            Err(_) => (SemanticOutcome::Unsupported, None),
        };
    }

    if verb_eq(verb, "account.update") || verb_eq(verb, "update") {
        if let Some(iss) = parse_kv_arg(args, "issuer") {
            doc.form_issuer = String::from(iss);
        }
        if let Some(acc) = parse_kv_arg(args, "account") {
            doc.form_account = String::from(acc);
        }
        if let Some(sec) = parse_kv_arg(args, "secret").or_else(|| parse_kv_arg(args, "seed")) {
            zeroize_string(&mut doc.form_secret_input);
            doc.form_secret_input.push_str(sec);
        }
        if let Some(cat) = parse_kv_arg(args, "cat") {
            if let Some(c) = parse_category_arg(cat) {
                doc.form_category = c;
            } else {
                zeroize_string(&mut doc.form_secret_input);
                return (SemanticOutcome::Unsupported, None);
            }
        }
        let res = doc.update_selected_from_form();
        zeroize_string(&mut doc.form_secret_input);
        return match res {
            Ok(()) => (SemanticOutcome::Ok, None),
            Err(_) => (SemanticOutcome::Unsupported, None),
        };
    }

    if verb_eq(verb, "account.dup") {
        doc.duplicate_selected();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "account.del") {
        doc.delete_selected();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "seed.gen") {
        doc.generate_fresh_seed(clock_mix);
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "import") {
        let uri = parse_kv_arg(args, "uri").unwrap_or(args).trim();
        if !uri.is_empty() {
            zeroize_string(&mut doc.form_secret_input);
            doc.form_secret_input.push_str(uri);
        }
        let res = doc.import_otpauth_from_secret_field();
        zeroize_string(&mut doc.form_secret_input);
        return match res {
            Ok(()) => (SemanticOutcome::Ok, None),
            Err(_) => (SemanticOutcome::Unsupported, None),
        };
    }

    if verb_eq(verb, "vault.save") {
        if !args.is_empty() {
            let val = parse_kv_arg(args, "pass").unwrap_or(args);
            zeroize_string(&mut doc.passphrase_input);
            doc.passphrase_input.push_str(val);
        }
        if let Err(e) = doc.save_vault_to_fs(fs, clock_mix) {
            doc.status = format!("Save failed: {e}");
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "export.redacted") {
        if let Err(e) = doc.export_redacted_inventory_to_fs(fs) {
            doc.status = format!("Export failed: {e}");
        }
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return (SemanticOutcome::Ok, None);
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        return (SemanticOutcome::Ok, None);
    }

    if is_sensitive_totp_payload(raw) {
        doc.status = String::from("Unknown command ([REDACTED])");
    } else {
        doc.status = format!("Unknown command '{verb}' (try 'help')");
    }
    (SemanticOutcome::Unsupported, None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` across all 8 `SemanticAction` variants.
/// Returns `(SemanticOutcome, Option<String>)` where the optional String is a newly copied OTP code
/// for the caller to push onto the GUI clipboard if running on FreeModOS.
pub fn handle_semantic_act(
    doc: &mut VaultDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
    clock_mix: u64,
) -> (SemanticOutcome, Option<String>) {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    // Always-available nodes (both locked & unlocked)
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                return execute_command(doc, fs, cmd, clock_mix);
            }
            SemanticAction::Invoke => return execute_command(doc, fs, "status", clock_mix),
            SemanticAction::Focus => return (SemanticOutcome::Ok, None),
            SemanticAction::Scroll(dir) => return (handle_list_scroll(doc, dir), None),
            SemanticAction::Adjust(arg) => {
                if doc.locked {
                    return (SemanticOutcome::Unsupported, None);
                }
                let clean = arg.trim().strip_suffix('s').unwrap_or(arg.trim());
                if let Some(secs) = parse_adjust_delta(clean, 0, 10, 1, 3600) {
                    doc.step_clock_secs(secs as u64);
                    return (SemanticOutcome::Ok, None);
                }
                return (SemanticOutcome::Unsupported, None);
            }
            _ => return (SemanticOutcome::Unsupported, None),
        },
        NID_PASS_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Passphrase;
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::SetValue(v) => {
                zeroize_string(&mut doc.passphrase_input);
                doc.passphrase_input.push_str(v);
                doc.focus = FocusField::Passphrase;
                doc.status = String::from("Master passphrase updated (masked)");
                return (SemanticOutcome::Ok, None);
            }
            _ => return (SemanticOutcome::Unsupported, None),
        },
        NID_LOCK_UNLOCK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.locked {
                    let _ = doc.unlock_vault();
                } else {
                    doc.lock_vault(clock_mix);
                }
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::Focus => return (SemanticOutcome::Ok, None),
            _ => return (SemanticOutcome::Unsupported, None),
        },
        NID_LOAD_VAULT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.load_vault_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::Focus => return (SemanticOutcome::Ok, None),
            _ => return (SemanticOutcome::Unsupported, None),
        },
        NID_UNLOCK_MAIN if doc.locked => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let _ = doc.unlock_vault();
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::Focus => return (SemanticOutcome::Ok, None),
            _ => return (SemanticOutcome::Unsupported, None),
        },
        NID_LOCKED_PANEL if doc.locked => return (SemanticOutcome::Unsupported, None),
        NID_STATUS => return (SemanticOutcome::Unsupported, None),
        _ => {}
    }

    if doc.locked {
        return (SemanticOutcome::NotFound, None);
    }

    if matches!(action, SemanticAction::Focus) {
        return match node_id {
            NID_SEARCH_INPUT => {
                doc.focus = FocusField::Search;
                (SemanticOutcome::Ok, None)
            }
            NID_EDIT_ISSUER => {
                doc.focus = FocusField::Issuer;
                (SemanticOutcome::Ok, None)
            }
            NID_EDIT_ACCOUNT => {
                doc.focus = FocusField::Account;
                (SemanticOutcome::Ok, None)
            }
            NID_EDIT_SECRET => {
                doc.focus = FocusField::Secret;
                (SemanticOutcome::Ok, None)
            }
            NID_SAVE_VAULT
            | NID_EXPORT_JSON
            | NID_UNDO
            | NID_REDO
            | NID_LIVE_CLOCK
            | NID_STEP_10S
            | NID_STEP_30S
            | NID_ACCOUNT_LIST
            | NID_CLEAR_SEARCH
            | NID_CAT_ALL..=NID_DEL_ACCOUNT
            | NID_COPY_CODE..=NID_SHOW_QR
            | NID_GEN_SEED..=NID_CLEAR_FORM => {
                doc.focus = FocusField::None;
                (SemanticOutcome::Ok, None)
            }
            NID_ACTIVE_CODE_PANEL | NID_QR_PANEL => (SemanticOutcome::Unsupported, None),
            _ => (SemanticOutcome::NotFound, None),
        };
    }

    match node_id {
        NID_SAVE_VAULT if is_click => {
            if let Err(e) = doc.save_vault_to_fs(fs, clock_mix) {
                doc.status = format!("Save failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_EXPORT_JSON if is_click => {
            if let Err(e) = doc.export_redacted_inventory_to_fs(fs) {
                doc.status = format!("Export failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, None)
        }
        NID_LIVE_CLOCK if is_toggle => {
            doc.toggle_live_clock();
            (SemanticOutcome::Ok, None)
        }
        NID_STEP_10S => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.step_clock_secs(10);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => {
                let clean = arg.trim().strip_suffix('s').unwrap_or(arg.trim());
                if let Some(secs) = parse_adjust_delta(clean, 0, 10, 1, 3600) {
                    doc.step_clock_secs(secs as u64);
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_STEP_30S => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.step_clock_secs(30);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => {
                let clean = arg.trim().strip_suffix('s').unwrap_or(arg.trim());
                if let Some(secs) = parse_adjust_delta(clean, 0, 30, 1, 3600) {
                    doc.step_clock_secs(secs as u64);
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_SEARCH_INPUT => match action {
            SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Search;
                doc.set_search_query(v);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_CLEAR_SEARCH if is_click => {
            doc.clear_search();
            (SemanticOutcome::Ok, None)
        }
        NID_CAT_ALL if is_click => {
            doc.set_filter_cat(FilterCategory::All);
            (SemanticOutcome::Ok, None)
        }
        NID_CAT_WORK if is_click => {
            doc.set_filter_cat(FilterCategory::Work);
            (SemanticOutcome::Ok, None)
        }
        NID_CAT_CLOUD if is_click => {
            doc.set_filter_cat(FilterCategory::Cloud);
            (SemanticOutcome::Ok, None)
        }
        NID_CAT_PERSONAL if is_click => {
            doc.set_filter_cat(FilterCategory::Personal);
            (SemanticOutcome::Ok, None)
        }
        NID_ACCOUNT_LIST => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                (handle_list_scroll(doc, dir), None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (NID_ACCOUNT_BASE..NID_ACCOUNT_BASE + VISIBLE_ACCOUNTS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let row = (id - NID_ACCOUNT_BASE) as usize;
                    if doc.select_visible_row(row) {
                        (SemanticOutcome::Ok, None)
                    } else {
                        (SemanticOutcome::NotFound, None)
                    }
                }
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    (handle_list_scroll(doc, dir), None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        NID_LIST_PREV if is_click => {
            doc.scroll_list(-1);
            (SemanticOutcome::Ok, None)
        }
        NID_LIST_NEXT if is_click => {
            doc.scroll_list(1);
            (SemanticOutcome::Ok, None)
        }
        NID_NEW_FORM | NID_CLEAR_FORM if is_click => {
            doc.prepare_new_form();
            (SemanticOutcome::Ok, None)
        }
        NID_DUP_ACCOUNT if is_click => {
            doc.duplicate_selected();
            (SemanticOutcome::Ok, None)
        }
        NID_DEL_ACCOUNT if is_click => {
            doc.delete_selected();
            (SemanticOutcome::Ok, None)
        }
        NID_COPY_CODE if is_click => {
            let copied = doc.copy_selected_code();
            (SemanticOutcome::Ok, copied)
        }
        NID_COUNTER_OR_NEXT if is_click => {
            doc.increment_hotp_or_step();
            (SemanticOutcome::Ok, None)
        }
        NID_SHOW_QR if is_toggle => {
            doc.toggle_show_qr();
            (SemanticOutcome::Ok, None)
        }
        NID_EDIT_ISSUER => match action {
            SemanticAction::Invoke => {
                doc.focus = FocusField::Issuer;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Issuer;
                doc.form_issuer = String::from(v);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_EDIT_ACCOUNT => match action {
            SemanticAction::Invoke => {
                doc.focus = FocusField::Account;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Account;
                doc.form_account = String::from(v);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_EDIT_SECRET => match action {
            SemanticAction::Invoke => {
                doc.focus = FocusField::Secret;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                zeroize_string(&mut doc.form_secret_input);
                doc.form_secret_input.push_str(v);
                doc.focus = FocusField::Secret;
                doc.status = String::from("Secret seed / URI buffer updated (masked)");
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_GEN_SEED if is_click => {
            doc.generate_fresh_seed(clock_mix);
            (SemanticOutcome::Ok, None)
        }
        NID_IMPORT_URI if is_click => {
            let _ = doc.import_otpauth_from_secret_field();
            (SemanticOutcome::Ok, None)
        }
        NID_TYPE_TOTP if is_click => {
            doc.form_type = OtpType::Totp;
            (SemanticOutcome::Ok, None)
        }
        NID_TYPE_HOTP if is_click => {
            doc.form_type = OtpType::Hotp;
            (SemanticOutcome::Ok, None)
        }
        NID_ALGO_SHA1 if is_click => {
            doc.form_algo = HashAlgo::Sha1;
            (SemanticOutcome::Ok, None)
        }
        NID_ALGO_SHA256 if is_click => {
            doc.form_algo = HashAlgo::Sha256;
            (SemanticOutcome::Ok, None)
        }
        NID_DIGITS_6 if is_click => {
            doc.form_digits = 6;
            (SemanticOutcome::Ok, None)
        }
        NID_DIGITS_8 if is_click => {
            doc.form_digits = 8;
            (SemanticOutcome::Ok, None)
        }
        NID_PERIOD_30 if is_click => {
            doc.form_period = 30;
            (SemanticOutcome::Ok, None)
        }
        NID_PERIOD_60 if is_click => {
            doc.form_period = 60;
            (SemanticOutcome::Ok, None)
        }
        NID_FORM_CAT_WORK if is_click => {
            doc.form_category = Category::Work;
            (SemanticOutcome::Ok, None)
        }
        NID_FORM_CAT_CLOUD if is_click => {
            doc.form_category = Category::Cloud;
            (SemanticOutcome::Ok, None)
        }
        NID_FORM_CAT_PERSONAL if is_click => {
            doc.form_category = Category::Personal;
            (SemanticOutcome::Ok, None)
        }
        NID_ADD_ACCOUNT if is_click => {
            let _ = doc.add_account_from_form(clock_mix);
            (SemanticOutcome::Ok, None)
        }
        NID_UPDATE_ACCOUNT if is_click => {
            let _ = doc.update_selected_from_form();
            (SemanticOutcome::Ok, None)
        }
        NID_SAVE_VAULT
        | NID_EXPORT_JSON
        | NID_UNDO
        | NID_REDO
        | NID_LIVE_CLOCK
        | NID_CLEAR_SEARCH
        | NID_CAT_ALL..=NID_CAT_PERSONAL
        | NID_LIST_PREV..=NID_DEL_ACCOUNT
        | NID_ACTIVE_CODE_PANEL..=NID_QR_PANEL
        | NID_GEN_SEED..=NID_CLEAR_FORM => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}

/// Host-testable logged semantic dispatch wrapper mirroring the bare-metal event loop:
/// uses `build_semantic_tree_for_dispatch` so ALL secret inputs and secret-bearing commands
/// are unconditionally redacted in `doc.sem_log`.
#[cfg(test)]
pub fn dispatch_logged(
    doc: &mut VaultDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    act_id: u32,
    action: Option<SemanticAction<'_>>,
    ts_ms: u64,
    clock_mix: u64,
) -> (SemanticOutcome, Option<String>) {
    doc.set_clock_ms(ts_ms);
    let raw_arg = match action {
        Some(SemanticAction::SetValue(s))
        | Some(SemanticAction::Command(s))
        | Some(SemanticAction::Scroll(s))
        | Some(SemanticAction::Adjust(s)) => s,
        _ => "",
    };
    let snap = build_semantic_tree_for_dispatch(doc, node_id, raw_arg);
    let mut log_for_dispatch =
        core::mem::replace(&mut doc.sem_log, SemanticLogger::new("totpguard"));
    let mut copied_out: Option<String> = None;
    let outcome = dispatch_action_logged(
        node_id,
        act_id,
        action,
        &mut log_for_dispatch,
        ts_ms,
        Some(&snap),
        |nid, act| {
            let (out, copied) = handle_semantic_act(doc, fs, nid, act, clock_mix);
            if copied.is_some() {
                copied_out = copied;
            }
            out
        },
    );
    let inner = core::mem::replace(&mut doc.sem_log, log_for_dispatch);
    for e in inner.entries() {
        doc.sem_log.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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
    (outcome, copied_out)
}
