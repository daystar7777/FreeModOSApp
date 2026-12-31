//! KeyVault Password Manager — Native MIT-licensed FreeModOS `uitk` offline encrypted vault.
//!
//! Cryptographic vault (`KVLT0001`): PBKDF2-HMAC-SHA256 + ChaCha20 + HMAC-SHA256
//! persisted under `/home/.appdata/keyvault/vault.kvlt`, with kernel CSPRNG password
//! generation and zero-leak OS-native Semantic UI redaction (`Role::Password` + `ST_SECRET`).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod crypto;
mod engine;
mod layout;
mod semantic;

#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        SemanticOutcome,
    };
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{now_ms, ActiveView, FocusField, GenCharset, StatusTone, VaultState};
    use crate::layout::{self, HitTarget, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::semantic::{
        self, SemanticEffect, NID_APP_CTL, NODE_BTN_COPY_PASS, NODE_BTN_COPY_USER,
        NODE_BTN_DELETE_ENTRY, NODE_BTN_ENTRY_CATEGORY, NODE_BTN_FILL_STRONG, NODE_BTN_LOCK,
        NODE_BTN_NEW_ENTRY, NODE_BTN_REVEAL, NODE_BTN_SAVE_VAULT, NODE_BTN_SEARCH_CLEAR,
        NODE_GEN_BTN_MASK, NODE_GEN_CHK_DIGITS, NODE_GEN_CHK_LOWER, NODE_GEN_CHK_SYMBOLS,
        NODE_GEN_CHK_UPPER, NODE_GEN_COPY, NODE_GEN_LEN_DEC, NODE_GEN_LEN_INC,
        NODE_GEN_REGENERATE, NODE_GEN_USE_ENTRY, NODE_INPUT_NOTES, NODE_INPUT_PASSWORD,
        NODE_INPUT_SEARCH, NODE_INPUT_TITLE, NODE_INPUT_URL, NODE_INPUT_USERNAME,
        NODE_LIST_ENTRIES, NODE_LOCK_PASSPHRASE, NODE_LOCK_UNLOCK, NODE_ROW_BASE,
        NODE_TAB_GENERATOR,
    };
    use crate::storage;
    use crate::ui::{self, PointerState};

    struct KeyVaultApp {
        state: VaultState,
        ptr: PointerState,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl KeyVaultApp {
        fn new() -> Self {
            let entropy = storage::os_random_32();
            let disk_blob = storage::load_vault_blob();
            let state = VaultState::from_disk_or_demo(disk_blob, entropy);
            Self {
                state,
                ptr: PointerState::default(),
                drag: None,
                semantic_hash: 0,
                last_win_pos: (i32::MIN, i32::MIN),
            }
        }

        fn mix_kernel_entropy(&mut self) {
            self.state.reseed(storage::os_random_32());
        }

        fn write_clipboard(&mut self, client: &mut GuiClient, text: &str) {
            let gui_ok = client.clipboard_set_text(text).is_ok();
            let fs_ok = clipboard::fs_set_text(text).is_ok();
            if !gui_ok && !fs_ok {
                self.state
                    .set_status("Clipboard unavailable — try again", StatusTone::Warning);
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "keyvault",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn save_vault_to_disk(&mut self) {
            if self.state.locked {
                return;
            }
            let ts = now_ms();
            self.mix_kernel_entropy();
            match self.state.encrypt_vault_blob() {
                Ok(blob) => {
                    if storage::save_vault_blob(&blob) {
                        self.state.dirty = false;
                        self.state.saved_to_disk = true;
                        let n = self.state.entries.len();
                        self.state.set_status(
                            format!(
                                "Encrypted & saved {n} entr{} to /home/.appdata/keyvault/vault.kvlt",
                                if n == 1 { "y" } else { "ies" }
                            ),
                            StatusTone::Success,
                        );
                        self.state.sem_log.log_file(
                            ts,
                            LogActor::Human,
                            "vault.save",
                            "/home/.appdata/keyvault/vault.kvlt",
                            &format!("{n} entries"),
                        );
                    } else {
                        self.state.set_status(
                            "Could not write /home/.appdata/keyvault/vault.kvlt",
                            StatusTone::Warning,
                        );
                        self.state.sem_log.log_error(
                            ts,
                            NODE_BTN_SAVE_VAULT,
                            "vault.save",
                            "/home/.appdata/keyvault/vault.kvlt",
                            "write_failed",
                        );
                    }
                }
                Err(_) => {
                    self.state
                        .set_status("Vault encryption failed", StatusTone::Danger);
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_SAVE_VAULT,
                        "vault.save",
                        "vault.kvlt",
                        "encrypt_failed",
                    );
                }
            }
        }

        fn persist_locked_blob_to_disk(&mut self) {
            if self.state.locked_blob.is_empty() {
                return;
            }
            if !storage::save_vault_blob(&self.state.locked_blob) {
                self.state.set_status(
                    "Encrypted in memory (disk write unavailable)",
                    StatusTone::Warning,
                );
                self.state.sem_log.log_error(
                    now_ms(),
                    NODE_BTN_SAVE_VAULT,
                    "vault.save",
                    "/home/.appdata/keyvault/vault.kvlt",
                    "disk_write_unavailable",
                );
            }
        }

        fn handle_click(&mut self, client: &mut GuiClient, target: HitTarget, click_y: i32) -> bool {
            let ts = now_ms();
            match target {
                HitTarget::LockPassInput => {
                    self.state.focus = FocusField::UnlockPassphrase;
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_PASSPHRASE, "focus", "Master Passphrase");
                }
                HitTarget::LockUnlockBtn => {
                    let ok = self.state.unlock_vault(VISIBLE_ROWS);
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_UNLOCK, "unlock", "Master Passphrase");
                    if !ok {
                        self.state.sem_log.log_error(ts, NODE_LOCK_UNLOCK, "unlock", "Master Passphrase", "auth_failed");
                    }
                }
                HitTarget::CategoryTab(cat) => {
                    self.state.select_category(cat, VISIBLE_ROWS);
                    self.state.sem_log.log_human(ts, semantic::category_node_id(cat), "select", "Category", cat.label());
                }
                HitTarget::GeneratorTab => {
                    self.state.open_generator();
                    self.state.sem_log.log_human(ts, NODE_TAB_GENERATOR, "select", "Generator", "view=generator");
                }
                HitTarget::LockVaultBtn => {
                    self.mix_kernel_entropy();
                    self.state.lock_vault();
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_BTN_LOCK, "vault.lock", "Vault");
                }
                HitTarget::SearchClear => {
                    self.state.set_search_query(String::new(), VISIBLE_ROWS);
                    self.state.focus = FocusField::Search;
                    self.state.set_status("Search cleared", StatusTone::Neutral);
                    self.state.sem_log.log_human(ts, NODE_BTN_SEARCH_CLEAR, "click", "Clear Search", "");
                }
                HitTarget::SearchBox => {
                    self.state.focus = FocusField::Search;
                    self.state.sem_log.log_human(ts, NODE_INPUT_SEARCH, "focus", "Search", "");
                }
                HitTarget::ListScrollbar => {
                    let mid = (layout::LIST_SCROLLBAR.top + layout::LIST_SCROLLBAR.bottom) / 2;
                    let delta = if click_y < mid {
                        -(VISIBLE_ROWS as i32)
                    } else {
                        VISIBLE_ROWS as i32
                    };
                    self.state.scroll_list(delta, VISIBLE_ROWS);
                    self.state.sem_log.log_human(ts, NODE_LIST_ENTRIES, "scroll", "Credentials", &format!("offset={}", self.state.list_scroll));
                }
                HitTarget::EntryRow(slot) => {
                    let ids = self.state.filtered_ids();
                    if let Some(&id) = ids.get(self.state.list_scroll + slot) {
                        self.state.focus = FocusField::None;
                        self.state.select_by_id(id, VISIBLE_ROWS);
                        self.state.sem_log.log_human(ts, NODE_ROW_BASE + slot as u32, "select", "Entry", &format!("id={id}"));
                    }
                }
                HitTarget::NewEntryBtn => {
                    self.mix_kernel_entropy();
                    self.state.create_new_entry(VISIBLE_ROWS);
                    self.state.sem_log.log_human(ts, NODE_BTN_NEW_ENTRY, "click", "New Entry", "created");
                }
                HitTarget::SaveVaultBtn => {
                    self.save_vault_to_disk();
                }
                HitTarget::DeleteEntryBtn => {
                    self.state.delete_selected(VISIBLE_ROWS);
                    self.state.sem_log.log_human(ts, NODE_BTN_DELETE_ENTRY, "click", "Delete Entry", "deleted");
                }
                HitTarget::EntryCategoryBtn => {
                    self.state.cycle_selected_category(VISIBLE_ROWS);
                    self.state.sem_log.log_human(ts, NODE_BTN_ENTRY_CATEGORY, "click", "Category", "cycled");
                }
                HitTarget::InputTitle => {
                    self.state.focus = FocusField::Title;
                    self.state.sem_log.log_human(ts, NODE_INPUT_TITLE, "focus", "Entry Title", "");
                }
                HitTarget::InputUsername => {
                    self.state.focus = FocusField::Username;
                    self.state.sem_log.log_human(ts, NODE_INPUT_USERNAME, "focus", "Username", "");
                }
                HitTarget::CopyUserBtn => {
                    if let Some(u) = self.state.copy_selected_username() {
                        self.write_clipboard(client, &u);
                        self.state.sem_log.log_human(ts, NODE_BTN_COPY_USER, "click", "Copy User", "copied");
                    }
                }
                HitTarget::InputPassword => {
                    self.state.focus = FocusField::Password;
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_INPUT_PASSWORD, "focus", "Entry Password");
                }
                HitTarget::RevealBtn => {
                    self.state.toggle_reveal();
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_BTN_REVEAL, "toggle", "Reveal");
                }
                HitTarget::CopyPassBtn => {
                    if let Some(mut pw) = self.state.copy_selected_password() {
                        self.write_clipboard(client, &pw);
                        crate::crypto::zeroize_string(&mut pw);
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_BTN_COPY_PASS, "copy.pass", "Entry Password");
                    }
                }
                HitTarget::InputUrl => {
                    self.state.focus = FocusField::Url;
                    self.state.sem_log.log_human(ts, NODE_INPUT_URL, "focus", "URL", "");
                }
                HitTarget::InputNotes => {
                    self.state.focus = FocusField::Notes;
                    self.state.sem_log.log_human(ts, NODE_INPUT_NOTES, "focus", "Notes", "");
                }
                HitTarget::FillStrongBtn => {
                    self.mix_kernel_entropy();
                    self.state.fill_strong_password_for_selected();
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_BTN_FILL_STRONG, "fill.strong", "Entry Password");
                }
                HitTarget::GenMaskBtn => {
                    self.state.gen_toggle_mask();
                    self.state.sem_log.log_human(ts, NODE_GEN_BTN_MASK, "toggle", "Generator Mask", "");
                }
                HitTarget::GenLenDec => {
                    self.mix_kernel_entropy();
                    self.state.gen_adjust_length(-1);
                    self.state.sem_log.log_human(ts, NODE_GEN_LEN_DEC, "adjust", "Password Length", &format!("{}", self.state.gen_cfg.length));
                }
                HitTarget::GenLenInc => {
                    self.mix_kernel_entropy();
                    self.state.gen_adjust_length(1);
                    self.state.sem_log.log_human(ts, NODE_GEN_LEN_INC, "adjust", "Password Length", &format!("{}", self.state.gen_cfg.length));
                }
                HitTarget::GenChkUpper => {
                    self.mix_kernel_entropy();
                    self.state.gen_toggle_charset(GenCharset::Upper);
                    self.state.sem_log.log_human(ts, NODE_GEN_CHK_UPPER, "toggle", "Uppercase", "");
                }
                HitTarget::GenChkLower => {
                    self.mix_kernel_entropy();
                    self.state.gen_toggle_charset(GenCharset::Lower);
                    self.state.sem_log.log_human(ts, NODE_GEN_CHK_LOWER, "toggle", "Lowercase", "");
                }
                HitTarget::GenChkDigits => {
                    self.mix_kernel_entropy();
                    self.state.gen_toggle_charset(GenCharset::Digits);
                    self.state.sem_log.log_human(ts, NODE_GEN_CHK_DIGITS, "toggle", "Digits", "");
                }
                HitTarget::GenChkSymbols => {
                    self.mix_kernel_entropy();
                    self.state.gen_toggle_charset(GenCharset::Symbols);
                    self.state.sem_log.log_human(ts, NODE_GEN_CHK_SYMBOLS, "toggle", "Symbols", "");
                }
                HitTarget::GenRegenerate => {
                    self.mix_kernel_entropy();
                    self.state.gen_regenerate();
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_GEN_REGENERATE, "gen.regenerate", "Generated Password");
                }
                HitTarget::GenCopy => {
                    if let Some(mut pw) = self.state.gen_copy_password() {
                        self.write_clipboard(client, &pw);
                        crate::crypto::zeroize_string(&mut pw);
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_GEN_COPY, "gen.copy", "Generated Password");
                    }
                }
                HitTarget::GenUseInEntry => {
                    self.state.gen_apply_to_selected();
                    self.state.sem_log.log_secret(ts, LogActor::Human, NODE_GEN_USE_ENTRY, "gen.apply", "Entry Password");
                }
            }
            true
        }

        fn handle_key(&mut self, client: &mut GuiClient, vk: u16, mods: u32, input: u32) -> bool {
            let ts = now_ms();
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if self.state.locked {
                match vk {
                    VK_RETURN => {
                        let ok = self.state.unlock_vault(VISIBLE_ROWS);
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_UNLOCK, "key.unlock", "Master Passphrase");
                        if !ok {
                            self.state.sem_log.log_error(ts, NODE_LOCK_UNLOCK, "key.unlock", "Master Passphrase", "auth_failed");
                        }
                        return true;
                    }
                    VK_BACK => {
                        let ok = self.state.backspace_focused(VISIBLE_ROWS);
                        if ok {
                            self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_PASSPHRASE, "key.edit", "Master Passphrase");
                        }
                        return ok;
                    }
                    VK_ESCAPE => {
                        self.state.set_unlock_input(String::new());
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_PASSPHRASE, "key.clear", "Master Passphrase");
                        return true;
                    }
                    _ => {}
                }
                if !ctrl && !alt {
                    if let Some(ch) = decode_printable(vk, mods, input) {
                        self.state.focus = FocusField::UnlockPassphrase;
                        let ok = self.state.push_char_to_focused(ch, VISIBLE_ROWS);
                        if ok {
                            self.state.sem_log.log_secret(ts, LogActor::Human, NODE_LOCK_PASSPHRASE, "key.type", "Master Passphrase");
                        }
                        return ok;
                    }
                }
                return false;
            }

            if ctrl {
                match vk {
                    0x53 => {
                        // Ctrl+S: encrypt & save vault
                        self.save_vault_to_disk();
                        return true;
                    }
                    0x4C => {
                        // Ctrl+L: lock vault immediately
                        self.mix_kernel_entropy();
                        self.state.lock_vault();
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_BTN_LOCK, "key.shortcut", "Ctrl+L");
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N: new entry
                        self.mix_kernel_entropy();
                        self.state.create_new_entry(VISIBLE_ROWS);
                        self.state.sem_log.log_human(ts, NODE_BTN_NEW_ENTRY, "key.shortcut", "Ctrl+N", "new entry");
                        return true;
                    }
                    0x46 => {
                        // Ctrl+F: focus search
                        self.state.view = ActiveView::Vault;
                        self.state.focus = FocusField::Search;
                        self.state.sem_log.log_human(ts, NODE_INPUT_SEARCH, "key.shortcut", "Ctrl+F", "focus search");
                        return true;
                    }
                    0x47 => {
                        // Ctrl+G: open password generator
                        self.state.open_generator();
                        self.state.sem_log.log_human(ts, NODE_TAB_GENERATOR, "key.shortcut", "Ctrl+G", "open generator");
                        return true;
                    }
                    0x52 if self.state.view == ActiveView::Generator => {
                        // Ctrl+R: regenerate password
                        self.mix_kernel_entropy();
                        self.state.gen_regenerate();
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_GEN_REGENERATE, "key.shortcut", "Ctrl+R");
                        return true;
                    }
                    _ => return false,
                }
            }

            if alt {
                return false;
            }

            match vk {
                VK_ESCAPE => {
                    if self.state.focus == FocusField::Search && !self.state.search_query.is_empty()
                    {
                        self.state.set_search_query(String::new(), VISIBLE_ROWS);
                        self.state.sem_log.log_human(ts, NODE_INPUT_SEARCH, "key.clear", "Search", "");
                        return true;
                    }
                    if self.state.focus != FocusField::None {
                        self.state.focus = FocusField::None;
                        return true;
                    }
                    return false;
                }
                VK_TAB if self.state.view == ActiveView::Vault && self.state.selected_entry().is_some() => {
                    self.state.focus = if shift {
                        self.state.focus.prev_inspector()
                    } else {
                        self.state.focus.next_inspector()
                    };
                    return true;
                }
                VK_RETURN if self.state.focus == FocusField::Notes => {
                    return self.state.push_char_to_focused('\n', VISIBLE_ROWS);
                }
                VK_BACK => {
                    let is_pw = self.state.focus == FocusField::Password;
                    let ok = self.state.backspace_focused(VISIBLE_ROWS);
                    if ok && is_pw {
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_INPUT_PASSWORD, "key.edit", "Entry Password");
                    }
                    return ok;
                }
                VK_UP if self.state.view == ActiveView::Vault && self.state.focus == FocusField::None => {
                    let ok = self.state.move_selection(-1, VISIBLE_ROWS);
                    if ok {
                        self.state.sem_log.log_human(ts, NODE_LIST_ENTRIES, "key.nav", "Up", "");
                    }
                    return ok;
                }
                VK_DOWN if self.state.view == ActiveView::Vault && self.state.focus == FocusField::None => {
                    let ok = self.state.move_selection(1, VISIBLE_ROWS);
                    if ok {
                        self.state.sem_log.log_human(ts, NODE_LIST_ENTRIES, "key.nav", "Down", "");
                    }
                    return ok;
                }
                VK_DELETE if self.state.view == ActiveView::Vault && self.state.focus == FocusField::None => {
                    let ok = self.state.delete_selected(VISIBLE_ROWS);
                    if ok {
                        self.state.sem_log.log_human(ts, NODE_BTN_DELETE_ENTRY, "key.shortcut", "Delete", "deleted");
                    }
                    return ok;
                }
                _ => {}
            }

            if let Some(ch) = decode_printable(vk, mods, input) {
                if self.state.focus != FocusField::None {
                    let is_pw = self.state.focus == FocusField::Password;
                    let ok = self.state.push_char_to_focused(ch, VISIBLE_ROWS);
                    if ok && is_pw {
                        self.state.sem_log.log_secret(ts, LogActor::Human, NODE_INPUT_PASSWORD, "key.type", "Entry Password");
                    }
                    return ok;
                }
                // Typing with no field focused filters live in Search when in Vault view.
                if self.state.view == ActiveView::Vault {
                    self.state.focus = FocusField::Search;
                    return self.state.push_char_to_focused(ch, VISIBLE_ROWS);
                }
            }
            let _ = client;
            false
        }

        fn apply_semantic_effect(&mut self, client: &mut GuiClient, effect: SemanticEffect) {
            let ts = now_ms();
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::CopyToClipboard(mut payload) => {
                    self.write_clipboard(client, &payload);
                    crate::crypto::zeroize_string(&mut payload);
                }
                SemanticEffect::SaveVaultToDisk => {
                    self.persist_locked_blob_to_disk();
                }
                SemanticEffect::ExportEncryptedBackup(blob) => {
                    if storage::write_export_file(storage::BACKUP_EXPORT_PATH, &blob) {
                        self.state.set_status(
                            format!("Exported encrypted backup to {}", storage::BACKUP_EXPORT_PATH),
                            StatusTone::Success,
                        );
                    } else {
                        self.state.set_status(
                            "Could not write encrypted backup file",
                            StatusTone::Warning,
                        );
                        self.state.sem_log.log_error(
                            ts,
                            NID_APP_CTL,
                            "vault.export",
                            storage::BACKUP_EXPORT_PATH,
                            "write_failed",
                        );
                    }
                }
                SemanticEffect::ExportAuditReport(report) => {
                    if storage::write_export_file(storage::AUDIT_EXPORT_PATH, report.as_bytes()) {
                        self.state.set_status(
                            format!("Exported zero-leak audit to {}", storage::AUDIT_EXPORT_PATH),
                            StatusTone::Success,
                        );
                    } else {
                        self.state.set_status(
                            "Could not write audit report file",
                            StatusTone::Warning,
                        );
                        self.state.sem_log.log_error(
                            ts,
                            NID_APP_CTL,
                            "vault.export_audit",
                            storage::AUDIT_EXPORT_PATH,
                            "write_failed",
                        );
                    }
                }
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            self.last_win_pos = (win.x, win.y);
            semantic::build_semantic_tree(&self.state).commit_if_changed(
                client,
                win,
                &mut self.semantic_hash,
            );
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.state, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }
    }

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "KeyVault Password Manager",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = KeyVaultApp::new();
        app.draw(&mut client, &mut win, &font);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.ptr = PointerState::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(&mut client, k.vk, k.modifiers, k.input);
                    }
                    UiEvent::SemanticAct(act) => {
                        app.mix_kernel_entropy();
                        let ts_ms = now_ms();
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &app.state,
                            act.node_id,
                            arg_str,
                        );
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("keyvault"),
                        );
                        let mut pending_effect = SemanticEffect::None;
                        let handled = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts_ms,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, effect) =
                                    semantic::handle_semantic_act(&mut app.state, nid, action);
                                if outcome == SemanticOutcome::Ok {
                                    pending_effect = effect;
                                }
                                outcome
                            },
                        );
                        let domain_log = core::mem::replace(&mut app.state.sem_log, log);
                        semantic::merge_semantic_log(&mut app.state.sem_log, &domain_log);
                        if handled {
                            app.apply_semantic_effect(&mut client, pending_effect);
                            app.draw(&mut client, &mut win, &font);
                            redraw = false;
                        }
                        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = layout::hit_test(&app.state, p.x, p.y);
                            app.ptr.hover = hit;
                            app.ptr.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = layout::hit_test(&app.state, p.x, p.y);
                                if app.ptr.hover != hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                let cur = layout::hit_test(&app.state, p.x, p.y);
                                app.ptr.hover = cur;
                                if cur == Some(target) {
                                    redraw |= app.handle_click(&mut client, target, p.y);
                                } else {
                                    redraw = true;
                                }
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if !app.state.locked
                                && app.state.view == ActiveView::Vault
                                && layout::LIST_PANEL.contains_point(p.x, p.y)
                            {
                                let step = if p.wheel > 0 { -1 } else if p.wheel < 0 { 1 } else { 0 };
                                if step != 0 && app.state.scroll_list(step, VISIBLE_ROWS) {
                                    app.state.sem_log.log_human(
                                        now_ms(),
                                        NODE_LIST_ENTRIES,
                                        "wheel.scroll",
                                        "Credentials",
                                        &format!("offset={}", app.state.list_scroll),
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::VaultState::new_demo([0x77u8; 32]);
        println!("{}", semantic::schema_json(&st));
    }
}
