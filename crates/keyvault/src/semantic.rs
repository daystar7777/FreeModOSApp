#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! OS-native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema, and zero-leak secret redaction for KeyVault.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER emit ANY plaintext password, master passphrase, secret, generated password,
//!   or TOTP seed in ANY `SemanticNode.label`, `SemanticNode.value`, `status_msg`,
//!   `unlock_error`, audit export, or `SemanticLogger` entry!
//! - Every password display & input node MUST use `tree.password(...)` (`Role::Password`
//!   + `ST_SECRET`, value ALWAYS empty `""`), even if visually revealed on screen!
//! - Sensitive `NID_APP_CTL` commands (`vault.unlock`, `vault.master`, `entry.password`,
//!   or any arg containing a secret pattern) are ALWAYS forced to `ST_SECRET` during
//!   logged dispatch and recorded via `log_secret` (`[REDACTED]`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, LogActor, Role, SemanticAction, SemanticLogger,
    SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_SET_VALUE, ST_ENABLED, ST_INTERACTIVE,
    ST_SECRET, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;

use crate::crypto::{zeroize_string, Strength, MAX_GEN_LEN, MIN_GEN_LEN};
use crate::engine::{
    now_ms, ActiveView, Category, EntryCategory, FocusField, GenCharset, StatusTone, VaultState,
};
use crate::layout::{self, VISIBLE_ROWS};

// 10..19: Sidebar navigation tabs & actions (NID_APP_CTL = 1 reserved by app_semantic)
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
pub const NODE_LIST_ENTRIES: u32 = 22; // Role::ScrollArea (CAP_SCROLL) parent of NODE_ROW_BASE..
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
pub const NODE_GEN_LEN_VAL: u32 = 65; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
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

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "vault.lock",
        args: "",
        summary: "Encrypt vault & wipe plaintext from RAM",
    },
    CommandSpec {
        verb: "vault.unlock",
        args: "[password=<SECRET>]",
        summary: "Unlock encrypted KVLT0001 vault (redacted)",
    },
    CommandSpec {
        verb: "vault.save",
        args: "",
        summary: "Encrypt & save vault.kvlt to disk",
    },
    CommandSpec {
        verb: "vault.master",
        args: "password=<SECRET>",
        summary: "Rotate master passphrase (redacted)",
    },
    CommandSpec {
        verb: "vault.audit",
        args: "",
        summary: "Audit password entropy & reuse (zero-leak)",
    },
    CommandSpec {
        verb: "vault.export",
        args: "[format=kvlt|audit]",
        summary: "Export encrypted .kvlt backup or zero-leak audit",
    },
    CommandSpec {
        verb: "view",
        args: "<vault|generator>",
        summary: "Switch between Vault and Generator views",
    },
    CommandSpec {
        verb: "category",
        args: "<all|logins|developer|network|notes>",
        summary: "Filter vault by credential category",
    },
    CommandSpec {
        verb: "search",
        args: "[QUERY]",
        summary: "Search non-secret entry metadata",
    },
    CommandSpec {
        verb: "list.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll credential list viewport",
    },
    CommandSpec {
        verb: "entry.new",
        args: "[title=<T>] [user=<U>] [url=<URL>] [category=<C>]",
        summary: "Create entry with strong CSPRNG password",
    },
    CommandSpec {
        verb: "entry.select",
        args: "<id|slot|title>",
        summary: "Select credential entry",
    },
    CommandSpec {
        verb: "entry.edit",
        args: "[title=<T>] [user=<U>] [url=<URL>] [notes=<N>] [category=<C>]",
        summary: "Update non-secret fields of selected entry",
    },
    CommandSpec {
        verb: "entry.password",
        args: "<generate|password=<SECRET>>",
        summary: "Fill CSPRNG or set entry password (redacted)",
    },
    CommandSpec {
        verb: "entry.reveal",
        args: "<on|off|toggle>",
        summary: "Toggle on-screen reveal (tree stays redacted)",
    },
    CommandSpec {
        verb: "entry.delete",
        args: "",
        summary: "Delete selected entry & zeroize password",
    },
    CommandSpec {
        verb: "copy.user",
        args: "",
        summary: "Copy selected username to clipboard",
    },
    CommandSpec {
        verb: "copy.pass",
        args: "",
        summary: "Copy selected password to clipboard (redacted)",
    },
    CommandSpec {
        verb: "gen.length",
        args: "<+N|-N|=N|N|inc|dec|min|max>",
        summary: "Adjust generator length (12..32)",
    },
    CommandSpec {
        verb: "gen.charset",
        args: "<upper|lower|digits|symbols> [on|off|toggle]",
        summary: "Toggle generator character classes",
    },
    CommandSpec {
        verb: "gen.regenerate",
        args: "",
        summary: "Generate fresh CSPRNG password",
    },
    CommandSpec {
        verb: "gen.mask",
        args: "<on|off|toggle>",
        summary: "Toggle on-screen generator mask",
    },
    CommandSpec {
        verb: "gen.copy",
        args: "",
        summary: "Copy generated password to clipboard (redacted)",
    },
    CommandSpec {
        verb: "gen.apply",
        args: "",
        summary: "Apply generated password to selected entry",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List KeyVault commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh zero-leak vault status summary",
    },
];

