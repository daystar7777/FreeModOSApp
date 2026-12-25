#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! OS-native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for KeyVault.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER emit ANY plaintext password, secret, generated password, or master passphrase
//!   in any `SemanticNode.label` or `SemanticNode.value`!
//! - Every password display & input node MUST use `tree.password(...)` (`Role::Password`
//!   + `ST_SECRET`, value ALWAYS empty `""`), even if the user visually toggles Reveal on screen!

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::crypto::Strength;
use crate::engine::{ActiveView, Category, FocusField, GenCharset, VaultState};
use crate::layout::{self, VISIBLE_ROWS};

// 10..19: Sidebar navigation tabs & actions
pub const NODE_TAB_ALL: u32 = 10;
pub const NODE_TAB_LOGINS: u32 = 11;
pub const NODE_TAB_DEVELOPER: u32 = 12;
pub const NODE_TAB_NETWORK: u32 = 13;
pub const NODE_TAB_NOTES: u32 = 14;
pub const NODE_TAB_GENERATOR: u32 = 15;
pub const NODE_BTN_LOCK: u32 = 16;

// 20..39: Search & Credential List
pub const NODE_INPUT_SEARCH: u32 = 20;
pub const NODE_BTN_SEARCH_CLEAR: u32 = 21;
pub const NODE_LIST_ENTRIES: u32 = 22;
pub const NODE_ROW_BASE: u32 = 30; // 30..=36

// 40..59: Inspector controls & fields
pub const NODE_BTN_NEW_ENTRY: u32 = 40;
pub const NODE_BTN_SAVE_VAULT: u32 = 41;
pub const NODE_BTN_DELETE_ENTRY: u32 = 42;
pub const NODE_BTN_ENTRY_CATEGORY: u32 = 43;
pub const NODE_INPUT_TITLE: u32 = 44;
pub const NODE_INPUT_USERNAME: u32 = 45;
pub const NODE_BTN_COPY_USER: u32 = 46;
pub const NODE_INPUT_PASSWORD: u32 = 47; // Role::Password + ST_SECRET, ALWAYS value=""
pub const NODE_BTN_REVEAL: u32 = 48;
pub const NODE_BTN_COPY_PASS: u32 = 49;
pub const NODE_INPUT_URL: u32 = 50;
pub const NODE_INPUT_NOTES: u32 = 51;
pub const NODE_BTN_FILL_STRONG: u32 = 52;
pub const NODE_LABEL_PASS_STRENGTH: u32 = 53;

// 60..79: Password Generator view controls
pub const NODE_GEN_HEADING: u32 = 60;
pub const NODE_GEN_PREVIEW: u32 = 61; // Role::Password + ST_SECRET, ALWAYS value=""
pub const NODE_GEN_BTN_MASK: u32 = 62;
pub const NODE_GEN_STRENGTH: u32 = 63;
pub const NODE_GEN_LEN_DEC: u32 = 64;
pub const NODE_GEN_LEN_VAL: u32 = 65;
pub const NODE_GEN_LEN_INC: u32 = 66;
pub const NODE_GEN_CHK_UPPER: u32 = 67;
pub const NODE_GEN_CHK_LOWER: u32 = 68;
pub const NODE_GEN_CHK_DIGITS: u32 = 69;
pub const NODE_GEN_CHK_SYMBOLS: u32 = 70;
pub const NODE_GEN_REGENERATE: u32 = 71;
pub const NODE_GEN_COPY: u32 = 72;
pub const NODE_GEN_USE_ENTRY: u32 = 73;

// 80..89: Lock Screen controls
pub const NODE_LOCK_HEADING: u32 = 80;
pub const NODE_LOCK_SUBTITLE: u32 = 81;
pub const NODE_LOCK_PASSPHRASE: u32 = 82; // Role::Password + ST_SECRET, ALWAYS value=""
pub const NODE_LOCK_UNLOCK: u32 = 83;
pub const NODE_LOCK_FEEDBACK: u32 = 84;

