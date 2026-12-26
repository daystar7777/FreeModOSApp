//! TotpGuard — OS-Native Semantic UI (`app-semantic`) tree builder & `OP_SEMANTIC_ACT` router.
//!
//! ZERO-LEAK INVARIANTS:
//! - `NID_PASS_INPUT` and `NID_EDIT_SECRET` ALWAYS use `tree.password(...)` (`Role::Password`
//!   + `ST_SECRET`, empty semantic value).
//! - NEVER publish raw Base32 seeds, raw `otpauth://` URIs, or master passphrases in any
//!   semantic label or value.
//! - When `doc.locked == true`, omit all account list items, hide all OTP codes and QR status,
//!   and expose only locked-vault unlock controls.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::crypto::zeroize_string;
use crate::layout;
use crate::model::{FilterCategory, FocusField, VaultDoc};
use crate::otp::{Category, HashAlgo, OtpType};

// Stable unique non-zero semantic node IDs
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

pub const NID_SEARCH_INPUT: u32 = 24;
pub const NID_CLEAR_SEARCH: u32 = 25;
pub const NID_CAT_ALL: u32 = 26;
pub const NID_CAT_WORK: u32 = 27;
pub const NID_CAT_CLOUD: u32 = 28;
pub const NID_CAT_PERSONAL: u32 = 29;
pub const NID_ACCOUNT_BASE: u32 = 30; // 30..=35 (up to 6 visible rows)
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