/// Side effect returned by `handle_semantic_act` so bare-metal `main.rs` can execute
/// FreeModOS clipboard or encrypted disk persistence syscalls without coupling core tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    CopyToClipboard(String),
    SaveVaultToDisk,
    ExportEncryptedBackup(Vec<u8>),
    ExportAuditReport(String),
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for KeyVault.
pub fn schema_json(state: &VaultState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("keyvault", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Returns `true` if a raw `NID_APP_CTL` command carries or sets a password, master key,
/// TOTP seed, or any credential secret that MUST be redacted to `[REDACTED]` in logs.
pub fn is_sensitive_command(raw: &str) -> bool {
    if contains_secret_pattern(raw) {
        return true;
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "vault.unlock")
        || verb_eq(verb, "unlock")
        || verb_eq(verb, "vault.master")
        || verb_eq(verb, "master")
        || verb_eq(verb, "entry.password")
        || verb_eq(verb, "password")
        || verb_eq(verb, "totp")
        || verb_eq(verb, "secret")
    {
        return true;
    }
    let low = args.to_ascii_lowercase();
    low.contains("pass=")
        || low.contains("totp=")
        || low.contains("seed=")
        || low.contains("key=")
        || low.contains("pin=")
}

/// Build a semantic tree snapshot specifically for `dispatch_action_logged` /
/// `dispatch_semantic_act_logged`: when `node_id == NID_APP_CTL` receives a sensitive
/// command, marks `NID_APP_CTL` with `ST_SECRET` inside the transient dispatch snapshot
/// so `app_semantic` automatically redacts the logged detail to `[REDACTED]`.
pub fn build_semantic_tree_for_dispatch(
    state: &VaultState,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if node_id != NID_APP_CTL || !is_sensitive_command(raw_arg) {
        return base;
    }
    let mut redacted = SemanticTree::new();
    for n in base.nodes() {
        if n.id == NID_APP_CTL {
            redacted.push(
                NID_APP_CTL,
                Role::Command,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_COMMAND | CAP_SET_VALUE,
                n.rect,
                &n.label,
                "",
            );
        } else {
            redacted.push_child(n.id, n.parent_id, n.role, n.states, n.rect, &n.label, &n.value);
        }
    }
    redacted
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, ZERO SECRETS in summary!)
    let ctl_summary = if state.locked {
        String::from("Locked | KVLT0001 | ChaCha20-HMAC")
    } else {
        let view_name = match state.view {
            ActiveView::Vault => "vault",
            ActiveView::Generator => "generator",
        };
        let sel_title = state
            .selected_entry()
            .map(|e| if e.title.is_empty() { "(Untitled)" } else { e.title.as_str() })
            .unwrap_or("--");
        format!(
            "Unlocked | view={view_name} | cat={} | {} items | sel={sel_title}",
            state.category.label(),
            state.entries.len()
        )
    };
    tree.app_control(layout::APP_CTL_RECT, "KeyVault Control", &ctl_summary);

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
            // 2. Search box + ScrollArea + visible credential rows (Title + Username ONLY — NEVER password!)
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
            let list_val = format!(
                "{} of {} entries (off={})",
                filtered.len(),
                state.entries.len(),
                state.list_scroll
            );
            tree.scrollarea(NODE_LIST_ENTRIES, layout::LIST_PANEL, "Credentials", &list_val);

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
                    tree.list_item_in(
                        NODE_ROW_BASE + slot as u32,
                        NODE_LIST_ENTRIES,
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
                state.gen_cfg.length > MIN_GEN_LEN,
                false,
            );
            let len_str = format!("{}", state.gen_cfg.length);
            tree.slider(
                NODE_GEN_LEN_VAL,
                layout::GEN_LEN_READOUT,
                "Password Length",
                &len_str,
                true,
                false,
            );
            tree.button(
                NODE_GEN_LEN_INC,
                layout::GEN_BTN_LEN_INC,
                "Increase Length",
                state.gen_cfg.length < MAX_GEN_LEN,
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
        format!("KVLT0001 · {} items · {sync}", state.entries.len())
    };
    tree.label_val(
        NODE_STATUS_VAULT,
        layout::STATUS_RIGHT_RECT,
        "Vault",
        &vault_badge,
    );
}

fn strip_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn parse_category(s: &str) -> Option<Category> {
    match s.trim().to_ascii_lowercase().as_str() {
        "all" | "all items" => Some(Category::All),
        "logins" | "login" => Some(Category::Logins),
        "developer" | "dev" => Some(Category::Developer),
        "network" | "net" => Some(Category::Network),
        "notes" | "note" => Some(Category::Notes),
        _ => None,
    }
}

fn parse_entry_category(s: &str) -> Option<EntryCategory> {
    match s.trim().to_ascii_lowercase().as_str() {
        "logins" | "login" => Some(EntryCategory::Logins),
        "developer" | "dev" => Some(EntryCategory::Developer),
        "network" | "net" => Some(EntryCategory::Network),
        "notes" | "note" => Some(EntryCategory::Notes),
        _ => None,
    }
}

fn apply_list_scroll(state: &mut VaultState, arg: &str) -> SemanticOutcome {
    let total = state.filtered_ids().len();
    let max_scroll = total.saturating_sub(VISIBLE_ROWS) as i32;
    let cur = state.list_scroll as i32;
    let low = arg.trim().to_ascii_lowercase();
    let target = match low.as_str() {
        "up" | "prev" | "dec" => cur - 1,
        "down" | "next" | "inc" => cur + 1,
        "page_up" | "pageup" => cur - (VISIBLE_ROWS as i32),
        "page_down" | "pagedown" => cur + (VISIBLE_ROWS as i32),
        "top" | "min" | "start" => 0,
        "bottom" | "max" | "end" => max_scroll,
        _ => match parse_adjust_delta(arg, cur, 1, 0, max_scroll) {
            Some(v) => v,
            None => return SemanticOutcome::Unsupported,
        },
    };
    state.list_scroll = target.clamp(0, max_scroll) as usize;
    state.set_status(
        format!("Credential list offset {}", state.list_scroll),
        StatusTone::Neutral,
    );
    SemanticOutcome::Ok
}

fn handle_command(state: &mut VaultState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    let sensitive = is_sensitive_command(raw);
    let ts = now_ms();

    // Commands valid in BOTH Locked and Unlocked states:
    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.set_status(
            format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")),
            StatusTone::Neutral,
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "keyvault", "ok");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            format!("Schema v3: {} commands, {} bytes JSON", COMMANDS.len(), json.len()),
            StatusTone::Neutral,
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "keyvault", "ok");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(verb, "status") {
        let msg = if state.locked {
            String::from("Vault Locked · KVLT0001 · PBKDF2-HMAC-SHA256 + ChaCha20")
        } else {
            format!(
                "Unlocked · {} items · {} · {}",
                state.entries.len(),
                state.category.label(),
                if state.dirty { "Unsaved" } else { "Clean" }
            )
        };
        state.set_status(msg, StatusTone::Neutral);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "keyvault", "ok");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "vault.unlock") || verb_eq(verb, "unlock") {
        if !state.locked {
            state.set_status("Vault is already unlocked", StatusTone::Neutral);
            state.sem_log.log_secret(ts, LogActor::Agent, NID_APP_CTL, "vault.unlock", "already_unlocked");
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let provided = parse_kv_arg(args, "password")
            .or_else(|| parse_kv_arg(args, "pass"))
            .or_else(|| {
                let s = strip_quotes(args);
                if s.is_empty() { None } else { Some(s) }
            });
        if let Some(secret) = provided {
            state.set_unlock_input(String::from(secret));
        }
        let ok = state.unlock_vault(VISIBLE_ROWS);
        state.sem_log.log_secret(ts, LogActor::Agent, NODE_LOCK_UNLOCK, "vault.unlock", "Master Passphrase");
        if !ok {
            state.sem_log.log_error(ts, NODE_LOCK_UNLOCK, "vault.unlock", "Master Passphrase", "auth_failed");
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if state.locked {
        // Every other command requires an unlocked vault.
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    let (outcome, effect) = if verb_eq(verb, "vault.lock") || verb_eq(verb, "lock") {
        if state.lock_vault() {
            state.sem_log.log_secret(ts, LogActor::Agent, NODE_BTN_LOCK, "vault.lock", "Vault");
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
    } else if verb_eq(verb, "vault.save") || verb_eq(verb, "save") {
        if state.encrypt_vault_blob().is_ok() {
            state.dirty = false;
            state.saved_to_disk = true;
            let n = state.entries.len();
            state.set_status(
                format!("Encrypted & saved {n} entries to vault.kvlt"),
                StatusTone::Success,
            );
            state.sem_log.log_file(
                ts,
                LogActor::Agent,
                "vault.save",
                "/home/.appdata/keyvault/vault.kvlt",
                &format!("{n} entries"),
            );
            (SemanticOutcome::Ok, SemanticEffect::SaveVaultToDisk)
        } else {
            state.sem_log.log_error(ts, NODE_BTN_SAVE_VAULT, "vault.save", "vault.kvlt", "encrypt_failed");
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
    } else if verb_eq(verb, "vault.master") {
        let mut secret = parse_kv_arg(args, "password")
            .or_else(|| parse_kv_arg(args, "pass"))
            .map(String::from)
            .unwrap_or_else(|| String::from(strip_quotes(args)));
        let ok = state.set_master_passphrase(secret.clone());
        zeroize_string(&mut secret);
        if ok {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
    } else if verb_eq(verb, "vault.audit") || verb_eq(verb, "audit") {
        let _summary = state.audit_vault();
        (SemanticOutcome::Ok, SemanticEffect::None)
    } else if verb_eq(verb, "vault.export") || verb_eq(verb, "export") {
        let fmt = parse_kv_arg(args, "format")
            .or_else(|| parse_kv_arg(args, "fmt"))
            .unwrap_or(args)
            .trim()
            .to_ascii_lowercase();
        match fmt.as_str() {
            "" | "kvlt" | "backup" | "encrypted" => match state.encrypt_vault_blob() {
                Ok(blob) => {
                    let bytes = blob.len();
                    state.set_status(
                        format!("Prepared encrypted KVLT0001 backup ({bytes} bytes)"),
                        StatusTone::Success,
                    );
                    state.sem_log.log_file(
                        ts,
                        LogActor::Agent,
                        "vault.export",
                        "/home/keyvault_backup.kvlt",
                        &format!("{bytes}B encrypted"),
                    );
                    (SemanticOutcome::Ok, SemanticEffect::ExportEncryptedBackup(blob))
                }
                Err(_) => {
                    state.sem_log.log_error(ts, NID_APP_CTL, "vault.export", "backup", "encrypt_failed");
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            },
            "audit" | "report" => {
                let summary = state.audit_vault();
                state.sem_log.log_file(
                    ts,
                    LogActor::Agent,
                    "vault.export_audit",
                    "/home/keyvault_audit.txt",
                    &format!("{} items (zero-leak)", summary.total),
                );
                (
                    SemanticOutcome::Ok,
                    SemanticEffect::ExportAuditReport(summary.report_text),
                )
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "view") {
        match args.trim().to_ascii_lowercase().as_str() {
            "vault" | "entries" | "items" => {
                state.view = ActiveView::Vault;
                state.focus = FocusField::None;
                state.set_status("Switched to Vault view", StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "generator" | "gen" => {
                state.open_generator();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "category") {
        match parse_category(args) {
            Some(cat) => {
                state.select_category(cat, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            None => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or_else(|| strip_quotes(args));
        state.view = ActiveView::Vault;
        state.set_search_query(String::from(q), VISIBLE_ROWS);
        let n = state.filtered_ids().len();
        state.set_status(format!("Search matched {n} entries"), StatusTone::Neutral);
        (SemanticOutcome::Ok, SemanticEffect::None)
    } else if verb_eq(verb, "list.scroll") {
        state.view = ActiveView::Vault;
        (apply_list_scroll(state, args), SemanticEffect::None)
    } else if verb_eq(verb, "entry.new") {
        if state.create_new_entry(VISIBLE_ROWS).is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(t) = parse_kv_arg(args, "title") {
            state.set_selected_title(String::from(t));
        }
        if let Some(u) = parse_kv_arg(args, "user").or_else(|| parse_kv_arg(args, "username")) {
            state.set_selected_username(String::from(u));
        }
        if let Some(url) = parse_kv_arg(args, "url") {
            state.set_selected_url(String::from(url));
        }
        if let Some(notes) = parse_kv_arg(args, "notes") {
            state.set_selected_notes(String::from(notes));
        }
        if let Some(c) = parse_kv_arg(args, "category").or_else(|| parse_kv_arg(args, "cat")) {
            if let Some(ec) = parse_entry_category(c) {
                state.set_selected_category(ec, VISIBLE_ROWS);
            } else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
        (SemanticOutcome::Ok, SemanticEffect::None)
    } else if verb_eq(verb, "entry.select") {
        let tok = strip_quotes(args);
        if tok.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let found_id = if let Ok(num) = tok.parse::<u64>() {
            if state.entry_by_id(num).is_some() {
                Some(num)
            } else {
                state.filtered_ids().get(num as usize).copied()
            }
        } else {
            let low = tok.to_ascii_lowercase();
            state
                .entries
                .iter()
                .find(|e| e.title.to_ascii_lowercase().contains(&low))
                .map(|e| e.id)
        };
        if let Some(id) = found_id {
            state.select_by_id(id, VISIBLE_ROWS);
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticEffect::None)
        }
    } else if verb_eq(verb, "entry.edit") {
        if state.selected_entry().is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let mut touched = false;
        if let Some(t) = parse_kv_arg(args, "title") {
            state.set_selected_title(String::from(t));
            touched = true;
        }
        if let Some(u) = parse_kv_arg(args, "user").or_else(|| parse_kv_arg(args, "username")) {
            state.set_selected_username(String::from(u));
            touched = true;
        }
        if let Some(url) = parse_kv_arg(args, "url") {
            state.set_selected_url(String::from(url));
            touched = true;
        }
        if let Some(notes) = parse_kv_arg(args, "notes") {
            state.set_selected_notes(String::from(notes));
            touched = true;
        }
        if let Some(c) = parse_kv_arg(args, "category").or_else(|| parse_kv_arg(args, "cat")) {
            match parse_entry_category(c) {
                Some(ec) => {
                    state.set_selected_category(ec, VISIBLE_ROWS);
                    touched = true;
                }
                None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        if touched {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
    } else if verb_eq(verb, "entry.password") {
        if state.selected_entry().is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let trimmed = args.trim();
        if trimmed.eq_ignore_ascii_case("generate") || trimmed.eq_ignore_ascii_case("fill") {
            state.fill_strong_password_for_selected();
            state.sem_log.log_secret(ts, LogActor::Agent, NODE_INPUT_PASSWORD, "entry.password", "generate");
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            let secret = parse_kv_arg(args, "password")
                .or_else(|| parse_kv_arg(args, "pass"))
                .unwrap_or_else(|| strip_quotes(args));
            if secret.is_empty() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.set_selected_password(String::from(secret));
            state.sem_log.log_secret(ts, LogActor::Agent, NODE_INPUT_PASSWORD, "entry.password", "Entry Password");
            (SemanticOutcome::Ok, SemanticEffect::None)
        }
    } else if verb_eq(verb, "entry.reveal") {
        if state.selected_entry().is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "toggle" => {
                state.toggle_reveal();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "on" | "show" | "true" => {
                if !state.reveal_password {
                    state.toggle_reveal();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "off" | "hide" | "false" => {
                if state.reveal_password {
                    state.toggle_reveal();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "entry.delete") {
        if state.delete_selected(VISIBLE_ROWS) {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticEffect::None)
        }
    } else if verb_eq(verb, "copy.user") {
        if state.selected_entry().is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let eff = state
            .copy_selected_username()
            .map(SemanticEffect::CopyToClipboard)
            .unwrap_or(SemanticEffect::None);
        (SemanticOutcome::Ok, eff)
    } else if verb_eq(verb, "copy.pass") {
        if state.selected_entry().is_none() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        let eff = state
            .copy_selected_password()
            .map(SemanticEffect::CopyToClipboard)
            .unwrap_or(SemanticEffect::None);
        state.sem_log.log_secret(ts, LogActor::Agent, NODE_BTN_COPY_PASS, "copy.pass", "Entry Password");
        (SemanticOutcome::Ok, eff)
    } else if verb_eq(verb, "gen.length") {
        let val_arg = parse_kv_arg(args, "len").unwrap_or(args).trim();
        if let Some(next) = parse_adjust_delta(
            val_arg,
            state.gen_cfg.length as i32,
            1,
            MIN_GEN_LEN as i32,
            MAX_GEN_LEN as i32,
        ) {
            state.gen_set_length(next as usize);
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
    } else if verb_eq(verb, "gen.charset") {
        let (cls_tok, mode_tok) = parse_command_line(args);
        let cls = match cls_tok.to_ascii_lowercase().as_str() {
            "upper" | "uppercase" => GenCharset::Upper,
            "lower" | "lowercase" => GenCharset::Lower,
            "digits" | "digit" | "numbers" => GenCharset::Digits,
            "symbols" | "symbol" => GenCharset::Symbols,
            _ => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
        match mode_tok.trim().to_ascii_lowercase().as_str() {
            "" | "toggle" => {
                state.gen_toggle_charset(cls);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "on" | "true" | "1" => {
                state.gen_set_charset(cls, true);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "off" | "false" | "0" => {
                state.gen_set_charset(cls, false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "gen.regenerate") {
        state.gen_regenerate();
        (SemanticOutcome::Ok, SemanticEffect::None)
    } else if verb_eq(verb, "gen.mask") {
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "toggle" => {
                state.gen_toggle_mask();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "on" | "true" => {
                if !state.gen_masked {
                    state.gen_toggle_mask();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            "off" | "false" => {
                if state.gen_masked {
                    state.gen_toggle_mask();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        }
    } else if verb_eq(verb, "gen.copy") {
        let eff = state
            .gen_copy_password()
            .map(SemanticEffect::CopyToClipboard)
            .unwrap_or(SemanticEffect::None);
        state.sem_log.log_secret(ts, LogActor::Agent, NODE_GEN_COPY, "gen.copy", "Generated Password");
        (SemanticOutcome::Ok, eff)
    } else if verb_eq(verb, "gen.apply") {
        if state.gen_apply_to_selected() {
            state.sem_log.log_secret(ts, LogActor::Agent, NODE_GEN_USE_ENTRY, "gen.apply", "Entry Password");
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticEffect::None)
        }
    } else {
        (SemanticOutcome::Unsupported, SemanticEffect::None)
    };

    if outcome == SemanticOutcome::Ok && !sensitive && !verb_eq(verb, "copy.pass") && !verb_eq(verb, "gen.copy") && !verb_eq(verb, "gen.apply") && !verb_eq(verb, "vault.lock") {
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, verb, "keyvault", args);
    }
    (outcome, effect)
}

pub fn handle_semantic_act(
    state: &mut VaultState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // 0. Root Command Controller (`NID_APP_CTL = 1`) works in BOTH Locked and Unlocked states!
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(state, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Focus | SemanticAction::Select => {
                handle_command(state, "status")
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Locked state only exposes Lock Screen controls (+ NID_APP_CTL handled above).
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_LOCK_PASSPHRASE,
                        "set_value",
                        "Master Passphrase",
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            NODE_LOCK_UNLOCK => match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let ok = state.unlock_vault(VISIBLE_ROWS);
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_LOCK_UNLOCK,
                        "unlock",
                        "Master Passphrase",
                    );
                    if !ok {
                        state.sem_log.log_error(
                            now_ms(),
                            NODE_LOCK_UNLOCK,
                            "unlock",
                            "Master Passphrase",
                            "auth_failed",
                        );
                    }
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_BTN_LOCK,
                        "vault.lock",
                        "Vault",
                    );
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
        NODE_LIST_ENTRIES if state.view == ActiveView::Vault => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (apply_list_scroll(state, arg), SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        id if state.view == ActiveView::Vault
            && (NODE_ROW_BASE..NODE_ROW_BASE + VISIBLE_ROWS as u32).contains(&id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return (apply_list_scroll(state, arg), SemanticEffect::None);
            }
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
                if state.encrypt_vault_blob().is_ok() {
                    state.dirty = false;
                    state.saved_to_disk = true;
                    let n = state.entries.len();
                    state.set_status(
                        format!("Encrypted & saved {n} entries to vault.kvlt"),
                        StatusTone::Success,
                    );
                    state.sem_log.log_file(
                        now_ms(),
                        LogActor::Agent,
                        "vault.save",
                        "/home/.appdata/keyvault/vault.kvlt",
                        &format!("{n} entries"),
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_INPUT_PASSWORD,
                        "set_value",
                        "Entry Password",
                    );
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_BTN_COPY_PASS,
                        "copy.pass",
                        "Entry Password",
                    );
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_BTN_FILL_STRONG,
                        "fill.strong",
                        "Entry Password",
                    );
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
        NODE_GEN_LEN_VAL if state.view == ActiveView::Generator => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(next) = parse_adjust_delta(
                    arg,
                    state.gen_cfg.length as i32,
                    1,
                    MIN_GEN_LEN as i32,
                    MAX_GEN_LEN as i32,
                ) {
                    state.gen_set_length(next as usize);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
                state.sem_log.log_secret(
                    now_ms(),
                    LogActor::Agent,
                    NODE_GEN_COPY,
                    "gen.copy",
                    "Generated Password",
                );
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
                    state.sem_log.log_secret(
                        now_ms(),
                        LogActor::Agent,
                        NODE_GEN_USE_ENTRY,
                        "gen.apply",
                        "Entry Password",
                    );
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, Role, SemanticLogger,
        CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_CHECKED, ST_SECRET, ST_SELECTED,
    };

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

    fn assert_zero_log_leaks(logger: &SemanticLogger, secrets: &[String]) {
        let summary = logger.summary_text();
        for secret in secrets {
            if secret.is_empty() {
                continue;
            }
            assert!(
                !summary.contains(secret.as_str()),
                "SECURITY VIOLATION: secret leaked into logger summary: {}",
                summary
            );
            for e in logger.entries() {
                assert!(
                    !e.verb.contains(secret.as_str())
                        && !e.target.contains(secret.as_str())
                        && !e.detail.contains(secret.as_str()),
                    "SECURITY VIOLATION: secret leaked in semantic log entry: {:?}",
                    e
                );
                if secret.is_ascii() && secret.len() >= 6 {
                    let prefix = &secret[..6];
                    assert!(
                        !e.verb.contains(prefix)
                            && !e.target.contains(prefix)
                            && !e.detail.contains(prefix),
                        "SECURITY VIOLATION: secret prefix leaked in semantic log entry: {:?}",
                        e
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
    fn semantic_tree_valid_v3_across_all_views() {
        let mut st = test_state();

        // 1. Default Unlocked Vault view
        let tree_unlocked = build_semantic_tree(&st);
        tree_unlocked.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree_unlocked.len(), 30);
        assert_eq!(tree_unlocked.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(tree_unlocked.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
        assert_eq!(tree_unlocked.find(NODE_LIST_ENTRIES).unwrap().role, Role::ScrollArea);
        assert_ne!(tree_unlocked.find(NODE_LIST_ENTRIES).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(tree_unlocked.find(NODE_ROW_BASE).unwrap().parent_id, NODE_LIST_ENTRIES);

        // 2. Unlocked Vault view with Reveal toggled ON
        st.toggle_reveal();
        let tree_revealed = build_semantic_tree(&st);
        tree_revealed.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // 3. Empty category view (Notes)
        st.select_category(Category::Notes, VISIBLE_ROWS);
        let tree_empty_cat = build_semantic_tree(&st);
        tree_empty_cat.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // 4. Generator view (shown & masked) — verifies Role::Slider on NODE_GEN_LEN_VAL
        st.open_generator();
        let tree_gen = build_semantic_tree(&st);
        tree_gen.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree_gen.find(NODE_GEN_LEN_VAL).unwrap().role, Role::Slider);
        assert_ne!(tree_gen.find(NODE_GEN_LEN_VAL).unwrap().states & CAP_ADJUST, 0);
        st.gen_toggle_mask();
        let tree_gen_masked = build_semantic_tree(&st);
        tree_gen_masked.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // 5. Locked view (empty & with typed passphrase)
        st.lock_vault();
        let tree_locked = build_semantic_tree(&st);
        tree_locked.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        st.set_unlock_input(String::from("TopSecretMaster#99"));
        let tree_locked_typed = build_semantic_tree(&st);
        tree_locked_typed.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn zero_secret_leaks_across_unlocked_revealed_generator_locked_and_logger_canaries() {
        let mut st = test_state();
        let custom_pass = "Sup3rS3cret!VaultPass#2026";
        let custom_master = "MyPrivateMasterKey!77";
        let canary_raw = "CANARY_RAW_PASS_9988!";
        let canary_entry = "CANARY_ENTRY_SEC_7766!";
        let canary_totp = "CANARY_TOTP_SEED_5544!";
        st.set_selected_password(String::from(custom_pass));
        let mut all_secrets = collect_all_secrets(
            &st,
            &[custom_pass, custom_master, canary_raw, canary_entry, canary_totp],
        );

        // View 1: Unlocked (masked)
        let t1 = build_semantic_tree(&st);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_zero_secret_leaks(&t2, &all_secrets);

        // Copy Pass action: status & tree & log MUST NOT leak password
        let (out, eff) = handle_semantic_act(&mut st, NODE_BTN_COPY_PASS, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::CopyToClipboard(String::from(custom_pass)));
        assert_zero_secret_leaks(&build_semantic_tree(&st), &all_secrets);

        // View 3: Generator view
        let (out, _) = handle_semantic_act(&mut st, NODE_TAB_GENERATOR, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut st, NODE_GEN_REGENERATE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        all_secrets.push(st.gen_password.clone());
        let (out, _) = handle_semantic_act(&mut st, NODE_GEN_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let t3 = build_semantic_tree(&st);
        t3.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_zero_secret_leaks(&t3, &all_secrets);

        // Dispatch sensitive actions through dispatch_action_logged with password canaries!
        let mut dispatch_log = SemanticLogger::new("keyvault");
        let cmd1 = format!("entry.password {canary_entry}");
        let snap1 = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, &cmd1);
        let o1 = dispatch_action_logged(
            NID_APP_CTL,
            1,
            Some(SemanticAction::Command(&cmd1)),
            &mut dispatch_log,
            100,
            Some(&snap1),
            |nid, act| handle_semantic_act(&mut st, nid, act).0,
        );
        assert_eq!(o1, SemanticOutcome::Ok);
        assert_eq!(dispatch_log.last().unwrap().detail, "[REDACTED]");
        assert!(dispatch_log.last().unwrap().sensitive);

        let cmd2 = format!("vault.master password={custom_master}");
        let snap2 = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, &cmd2);
        let o2 = dispatch_action_logged(
            NID_APP_CTL,
            2,
            Some(SemanticAction::SetValue(&cmd2)),
            &mut dispatch_log,
            200,
            Some(&snap2),
            |nid, act| handle_semantic_act(&mut st, nid, act).0,
        );
        assert_eq!(o2, SemanticOutcome::Ok);
        assert_eq!(dispatch_log.last().unwrap().detail, "[REDACTED]");

        // Audit export must NEVER contain any plaintext password or prefix!
        let (out_aud, eff_aud) = handle_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("vault.export format=audit"),
        );
        assert_eq!(out_aud, SemanticOutcome::Ok);
        if let SemanticEffect::ExportAuditReport(report) = eff_aud {
            for s in &all_secrets {
                if !s.is_empty() {
                    assert!(!report.contains(s.as_str()), "audit report leaked secret!");
                    if s.is_ascii() && s.len() >= 6 {
                        assert!(!report.contains(&s[..6]), "audit report leaked secret prefix!");
                    }
                }
            }
        } else {
            panic!("expected ExportAuditReport");
        }

        // Lock vault & attempt unlock via dispatch_action_logged with raw password canary
        let (out, _) = handle_semantic_act(&mut st, NODE_BTN_LOCK, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(st.locked);
        let t4 = build_semantic_tree(&st);
        t4.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_zero_secret_leaks(&t4, &all_secrets);

        let bad_unlock = format!("vault.unlock {canary_raw}");
        let snap3 = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, &bad_unlock);
        let o3 = dispatch_action_logged(
            NID_APP_CTL,
            3,
            Some(SemanticAction::Command(&bad_unlock)),
            &mut dispatch_log,
            300,
            Some(&snap3),
            |nid, act| handle_semantic_act(&mut st, nid, act).0,
        );
        assert_eq!(o3, SemanticOutcome::Ok);
        assert!(st.locked);
        assert_eq!(dispatch_log.last().unwrap().detail, "[REDACTED]");

        let snap4 = build_semantic_tree_for_dispatch(&st, NODE_LOCK_PASSPHRASE, custom_master);
        let o4 = dispatch_action_logged(
            NODE_LOCK_PASSPHRASE,
            4,
            Some(SemanticAction::SetValue(custom_master)),
            &mut dispatch_log,
            400,
            Some(&snap4),
            |nid, act| handle_semantic_act(&mut st, nid, act).0,
        );
        assert_eq!(o4, SemanticOutcome::Ok);
        assert_eq!(dispatch_log.last().unwrap().detail, "[REDACTED]");

        let t4_typed = build_semantic_tree(&st);
        t4_typed.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_zero_secret_leaks(&t4_typed, &all_secrets);
        assert_zero_log_leaks(&st.sem_log, &all_secrets);
        assert_zero_log_leaks(&dispatch_log, &all_secrets);

        assert_logger_bounded_and_redacted(&mut st.sem_log);
        assert_logger_bounded_and_redacted(&mut dispatch_log);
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
    fn semantic_v3_commands_setvalue_fallback_scroll_adjust_and_lock_unlock() {
        let mut st = test_state();

        // Add enough entries to test ScrollArea scrolling
        for i in 0..6 {
            let cmd = format!("entry.new title=\"Service {i}\" user=\"svc{i}\" category=dev");
            let (out, _) = handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(&cmd));
            assert_eq!(out, SemanticOutcome::Ok);
        }
        assert_eq!(st.entries.len(), 10);

        // Scroll credentials list via ScrollArea & command
        assert_eq!(
            handle_semantic_act(&mut st, NODE_LIST_ENTRIES, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("list.scroll bottom")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 3);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_LIST_ENTRIES, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 0);

        // Edit, select, reveal, copy, audit, export backup
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("entry.select Router")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_entry().unwrap().title, "Home Router");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("entry.edit user=netadmin url=https://192.168.1.1 notes=\"Updated\"")
            ).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_entry().unwrap().username, "netadmin");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("entry.reveal on")).0,
            SemanticOutcome::Ok
        );
        assert!(st.reveal_password);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("entry.password generate")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("vault.audit")).0,
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Audit:"));
        let (out_exp, eff_exp) = handle_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("vault.export format=kvlt"),
        );
        assert_eq!(out_exp, SemanticOutcome::Ok);
        assert!(matches!(eff_exp, SemanticEffect::ExportEncryptedBackup(ref b) if b.starts_with(b"KVLT0001")));

        // Generator view + Slider Adjust & SetValue + commands
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("view generator")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.view, ActiveView::Generator);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GEN_LEN_VAL, SemanticAction::Adjust("+4")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.gen_cfg.length, 24);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_GEN_LEN_VAL, SemanticAction::SetValue("28")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.gen_cfg.length, 28);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gen.length -4")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.gen_cfg.length, 24);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gen.charset symbols off")).0,
            SemanticOutcome::Ok
        );
        assert!(!st.gen_cfg.symbols);
        let tree = build_semantic_tree(&st);
        assert_eq!(tree.find(NODE_GEN_CHK_SYMBOLS).unwrap().states & ST_CHECKED, 0);
        assert_ne!(tree.find(NODE_TAB_GENERATOR).unwrap().states & ST_SELECTED, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gen.mask on")).0,
            SemanticOutcome::Ok
        );
        assert!(st.gen_masked);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("gen.apply")).0,
            SemanticOutcome::Ok
        );

        // Help, schema, status
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")).0, SemanticOutcome::Ok);
        assert!(st.status_msg.contains("vault.lock"));
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")).0, SemanticOutcome::Ok);
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")).0, SemanticOutcome::Ok);

        // Lock & unlock via NID_APP_CTL commands
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("vault.lock")).0, SemanticOutcome::Ok);
        assert!(st.locked);
        assert_eq!(handle_semantic_act(&mut st, NODE_BTN_NEW_ENTRY, SemanticAction::Invoke).0, SemanticOutcome::NotFound);
        let unlock_cmd = format!("vault.unlock password={DEFAULT_DEMO_PASSPHRASE}");
        assert_eq!(handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(&unlock_cmd)).0, SemanticOutcome::Ok);
        assert!(!st.locked);
        assert_eq!(st.entries.len(), 10);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "view bogus", "category bogus", "gen.length abc", "gen.charset emojis on"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let st = VaultState::new_demo([0x77u8; 32]);
        let json = schema_json(&st);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
        assert!(json.contains("\"app_id\":\"keyvault\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {} in schema_json", cmd.verb);
        }
        // Ensure zero secrets ever appear in schema_json!
        let secrets = collect_all_secrets(&st, &[]);
        for s in &secrets {
            if !s.is_empty() {
                assert!(!json.contains(s.as_str()), "schema_json leaked secret!");
            }
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }
}