// 90..95: Status bar readouts
pub const NODE_STATUS_MSG: u32 = 90;
pub const NODE_STATUS_VAULT: u32 = 91;

/// Side effect returned by `handle_semantic_act` so bare-metal `main.rs` can execute
/// FreeModOS clipboard or encrypted disk persistence syscalls without coupling core tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    CopyToClipboard(String),
    SaveVaultToDisk,
}

pub const fn category_node_id(cat: Category) -> u32 {
    match cat {
        Category::All => NODE_TAB_ALL,
        Category::Logins => NODE_TAB_LOGINS,
        Category::Developer => NODE_TAB_DEVELOPER,
        Category::Network => NODE_TAB_NETWORK,
        Category::Notes => NODE_TAB_NOTES,
    }
}

const fn node_id_to_category(id: u32) -> Option<Category> {
    match id {
        NODE_TAB_ALL => Some(Category::All),
        NODE_TAB_LOGINS => Some(Category::Logins),
        NODE_TAB_DEVELOPER => Some(Category::Developer),
        NODE_TAB_NETWORK => Some(Category::Network),
        NODE_TAB_NOTES => Some(Category::Notes),
        _ => None,
    }
}

pub fn build_semantic_tree(state: &VaultState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    if state.locked {
        tree.heading(NODE_LOCK_HEADING, layout::LOCK_HEADING, "Vault Locked");
        tree.label(
            NODE_LOCK_SUBTITLE,
            layout::LOCK_SUBTITLE,
            "Enter master passphrase to decrypt KVLT0001 vault",
        );
        // SECURITY: Password node with ST_SECRET and empty value ALWAYS.
        tree.password(
            NODE_LOCK_PASSPHRASE,
            layout::LOCK_INPUT_PASS,
            "Master Passphrase",
            state.focus == FocusField::UnlockPassphrase,
        );
        tree.button(
            NODE_LOCK_UNLOCK,
            layout::LOCK_BTN_UNLOCK,
            "Unlock Vault",
            true,
            false,
        );
        let feedback = state
            .unlock_error
            .as_deref()
            .unwrap_or("PBKDF2-HMAC-SHA256 · ChaCha20 · Encrypt-then-MAC");
        tree.label(NODE_LOCK_FEEDBACK, layout::LOCK_INFO, feedback);

        push_status_nodes(&mut tree, state);
        return tree;
    }

    // 1. Sidebar categories + Generator tab + Lock Vault button
    for cat in Category::ALL {
        let count = state.count_for_category(cat);
        let label = format!("{} ({count})", cat.label());
        tree.tab(
            category_node_id(cat),
            layout::category_tab_rect(cat),
            &label,
            state.view == ActiveView::Vault && state.category == cat,
            false,
        );
    }
    tree.tab(
        NODE_TAB_GENERATOR,
        layout::SIDEBAR_GEN_TAB,
        "Generator",
        state.view == ActiveView::Generator,
        false,
    );
    tree.button(
        NODE_BTN_LOCK,
        layout::SIDEBAR_LOCK_BTN,
        "Lock Vault",
        true,
        false,
    );

    match state.view {
        ActiveView::Vault => {
            // 2. Search box + visible credential rows (Title + Username ONLY — NEVER password!)
            tree.textbox(
                NODE_INPUT_SEARCH,
                layout::SEARCH_BOX,
                "Search credentials",
                &state.search_query,
                state.focus == FocusField::Search,
            );
            if !state.search_query.is_empty() {
                tree.button(
                    NODE_BTN_SEARCH_CLEAR,
                    layout::SEARCH_CLEAR_BTN,
                    "Clear Search",
                    true,
                    false,
                );
            }

            let filtered = state.filtered_ids();
            let list_val = format!("{} of {} entries", filtered.len(), state.entries.len());
            tree.list(NODE_LIST_ENTRIES, layout::LIST_PANEL, "Credentials", &list_val);

            let visible = filtered
                .len()
                .saturating_sub(state.list_scroll)
                .min(VISIBLE_ROWS);
            for slot in 0..visible {
                let id = filtered[state.list_scroll + slot];
                if let Some(entry) = state.entry_by_id(id) {
                    let title = if entry.title.is_empty() {
                        "(Untitled)"
                    } else {
                        &entry.title
                    };
                    tree.list_item(
                        NODE_ROW_BASE + slot as u32,
                        layout::list_row_rect(slot),
                        title,
                        &entry.username,
                        state.selected_id == Some(id),
                    );
                }
            }

            // 3. Inspector top actions
            tree.button(
                NODE_BTN_NEW_ENTRY,
                layout::BTN_NEW_ENTRY,
                "New Entry",
                true,
                false,
            );
            tree.button(
                NODE_BTN_SAVE_VAULT,
                layout::BTN_SAVE_VAULT,
                "Save Vault",
                true,
                state.dirty,
            );
            tree.button(
                NODE_BTN_DELETE_ENTRY,
                layout::BTN_DELETE_ENTRY,
                "Delete",
                state.selected_entry().is_some(),
                false,
            );

            // 4. Inspector detail fields
            if let Some(entry) = state.selected_entry() {
                let cat_label = format!("Category: {}", entry.category.label());
                tree.button(
                    NODE_BTN_ENTRY_CATEGORY,
                    layout::BTN_ENTRY_CATEGORY,
                    &cat_label,
                    true,
                    false,
                );
                tree.textbox(
                    NODE_INPUT_TITLE,
                    layout::INPUT_TITLE,
                    "Entry Title",
                    &entry.title,
                    state.focus == FocusField::Title,
                );
                tree.textbox(
                    NODE_INPUT_USERNAME,
                    layout::INPUT_USERNAME,
                    "Username",
                    &entry.username,
                    state.focus == FocusField::Username,
                );
                tree.button(
                    NODE_BTN_COPY_USER,
                    layout::BTN_COPY_USER,
                    "Copy User",
                    !entry.username.is_empty(),
                    false,
                );

                // SECURITY: Password node ALWAYS uses tree.password() -> Role::Password + ST_SECRET
                // and value MUST ALWAYS be empty "", even when visually revealed!
                tree.password(
                    NODE_INPUT_PASSWORD,
                    layout::INPUT_PASSWORD,
                    "Entry Password",
                    state.focus == FocusField::Password,
                );
                let (bits, strength) = entry.strength();
                let strength_val = format!("{bits} bits · {}", strength.label());
                tree.label_val(
                    NODE_LABEL_PASS_STRENGTH,
                    layout::STRENGTH_BADGE_RECT,
                    "Password Strength",
                    &strength_val,
                );

                tree.button(
                    NODE_BTN_REVEAL,
                    layout::BTN_REVEAL,
                    if state.reveal_password {
                        "Hide"
                    } else {
                        "Reveal"
                    },
                    true,
                    state.reveal_password,
                );
                tree.button(
                    NODE_BTN_COPY_PASS,
                    layout::BTN_COPY_PASS,
                    "Copy Pass",
                    !entry.password.is_empty(),
                    false,
                );

                tree.textbox(
                    NODE_INPUT_URL,
                    layout::INPUT_URL,
                    "Website URL",
                    &entry.url,
                    state.focus == FocusField::Url,
                );
                tree.textbox(
                    NODE_INPUT_NOTES,
                    layout::INPUT_NOTES,
                    "Notes",
                    &entry.notes,
                    state.focus == FocusField::Notes,
                );
                tree.button(
                    NODE_BTN_FILL_STRONG,
                    layout::BTN_FILL_STRONG,
                    "Fill Strong Pass",
                    true,
                    false,
                );
            }
        }
        ActiveView::Generator => {
            tree.heading(
                NODE_GEN_HEADING,
                layout::GEN_HEADER_RECT,
                "Password Generator",
            );
            // SECURITY: Generated password preview NEVER publishes plaintext value!
            tree.password(
                NODE_GEN_PREVIEW,
                layout::GEN_PREVIEW_BOX,
                "Generated Password",
                false,
            );
            tree.button(
                NODE_GEN_BTN_MASK,
                layout::GEN_BTN_MASK,
                if state.gen_masked { "Show" } else { "Mask" },
                true,
                state.gen_masked,
            );

            let bits = state.gen_cfg.entropy_bits();
            let strength = Strength::from_bits(bits);
            let strength_val = format!(
                "{} chars · {} bits · {}",
                state.gen_cfg.length,
                bits,
                strength.label()
            );
            tree.label_val(
                NODE_GEN_STRENGTH,
                layout::GEN_STRENGTH_LABEL,
                "Password Strength",
                &strength_val,
            );

            tree.button(
                NODE_GEN_LEN_DEC,
                layout::GEN_BTN_LEN_DEC,
                "Decrease Length",
                state.gen_cfg.length > crate::crypto::MIN_GEN_LEN,
                false,
            );
            let len_str = format!("{}", state.gen_cfg.length);
            tree.label_val(NODE_GEN_LEN_VAL, layout::GEN_LEN_READOUT, "Length", &len_str);
            tree.button(
                NODE_GEN_LEN_INC,
                layout::GEN_BTN_LEN_INC,
                "Increase Length",
                state.gen_cfg.length < crate::crypto::MAX_GEN_LEN,
                false,
            );

            tree.checkbox(
                NODE_GEN_CHK_UPPER,
                layout::GEN_CHK_UPPER,
                "Uppercase (A-Z)",
                state.gen_cfg.uppercase,
                true,
            );
            tree.checkbox(
                NODE_GEN_CHK_LOWER,
                layout::GEN_CHK_LOWER,
                "Lowercase (a-z)",
                state.gen_cfg.lowercase,
                true,
            );
            tree.checkbox(
                NODE_GEN_CHK_DIGITS,
                layout::GEN_CHK_DIGITS,
                "Digits (0-9)",
                state.gen_cfg.digits,
                true,
            );
            tree.checkbox(
                NODE_GEN_CHK_SYMBOLS,
                layout::GEN_CHK_SYMBOLS,
                "Symbols (!@#)",
                state.gen_cfg.symbols,
                true,
            );

            tree.button(
                NODE_GEN_REGENERATE,
                layout::GEN_BTN_REGENERATE,
                "Regenerate",
                true,
                false,
            );
            tree.button(NODE_GEN_COPY, layout::GEN_BTN_COPY, "Copy", true, false);
            tree.button(
                NODE_GEN_USE_ENTRY,
                layout::GEN_BTN_USE,
                "Use for Selected Entry",
                state.selected_entry().is_some(),
                false,
            );
        }
    }

    push_status_nodes(&mut tree, state);
    tree
}