/// Build the bounded (`<= 96` nodes) OS-Native Semantic Tree for `TotpGuard`.
pub fn build_semantic_tree(doc: &VaultDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
    tree.button(NID_SAVE_VAULT, layout::save_vault_rect(), "Save Encrypted Vault (.totp.enc)", true, false);
    tree.button(NID_LOAD_VAULT, layout::load_vault_rect(), "Load Encrypted Vault (.totp.enc)", true, false);
    tree.button(NID_EXPORT_JSON, layout::export_json_rect(), "Export Redacted Inventory JSON", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.checkbox(
        NID_LIVE_CLOCK,
        layout::live_clock_rect(),
        "Live 1Hz TOTP Clock (Space)",
        doc.live_clock,
        true,
    );
    tree.button(NID_STEP_10S, layout::step_10s_rect(), "Step Clock +10s", true, false);
    tree.button(NID_STEP_30S, layout::step_30s_rect(), "Step Clock +30s", true, false);
    tree.password(
        NID_PASS_INPUT,
        layout::pass_input_rect(),
        "Vault Master Passphrase",
        doc.focus == FocusField::Passphrase,
    );
    tree.button(NID_LOCK_UNLOCK, layout::lock_unlock_rect(), "Lock Vault (Ctrl+L)", true, false);

    // 2. Left Column — Search, Category Filters, Visible Accounts, List Actions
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
    for (row, &idx) in vis.iter().enumerate() {
        let acc = &doc.accounts[idx];
        let code = acc.formatted_code(doc.unix_secs);
        let tail = match acc.otp_type {
            OtpType::Totp => format!("{}s", acc.remaining_secs(doc.unix_secs)),
            OtpType::Hotp => format!("#{}", acc.counter),
        };
        let val = format!("{} | {} | {}", code, acc.otp_type.badge(), tail);
        tree.list_item(
            NID_ACCOUNT_BASE + row as u32,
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
        doc.list_scroll + crate::model::VISIBLE_ACCOUNTS < filtered_total,
        false,
    );
    tree.button(NID_NEW_FORM, layout::new_form_rect(), "New Account Form", true, false);
    tree.button(
        NID_DUP_ACCOUNT,
        layout::dup_account_rect(),
        "Duplicate Selected Account",
        doc.selected_account().is_some(),
        false,
    );
    tree.button(
        NID_DEL_ACCOUNT,
        layout::del_account_rect(),
        "Delete Selected Account",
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
        "Copy Current 2FA Code (Ctrl+C)",
        doc.selected_account().is_some(),
        false,
    );
    let step_lbl = if is_hotp {
        "Increment HOTP Counter (+1)"
    } else {
        "Preview Next TOTP Window (+30s)"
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
        "Show QR Provisioning Matrix",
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
        "Account Email or Username",
        &doc.form_account,
        doc.focus == FocusField::Account,
    );
    // STRICT ZERO-LEAK: Role::Password + ST_SECRET, empty semantic value!
    tree.password(
        NID_EDIT_SECRET,
        layout::edit_secret_rect(),
        "Base32 Secret Seed or otpauth:// URI",
        doc.focus == FocusField::Secret,
    );
    tree.button(NID_GEN_SEED, layout::gen_seed_rect(), "Generate 160-bit Base32 Seed", true, false);
    tree.button(NID_IMPORT_URI, layout::import_uri_rect(), "Import otpauth:// URI", true, false);

    tree.button(NID_TYPE_TOTP, layout::type_totp_rect(), "OTP Type: TOTP", true, doc.form_type == OtpType::Totp);
    tree.button(NID_TYPE_HOTP, layout::type_hotp_rect(), "OTP Type: HOTP", true, doc.form_type == OtpType::Hotp);
    tree.button(NID_ALGO_SHA1, layout::algo_sha1_rect(), "Hash: SHA-1", true, doc.form_algo == HashAlgo::Sha1);
    tree.button(NID_ALGO_SHA256, layout::algo_sha256_rect(), "Hash: SHA-256", true, doc.form_algo == HashAlgo::Sha256);
    tree.button(NID_DIGITS_6, layout::digits_6_rect(), "Code Length: 6 Digits", true, doc.form_digits == 6);
    tree.button(NID_DIGITS_8, layout::digits_8_rect(), "Code Length: 8 Digits", true, doc.form_digits == 8);
    tree.button(NID_PERIOD_30, layout::period_30_rect(), "Period: 30 Seconds", true, doc.form_period == 30);
    tree.button(NID_PERIOD_60, layout::period_60_rect(), "Period: 60 Seconds", true, doc.form_period == 60);

    tree.button(
        NID_FORM_CAT_WORK,
        layout::form_cat_work_rect(),
        "Form Category: Work",
        true,
        doc.form_category == Category::Work,
    );
    tree.button(
        NID_FORM_CAT_CLOUD,
        layout::form_cat_cloud_rect(),
        "Form Category: Cloud",
        true,
        doc.form_category == Category::Cloud,
    );
    tree.button(
        NID_FORM_CAT_PERSONAL,
        layout::form_cat_personal_rect(),
        "Form Category: Personal",
        true,
        doc.form_category == Category::Personal,
    );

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

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `VaultDoc` and `FsBackend`.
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
        NID_LOCK_UNLOCK if is_click => {
            if doc.locked {
                let _ = doc.unlock_vault();
            } else {
                doc.lock_vault(clock_mix);
            }
            return (SemanticOutcome::Ok, None);
        }
        NID_LOAD_VAULT if is_click => {
            if let Err(e) = doc.load_vault_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            return (SemanticOutcome::Ok, None);
        }
        NID_UNLOCK_MAIN if is_click && doc.locked => {
            let _ = doc.unlock_vault();
            return (SemanticOutcome::Ok, None);
        }
        _ => {}
    }

    if doc.locked {
        return (SemanticOutcome::NotFound, None);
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
        NID_STEP_10S if is_click => {
            doc.step_clock_secs(10);
            (SemanticOutcome::Ok, None)
        }
        NID_STEP_30S if is_click => {
            doc.step_clock_secs(30);
            (SemanticOutcome::Ok, None)
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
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
        id if (NID_ACCOUNT_BASE..NID_ACCOUNT_BASE + crate::model::VISIBLE_ACCOUNTS as u32)
            .contains(&id)
            && is_click =>
        {
            let row = (id - NID_ACCOUNT_BASE) as usize;
            if doc.select_visible_row(row) {
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::NotFound, None)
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
            SemanticAction::Focus | SemanticAction::Invoke => {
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
            SemanticAction::Focus | SemanticAction::Invoke => {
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
            SemanticAction::Focus | SemanticAction::Invoke => {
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
        _ => (SemanticOutcome::NotFound, None),
    }
}