fn push_status_nodes(tree: &mut SemanticTree, state: &VaultState) {
    tree.label_val(
        NODE_STATUS_MSG,
        layout::STATUS_LEFT_RECT,
        "Status",
        &state.status_msg,
    );
    let vault_badge = if state.locked {
        String::from("KVLT0001 · Locked · ChaCha20-HMAC")
    } else {
        let sync = if state.dirty {
            "Unsaved"
        } else if state.saved_to_disk {
            "Saved"
        } else {
            "Demo"
        };
        format!(
            "KVLT0001 · {} items · {sync}",
            state.entries.len()
        )
    };
    tree.label_val(
        NODE_STATUS_VAULT,
        layout::STATUS_RIGHT_RECT,
        "Vault",
        &vault_badge,
    );
}

pub fn handle_semantic_act(
    state: &mut VaultState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Locked state only exposes Lock Screen controls.
    if state.locked {
        return match node_id {
            NODE_LOCK_PASSPHRASE => match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::UnlockPassphrase;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::UnlockPassphrase;
                    state.set_unlock_input(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            NODE_LOCK_UNLOCK => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.unlock_vault(VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            _ => (SemanticOutcome::NotFound, SemanticEffect::None),
        };
    }

    // Sidebar navigation (available in both Vault and Generator views)
    if let Some(cat) = node_id_to_category(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_category(cat, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NODE_TAB_GENERATOR => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.open_generator();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_LOCK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if state.lock_vault() {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        // Vault view controls
        NODE_INPUT_SEARCH if state.view == ActiveView::Vault => match action {
            SemanticAction::Focus => {
                state.focus = FocusField::Search;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.focus = FocusField::Search;
                state.set_search_query(String::from(val), VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SEARCH_CLEAR
            if state.view == ActiveView::Vault && !state.search_query.is_empty() =>
        {
            match action {
                SemanticAction::Invoke => {
                    state.set_search_query(String::new(), VISIBLE_ROWS);
                    state.focus = FocusField::Search;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        id if state.view == ActiveView::Vault
            && (NODE_ROW_BASE..NODE_ROW_BASE + VISIBLE_ROWS as u32).contains(&id) =>
        {
            let slot = (id - NODE_ROW_BASE) as usize;
            let filtered = state.filtered_ids();
            let Some(&entry_id) = filtered.get(state.list_scroll + slot) else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_by_id(entry_id, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_NEW_ENTRY if state.view == ActiveView::Vault => match action {
            SemanticAction::Invoke => {
                state.create_new_entry(VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_SAVE_VAULT if state.view == ActiveView::Vault => match action {
            SemanticAction::Invoke => {
                // Perform real encryption immediately so host tests and bare-metal both exercise it
                if state.encrypt_vault_blob().is_ok() {
                    state.dirty = false;
                    state.saved_to_disk = true;
                    let n = state.entries.len();
                    state.set_status(
                        format!("Encrypted & saved {n} entries to vault.kvlt"),
                        crate::engine::StatusTone::Success,
                    );
                    (SemanticOutcome::Ok, SemanticEffect::SaveVaultToDisk)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_DELETE_ENTRY if state.view == ActiveView::Vault => match action {
            SemanticAction::Invoke => {
                if state.delete_selected(VISIBLE_ROWS) {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_BTN_ENTRY_CATEGORY
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke => {
                    state.cycle_selected_category(VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_TITLE
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::Title;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::Title;
                    state.set_selected_title(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_USERNAME
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::Username;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::Username;
                    state.set_selected_username(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_COPY_USER
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke => {
                    let eff = state
                        .copy_selected_username()
                        .map(SemanticEffect::CopyToClipboard)
                        .unwrap_or(SemanticEffect::None);
                    (SemanticOutcome::Ok, eff)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_PASSWORD
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::Password;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::Password;
                    state.set_selected_password(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_REVEAL
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_reveal();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_COPY_PASS
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke => {
                    let eff = state
                        .copy_selected_password()
                        .map(SemanticEffect::CopyToClipboard)
                        .unwrap_or(SemanticEffect::None);
                    (SemanticOutcome::Ok, eff)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_URL if state.view == ActiveView::Vault && state.selected_entry().is_some() => {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::Url;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::Url;
                    state.set_selected_url(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_INPUT_NOTES
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusField::Notes;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.focus = FocusField::Notes;
                    state.set_selected_notes(String::from(val));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        NODE_BTN_FILL_STRONG
            if state.view == ActiveView::Vault && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke => {
                    state.fill_strong_password_for_selected();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        // Generator view controls
        NODE_GEN_BTN_MASK if state.view == ActiveView::Generator => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.gen_toggle_mask();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_LEN_DEC if state.view == ActiveView::Generator => match action {
            SemanticAction::Invoke => {
                state.gen_adjust_length(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_LEN_INC if state.view == ActiveView::Generator => match action {
            SemanticAction::Invoke => {
                state.gen_adjust_length(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_CHK_UPPER if state.view == ActiveView::Generator => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.gen_toggle_charset(GenCharset::Upper);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_CHK_LOWER if state.view == ActiveView::Generator => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.gen_toggle_charset(GenCharset::Lower);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_CHK_DIGITS if state.view == ActiveView::Generator => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.gen_toggle_charset(GenCharset::Digits);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_CHK_SYMBOLS if state.view == ActiveView::Generator => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.gen_toggle_charset(GenCharset::Symbols);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_REGENERATE if state.view == ActiveView::Generator => match action {
            SemanticAction::Invoke => {
                state.gen_regenerate();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_COPY if state.view == ActiveView::Generator => match action {
            SemanticAction::Invoke => {
                let eff = state
                    .gen_copy_password()
                    .map(SemanticEffect::CopyToClipboard)
                    .unwrap_or(SemanticEffect::None);
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_GEN_USE_ENTRY
            if state.view == ActiveView::Generator && state.selected_entry().is_some() =>
        {
            match action {
                SemanticAction::Invoke => {
                    state.gen_apply_to_selected();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DEFAULT_DEMO_PASSPHRASE;
    use crate::layout::{WIN_H, WIN_W};
    use alloc::vec::Vec;
    use app_semantic::{Role, ST_CHECKED, ST_SECRET, ST_SELECTED};

    fn test_state() -> VaultState {
        let mut st = VaultState::new_demo([0x77u8; 32]);
        st.pbkdf2_iters = 200;
        st
    }

    /// Collect all sensitive secrets from `state` + known demo/custom passphrases and assert
    /// that NONE of them appear anywhere in ANY semantic node's label or value!
    fn assert_zero_secret_leaks(tree: &SemanticTree, secrets: &[String]) {
        for node in tree.nodes() {
            if node.role == Role::Password || (node.states & ST_SECRET) != 0 {
                assert!(
                    node.value.is_empty(),
                    "password/secret node {} ('{}') leaked value: {:?}",
                    node.id,
                    node.label,
                    node.value
                );
                assert_ne!(
                    node.states & ST_SECRET,
                    0,
                    "password node {} must carry ST_SECRET",
                    node.id
                );
            }
            for secret in secrets {
                if secret.is_empty() {
                    continue;
                }
                assert!(
                    !node.label.contains(secret.as_str()),
                    "SECURITY VIOLATION: secret leaked into label of node {}: '{}'",
                    node.id,
                    node.label
                );
                assert!(
                    !node.value.contains(secret.as_str()),
                    "SECURITY VIOLATION: secret leaked into value of node {}: '{}'",
                    node.id,
                    node.value
                );
                // Also verify no 6-char slice of any password appears in any node label/value.
                if secret.is_ascii() && secret.len() >= 6 {
                    let prefix = &secret[..6];
                    assert!(
                        !node.label.contains(prefix) && !node.value.contains(prefix),
                        "SECURITY VIOLATION: secret prefix leaked in node {} ('{}' / '{}')",
                        node.id,
                        node.label,
                        node.value
                    );
                }
            }
        }
    }

    fn collect_all_secrets(state: &VaultState, extra: &[&str]) -> Vec<String> {
        let mut secrets: Vec<String> = state.entries.iter().map(|e| e.password.clone()).collect();
        secrets.push(state.gen_password.clone());
        if !state.master_passphrase.is_empty() {
            secrets.push(state.master_passphrase.clone());
        }
        if !state.unlock_input.is_empty() {
            secrets.push(state.unlock_input.clone());
        }
        secrets.push(String::from(DEFAULT_DEMO_PASSPHRASE));
        for &s in extra {
            secrets.push(String::from(s));
        }
        secrets
    }

    #[test]
    fn semantic_tree_valid_across_all_views() {
        let mut st = test_state();

        // 1. Default Unlocked Vault view
        let tree_unlocked = build_semantic_tree(&st);
        tree_unlocked.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree_unlocked.len(), 29);

        // 2. Unlocked Vault view with Reveal toggled ON
        st.toggle_reveal();
        let tree_revealed = build_semantic_tree(&st);
        tree_revealed.assert_valid(WIN_W as i32, WIN_H as i32);

        // 3. Empty category view (Notes)
        st.select_category(Category::Notes, VISIBLE_ROWS);
        let tree_empty_cat = build_semantic_tree(&st);
        tree_empty_cat.assert_valid(WIN_W as i32, WIN_H as i32);

        // 4. Generator view (shown & masked)
        st.open_generator();
        let tree_gen = build_semantic_tree(&st);
        tree_gen.assert_valid(WIN_W as i32, WIN_H as i32);
        st.gen_toggle_mask();
        let tree_gen_masked = build_semantic_tree(&st);
        tree_gen_masked.assert_valid(WIN_W as i32, WIN_H as i32);

        // 5. Locked view (empty & with typed passphrase)
        st.lock_vault();
        let tree_locked = build_semantic_tree(&st);
        tree_locked.assert_valid(WIN_W as i32, WIN_H as i32);
        st.set_unlock_input(String::from("TopSecretMaster#99"));
        let tree_locked_typed = build_semantic_tree(&st);
        tree_locked_typed.assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn zero_secret_leaks_across_unlocked_revealed_generator_and_locked_views() {
        let mut st = test_state();
        let custom_pass = "Sup3rS3cret!VaultPass#2026";
        let custom_master = "MyPrivateMasterKey!77";
        st.set_selected_password(String::from(custom_pass));
        let mut all_secrets = collect_all_secrets(&st, &[custom_pass, custom_master]);

        // View 1: Unlocked (masked)
        let t1 = build_semantic_tree(&st);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        let pw_node = t1.find(NODE_INPUT_PASSWORD).unwrap();
        assert_eq!(pw_node.role, Role::Password);
        assert_ne!(pw_node.states & ST_SECRET, 0);
        assert_eq!(pw_node.value, "");
        assert_zero_secret_leaks(&t1, &all_secrets);

        // View 2: Unlocked with Reveal visually ON — semantic node MUST STILL redact!
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_REVEAL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(st.reveal_password);
        let t2 = build_semantic_tree(&st);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        let pw_node_rev = t2.find(NODE_INPUT_PASSWORD).unwrap();
        assert_eq!(pw_node_rev.role, Role::Password);
        assert_ne!(pw_node_rev.states & ST_SECRET, 0);
        assert_eq!(pw_node_rev.value, "");
        assert_zero_secret_leaks(&t2, &all_secrets);

        // After Copy Pass action, status message MUST NOT leak password either
        let (out, eff) = handle_semantic_act(&mut st, NODE_BTN_COPY_PASS, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::CopyToClipboard(String::from(custom_pass)));
        let t2_copy = build_semantic_tree(&st);
        assert_zero_secret_leaks(&t2_copy, &all_secrets);

        // View 3: Generator view (visually visible + regenerated + copied)
        let (out, _) = handle_semantic_act(&mut st, NODE_TAB_GENERATOR, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut st, NODE_GEN_REGENERATE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        all_secrets.push(st.gen_password.clone());
        let (out, _) = handle_semantic_act(&mut st, NODE_GEN_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let t3 = build_semantic_tree(&st);
        t3.assert_valid(WIN_W as i32, WIN_H as i32);
        let gen_node = t3.find(NODE_GEN_PREVIEW).unwrap();
        assert_eq!(gen_node.role, Role::Password);
        assert_ne!(gen_node.states & ST_SECRET, 0);
        assert_eq!(gen_node.value, "");
        assert_zero_secret_leaks(&t3, &all_secrets);

        // View 4: Locked view (before and after typing master passphrase via semantic SetValue)
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_LOCK, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(st.locked);
        let t4 = build_semantic_tree(&st);
        t4.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_zero_secret_leaks(&t4, &all_secrets);

        let (out, _) = handle_semantic_act(
            &mut st,
            NODE_LOCK_PASSPHRASE,
            SemanticAction::SetValue(custom_master),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let t4_typed = build_semantic_tree(&st);
        t4_typed.assert_valid(WIN_W as i32, WIN_H as i32);
        let lock_node = t4_typed.find(NODE_LOCK_PASSPHRASE).unwrap();
        assert_eq!(lock_node.role, Role::Password);
        assert_ne!(lock_node.states & ST_SECRET, 0);
        assert_eq!(lock_node.value, "");
        assert_zero_secret_leaks(&t4_typed, &all_secrets);
    }

    #[test]
    fn semantic_act_drives_search_selection_and_crud_end_to_end() {
        let mut st = test_state();

        // Filter via Search SetValue
        let (out, _) = handle_semantic_act(
            &mut st,
            NODE_INPUT_SEARCH,
            SemanticAction::SetValue("Router"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.filtered_ids().len(), 1);
        assert_eq!(st.selected_entry().unwrap().title, "Home Router");

        // Clear search via button
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.filtered_ids().len(), 4);

        // Select second visible row
        let (out, _) = handle_semantic_act(&mut st, NODE_ROW_BASE + 1, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.selected_entry().unwrap().title, "FreeModOS Store");

        // Copy username
        let (out, eff) = handle_semantic_act(&mut st, NODE_BTN_COPY_USER, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(
            eff,
            SemanticEffect::CopyToClipboard(String::from("publisher.demo@appstore.local"))
        );

        // Create new entry & update fields via semantic SetValue
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_NEW_ENTRY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.entries.len(), 5);
        handle_semantic_act(&mut st, NODE_INPUT_TITLE, SemanticAction::SetValue("VPN Gateway"));
        handle_semantic_act(&mut st, NODE_INPUT_USERNAME, SemanticAction::SetValue("vpn-user"));
        handle_semantic_act(
            &mut st,
            NODE_INPUT_PASSWORD,
            SemanticAction::SetValue("Vpn$ecret#4422"),
        );
        handle_semantic_act(&mut st, NODE_BTN_ENTRY_CATEGORY, SemanticAction::Invoke);

        let e = st.selected_entry().unwrap();
        assert_eq!(e.title, "VPN Gateway");
        assert_eq!(e.username, "vpn-user");
        assert_eq!(e.password, "Vpn$ecret#4422");

        // Save Vault via semantic Invoke
        let (out, eff) = handle_semantic_act(&mut st, NODE_BTN_SAVE_VAULT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::SaveVaultToDisk);
        assert!(!st.dirty);
        assert!(st.saved_to_disk);

        // Delete newly created entry
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_DELETE_ENTRY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.entries.len(), 4);
    }

    #[test]
    fn semantic_act_drives_generator_and_lock_unlock_flow() {
        let mut st = test_state();

        // Open Generator tab
        let (out, _) = handle_semantic_act(&mut st, NODE_TAB_GENERATOR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.view, ActiveView::Generator);

        let before_pw = st.gen_password.clone();
        handle_semantic_act(&mut st, NODE_GEN_LEN_INC, SemanticAction::Invoke);
        assert_eq!(st.gen_cfg.length, 21);
        assert_ne!(st.gen_password, before_pw);

        handle_semantic_act(&mut st, NODE_GEN_CHK_SYMBOLS, SemanticAction::Toggle);
        assert!(!st.gen_cfg.symbols);
        let tree = build_semantic_tree(&st);
        assert_eq!(tree.find(NODE_GEN_CHK_SYMBOLS).unwrap().states & ST_CHECKED, 0);
        assert_ne!(tree.find(NODE_TAB_GENERATOR).unwrap().states & ST_SELECTED, 0);

        // Lock vault -> wrong unlock -> correct unlock
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_LOCK, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(st.locked);

        // Vault controls must return NotFound while locked
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_NEW_ENTRY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);

        // Wrong passphrase stays locked
        handle_semantic_act(&mut st, NODE_LOCK_PASSPHRASE, SemanticAction::SetValue("badpass"));
        handle_semantic_act(&mut st, NODE_LOCK_UNLOCK, SemanticAction::Invoke);
        assert!(st.locked);

        // Correct passphrase unlocks
        handle_semantic_act(
            &mut st,
            NODE_LOCK_PASSPHRASE,
            SemanticAction::SetValue(DEFAULT_DEMO_PASSPHRASE),
        );
        handle_semantic_act(&mut st, NODE_LOCK_UNLOCK, SemanticAction::Invoke);
        assert!(!st.locked);
        assert_eq!(st.entries.len(), 4);
    }
}
