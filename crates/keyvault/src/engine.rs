#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! Pure `no_std + alloc` state machine & vault codec for KeyVault Password Manager.
//! Compiles on both host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::crypto::{
    self, decrypt_vault, encrypt_vault, estimate_password_entropy, generate_password, sha256,
    zeroize_bytes, zeroize_string, CryptoError, GenConfig, Strength, DEFAULT_PBKDF2_ITERS,
    MAX_GEN_LEN, MIN_GEN_LEN,
};

/// Monotonic millisecond clock usable on both FreeModOS (`target_os = "none"`) and host tests.
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub const DEFAULT_DEMO_PASSPHRASE: &str = "freemodos";
pub const PAYLOAD_MAGIC: &[u8; 4] = b"KVP1";
pub const MAX_ENTRIES: usize = 256;
pub const MAX_FIELD_LEN: usize = 160;
pub const MAX_NOTES_LEN: usize = 1024;
pub const MAX_SEARCH_LEN: usize = 64;
pub const MAX_PASS_LEN: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Logins,
    Developer,
    Network,
    Notes,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::All,
        Category::Logins,
        Category::Developer,
        Category::Network,
        Category::Notes,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Category::All => "All Items",
            Category::Logins => "Logins",
            Category::Developer => "Developer",
            Category::Network => "Network",
            Category::Notes => "Notes",
        }
    }

    pub const fn matches(self, entry_cat: EntryCategory) -> bool {
        match self {
            Category::All => true,
            Category::Logins => matches!(entry_cat, EntryCategory::Logins),
            Category::Developer => matches!(entry_cat, EntryCategory::Developer),
            Category::Network => matches!(entry_cat, EntryCategory::Network),
            Category::Notes => matches!(entry_cat, EntryCategory::Notes),
        }
    }

    pub const fn default_entry_category(self) -> EntryCategory {
        match self {
            Category::All | Category::Logins => EntryCategory::Logins,
            Category::Developer => EntryCategory::Developer,
            Category::Network => EntryCategory::Network,
            Category::Notes => EntryCategory::Notes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryCategory {
    Logins = 0,
    Developer = 1,
    Network = 2,
    Notes = 3,
}

impl EntryCategory {
    pub const fn label(self) -> &'static str {
        match self {
            EntryCategory::Logins => "Logins",
            EntryCategory::Developer => "Developer",
            EntryCategory::Network => "Network",
            EntryCategory::Notes => "Notes",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            EntryCategory::Logins => "LOGIN",
            EntryCategory::Developer => "DEV",
            EntryCategory::Network => "NET",
            EntryCategory::Notes => "NOTE",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            EntryCategory::Logins => EntryCategory::Developer,
            EntryCategory::Developer => EntryCategory::Network,
            EntryCategory::Network => EntryCategory::Notes,
            EntryCategory::Notes => EntryCategory::Logins,
        }
    }

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(EntryCategory::Logins),
            1 => Some(EntryCategory::Developer),
            2 => Some(EntryCategory::Network),
            3 => Some(EntryCategory::Notes),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveView {
    Vault,
    Generator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    Title,
    Username,
    Password,
    Url,
    Notes,
    UnlockPassphrase,
}

impl FocusField {
    pub const fn next_inspector(self) -> Self {
        match self {
            FocusField::Title => FocusField::Username,
            FocusField::Username => FocusField::Password,
            FocusField::Password => FocusField::Url,
            FocusField::Url => FocusField::Notes,
            FocusField::Notes => FocusField::Title,
            _ => FocusField::Title,
        }
    }

    pub const fn prev_inspector(self) -> Self {
        match self {
            FocusField::Title => FocusField::Notes,
            FocusField::Username => FocusField::Title,
            FocusField::Password => FocusField::Username,
            FocusField::Url => FocusField::Password,
            FocusField::Notes => FocusField::Url,
            _ => FocusField::Notes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultEntry {
    pub id: u64,
    pub title: String,
    pub category: EntryCategory,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    pub is_demo: bool,
}

impl VaultEntry {
    pub fn strength(&self) -> (u32, Strength) {
        let bits = estimate_password_entropy(&self.password);
        (bits, Strength::from_bits(bits))
    }
}

pub struct VaultState {
    pub entries: Vec<VaultEntry>,
    pub next_id: u64,
    pub category: Category,
    pub view: ActiveView,
    pub search_query: String,
    pub selected_id: Option<u64>,
    pub list_scroll: usize,
    pub focus: FocusField,
    pub reveal_password: bool,
    pub locked: bool,
    pub master_passphrase: String,
    pub unlock_input: String,
    pub unlock_error: Option<String>,
    pub locked_blob: Vec<u8>,
    pub pbkdf2_iters: u32,
    pub dirty: bool,
    pub saved_to_disk: bool,
    pub gen_cfg: GenConfig,
    pub gen_password: String,
    pub gen_masked: bool,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub sem_log: SemanticLogger,
    rng_state: [u8; 32],
    rng_counter: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultAuditSummary {
    pub total: usize,
    pub strong: usize,
    pub fair: usize,
    pub weak: usize,
    pub empty: usize,
    pub reused: usize,
    pub report_text: String,
}

impl VaultState {
    /// Launch directly into a clean unlocked Demo/Personal Vault (zero first-run modal blocker).
    pub fn new_demo(initial_entropy: [u8; 32]) -> Self {
        let entries = demo_entries();
        let selected_id = entries.first().map(|e| e.id);
        let mut sem_log = SemanticLogger::new("keyvault");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "keyvault",
            "mode=demo unlocked entries=4",
        );
        let mut state = Self {
            entries,
            next_id: 5,
            category: Category::All,
            view: ActiveView::Vault,
            search_query: String::new(),
            selected_id,
            list_scroll: 0,
            focus: FocusField::None,
            reveal_password: false,
            locked: false,
            master_passphrase: String::from(DEFAULT_DEMO_PASSPHRASE),
            unlock_input: String::new(),
            unlock_error: None,
            locked_blob: Vec::new(),
            pbkdf2_iters: DEFAULT_PBKDF2_ITERS,
            dirty: false,
            saved_to_disk: false,
            gen_cfg: GenConfig::default(),
            gen_password: String::new(),
            gen_masked: false,
            status_msg: String::from("Unlocked Demo Vault · 4 demo entries ready"),
            status_tone: StatusTone::Success,
            sem_log,
            rng_state: initial_entropy,
            rng_counter: 1,
        };
        let seed = state.next_random_32();
        state.gen_password = generate_password(&state.gen_cfg, &seed);
        state
    }

    /// Initialize from an existing encrypted `KVLT0001` file on disk.
    /// Attempts transparent unlock with the default demo passphrase first (zero modal blocker
    /// for saved demo vaults); if the vault uses a custom master passphrase, opens cleanly on
    /// the Lock Screen holding the authenticated ciphertext.
    pub fn from_disk_or_demo(disk_blob: Option<Vec<u8>>, initial_entropy: [u8; 32]) -> Self {
        let Some(blob) = disk_blob else {
            return Self::new_demo(initial_entropy);
        };
        let Some((iters, _)) = crypto::inspect_vault_header(&blob) else {
            let mut st = Self::new_demo(initial_entropy);
            st.set_status(
                "Corrupted vault file ignored — loaded clean Demo Vault",
                StatusTone::Warning,
            );
            st.sem_log.log_error(
                now_ms(),
                0,
                "vault.load",
                "/home/.appdata/keyvault/vault.kvlt",
                "corrupted header, fell back to demo",
            );
            return st;
        };

        if let Ok(mut plain) = decrypt_vault(&blob, DEFAULT_DEMO_PASSPHRASE.as_bytes()) {
            let parsed = deserialize_entries(&plain);
            zeroize_bytes(&mut plain);
            if let Some((next_id, entries)) = parsed {
                let selected_id = entries.first().map(|e| e.id);
                let count = entries.len();
                let mut sem_log = SemanticLogger::new("keyvault");
                let ts = now_ms();
                sem_log.log_file(
                    ts,
                    LogActor::App,
                    "vault.load",
                    "/home/.appdata/keyvault/vault.kvlt",
                    &format!("decrypted {count} entries"),
                );
                sem_log.record(
                    ts,
                    NID_APP_CTL,
                    0,
                    LogKind::Lifecycle,
                    LogLevel::Info,
                    LogActor::App,
                    false,
                    true,
                    "app.start",
                    "keyvault",
                    &format!("mode=disk unlocked entries={count}"),
                );
                let mut state = Self {
                    entries,
                    next_id,
                    category: Category::All,
                    view: ActiveView::Vault,
                    search_query: String::new(),
                    selected_id,
                    list_scroll: 0,
                    focus: FocusField::None,
                    reveal_password: false,
                    locked: false,
                    master_passphrase: String::from(DEFAULT_DEMO_PASSPHRASE),
                    unlock_input: String::new(),
                    unlock_error: None,
                    locked_blob: blob,
                    pbkdf2_iters: iters,
                    dirty: false,
                    saved_to_disk: true,
                    gen_cfg: GenConfig::default(),
                    gen_password: String::new(),
                    gen_masked: false,
                    status_msg: format!(
                        "Loaded & decrypted {count} entr{} from vault.kvlt",
                        if count == 1 { "y" } else { "ies" }
                    ),
                    status_tone: StatusTone::Success,
                    sem_log,
                    rng_state: initial_entropy,
                    rng_counter: 1,
                };
                let seed = state.next_random_32();
                state.gen_password = generate_password(&state.gen_cfg, &seed);
                return state;
            }
        }

        // Valid KVLT0001 header protected by a non-default passphrase: open locked.
        let mut sem_log = SemanticLogger::new("keyvault");
        let ts = now_ms();
        sem_log.log_file(
            ts,
            LogActor::App,
            "vault.load",
            "/home/.appdata/keyvault/vault.kvlt",
            "encrypted vault awaiting unlock",
        );
        sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "keyvault",
            "mode=disk locked",
        );
        let mut state = Self {
            entries: Vec::new(),
            next_id: 1,
            category: Category::All,
            view: ActiveView::Vault,
            search_query: String::new(),
            selected_id: None,
            list_scroll: 0,
            focus: FocusField::UnlockPassphrase,
            reveal_password: false,
            locked: true,
            master_passphrase: String::new(),
            unlock_input: String::new(),
            unlock_error: None,
            locked_blob: blob,
            pbkdf2_iters: iters,
            dirty: false,
            saved_to_disk: true,
            gen_cfg: GenConfig::default(),
            gen_password: String::new(),
            gen_masked: false,
            status_msg: String::from("Encrypted vault found — enter master passphrase to unlock"),
            status_tone: StatusTone::Neutral,
            sem_log,
            rng_state: initial_entropy,
            rng_counter: 1,
        };
        let seed = state.next_random_32();
        state.gen_password = generate_password(&state.gen_cfg, &seed);
        state
    }

    pub fn reseed(&mut self, fresh_entropy: [u8; 32]) {
        let mut mix = [0u8; 72];
        mix[..32].copy_from_slice(&self.rng_state);
        mix[32..64].copy_from_slice(&fresh_entropy);
        mix[64..72].copy_from_slice(&self.rng_counter.to_le_bytes());
        self.rng_state = sha256(&mix);
        self.rng_counter = self.rng_counter.wrapping_add(1);
        zeroize_bytes(&mut mix);
    }

    pub fn next_random_32(&mut self) -> [u8; 32] {
        let mut inp = [0u8; 40];
        inp[..32].copy_from_slice(&self.rng_state);
        inp[32..40].copy_from_slice(&self.rng_counter.to_le_bytes());
        let out = sha256(&inp);
        self.rng_counter = self.rng_counter.wrapping_add(1);
        // Forward-secure ratchet
        inp[..32].copy_from_slice(&out);
        inp[32..40].copy_from_slice(&self.rng_counter.to_le_bytes());
        self.rng_state = sha256(&inp);
        zeroize_bytes(&mut inp);
        out
    }

    pub fn set_status(&mut self, msg: impl Into<String>, tone: StatusTone) {
        self.status_msg = msg.into();
        self.status_tone = tone;
    }

    pub fn count_for_category(&self, cat: Category) -> usize {
        self.entries.iter().filter(|e| cat.matches(e.category)).count()
    }

    pub fn filtered_ids(&self) -> Vec<u64> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for e in &self.entries {
            if !self.category.matches(e.category) {
                continue;
            }
            if !q.is_empty() {
                let hit = contains_ascii_ci(&e.title, &q)
                    || contains_ascii_ci(&e.username, &q)
                    || contains_ascii_ci(&e.url, &q)
                    || contains_ascii_ci(&e.notes, &q)
                    || contains_ascii_ci(e.category.label(), &q);
                if !hit {
                    continue;
                }
            }
            out.push(e.id);
        }
        out
    }

    pub fn entry_by_id(&self, id: u64) -> Option<&VaultEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn selected_entry(&self) -> Option<&VaultEntry> {
        let id = self.selected_id?;
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn selected_entry_mut(&mut self) -> Option<&mut VaultEntry> {
        let id = self.selected_id?;
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn ensure_valid_selection(&mut self, visible_rows: usize) {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            self.selected_id = None;
            self.list_scroll = 0;
            self.reveal_password = false;
            return;
        }
        let pos = match self.selected_id.and_then(|sid| ids.iter().position(|&id| id == sid)) {
            Some(p) => p,
            None => {
                self.selected_id = Some(ids[0]);
                self.reveal_password = false;
                0
            }
        };
        let max_scroll = ids.len().saturating_sub(visible_rows);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
        if pos < self.list_scroll {
            self.list_scroll = pos;
        } else if visible_rows > 0 && pos >= self.list_scroll + visible_rows {
            self.list_scroll = pos + 1 - visible_rows;
        }
    }

    pub fn select_category(&mut self, cat: Category, visible_rows: usize) {
        self.view = ActiveView::Vault;
        self.category = cat;
        self.reveal_password = false;
        self.list_scroll = 0;
        if self.focus != FocusField::Search {
            self.focus = FocusField::None;
        }
        self.ensure_valid_selection(visible_rows);
        let count = self.filtered_ids().len();
        self.set_status(
            format!("{} ({} item{})", cat.label(), count, plural_s(count)),
            StatusTone::Neutral,
        );
    }

    pub fn open_generator(&mut self) {
        self.view = ActiveView::Generator;
        self.reveal_password = false;
        self.focus = FocusField::None;
        self.set_status("Password Generator ready", StatusTone::Neutral);
    }

    pub fn select_by_id(&mut self, id: u64, visible_rows: usize) -> bool {
        if !self.entries.iter().any(|e| e.id == id) {
            return false;
        }
        if self.selected_id != Some(id) {
            self.selected_id = Some(id);
            self.reveal_password = false;
        }
        self.view = ActiveView::Vault;
        self.ensure_valid_selection(visible_rows);
        if let Some(title) = self.selected_entry().map(|e| e.title.clone()) {
            self.set_status(format!("Selected {title}"), StatusTone::Neutral);
        }
        true
    }

    pub fn move_selection(&mut self, delta: i32, visible_rows: usize) -> bool {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            return false;
        }
        let cur = self
            .selected_id
            .and_then(|sid| ids.iter().position(|&id| id == sid))
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, ids.len() as i32 - 1) as usize;
        let next_id = ids[next];
        if self.selected_id != Some(next_id) {
            self.selected_id = Some(next_id);
            self.reveal_password = false;
            self.ensure_valid_selection(visible_rows);
            return true;
        }
        false
    }

    pub fn scroll_list(&mut self, delta: i32, visible_rows: usize) -> bool {
        let total = self.filtered_ids().len();
        let max_scroll = total.saturating_sub(visible_rows) as i32;
        let next = (self.list_scroll as i32 + delta).clamp(0, max_scroll) as usize;
        if next != self.list_scroll {
            self.list_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn set_search_query(&mut self, mut query: String, visible_rows: usize) {
        truncate_chars(&mut query, MAX_SEARCH_LEN);
        self.search_query = query;
        self.list_scroll = 0;
        self.ensure_valid_selection(visible_rows);
    }

    pub fn create_new_entry(&mut self, visible_rows: usize) -> Option<u64> {
        if self.entries.len() >= MAX_ENTRIES {
            self.set_status("Vault limit reached (256 entries)", StatusTone::Warning);
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let cat = self.category.default_entry_category();
        let seed = self.next_random_32();
        let pw = generate_password(&self.gen_cfg, &seed);
        let entry = VaultEntry {
            id,
            title: format!("New Entry #{id}"),
            category: cat,
            username: String::new(),
            password: pw,
            url: String::from("https://"),
            notes: String::new(),
            is_demo: false,
        };
        self.entries.insert(0, entry);
        self.view = ActiveView::Vault;
        self.search_query.clear();
        self.selected_id = Some(id);
        self.reveal_password = false;
        self.focus = FocusField::Title;
        self.dirty = true;
        self.ensure_valid_selection(visible_rows);
        self.set_status(
            format!("Created New Entry #{id} with generated strong password"),
            StatusTone::Success,
        );
        Some(id)
    }

    pub fn delete_selected(&mut self, visible_rows: usize) -> bool {
        let Some(sid) = self.selected_id else {
            return false;
        };
        let Some(idx) = self.entries.iter().position(|e| e.id == sid) else {
            return false;
        };
        let mut removed = self.entries.remove(idx);
        let title = removed.title.clone();
        zeroize_string(&mut removed.password);
        self.reveal_password = false;
        self.dirty = true;
        self.focus = FocusField::None;
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Deleted '{title}' (unsaved)"), StatusTone::Warning);
        true
    }

    pub fn cycle_selected_category(&mut self, visible_rows: usize) -> bool {
        let Some(entry) = self.selected_entry_mut() else {
            return false;
        };
        entry.category = entry.category.next();
        let label = entry.category.label();
        self.dirty = true;
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Moved entry to {label}"), StatusTone::Neutral);
        true
    }

    pub fn toggle_reveal(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.reveal_password = !self.reveal_password;
        self.set_status(
            if self.reveal_password {
                "Password revealed on screen (still redacted in OS semantic tree)"
            } else {
                "Password masked"
            },
            StatusTone::Neutral,
        );
        true
    }

    pub fn set_selected_title(&mut self, mut val: String) -> bool {
        truncate_chars(&mut val, MAX_FIELD_LEN);
        let Some(e) = self.selected_entry_mut() else {
            return false;
        };
        e.title = val;
        e.is_demo = false;
        self.dirty = true;
        true
    }

    pub fn set_selected_username(&mut self, mut val: String) -> bool {
        truncate_chars(&mut val, MAX_FIELD_LEN);
        let Some(e) = self.selected_entry_mut() else {
            return false;
        };
        e.username = val;
        e.is_demo = false;
        self.dirty = true;
        true
    }

    pub fn set_selected_password(&mut self, mut val: String) -> bool {
        truncate_chars(&mut val, MAX_PASS_LEN);
        let Some(e) = self.selected_entry_mut() else {
            return false;
        };
        zeroize_string(&mut e.password);
        e.password = val;
        e.is_demo = false;
        self.dirty = true;
        self.set_status("Entry password updated (unsaved)", StatusTone::Neutral);
        true
    }

    pub fn set_selected_url(&mut self, mut val: String) -> bool {
        truncate_chars(&mut val, MAX_FIELD_LEN);
        let Some(e) = self.selected_entry_mut() else {
            return false;
        };
        e.url = val;
        e.is_demo = false;
        self.dirty = true;
        true
    }

    pub fn set_selected_notes(&mut self, mut val: String) -> bool {
        truncate_chars(&mut val, MAX_NOTES_LEN);
        let Some(e) = self.selected_entry_mut() else {
            return false;
        };
        e.notes = val;
        self.dirty = true;
        true
    }

    pub fn copy_selected_username(&mut self) -> Option<String> {
        let (title, user) = {
            let e = self.selected_entry()?;
            (e.title.clone(), e.username.clone())
        };
        if user.is_empty() {
            self.set_status("Username is empty", StatusTone::Warning);
            return None;
        }
        self.set_status(format!("Copied username for {title}"), StatusTone::Success);
        Some(user)
    }

    pub fn copy_selected_password(&mut self) -> Option<String> {
        let (title, pass) = {
            let e = self.selected_entry()?;
            (e.title.clone(), e.password.clone())
        };
        if pass.is_empty() {
            self.set_status("Password is empty", StatusTone::Warning);
            return None;
        }
        // SECURITY: status message NEVER includes any password characters!
        self.set_status(
            format!("Copied password for {title} to clipboard"),
            StatusTone::Success,
        );
        Some(pass)
    }

    pub fn fill_strong_password_for_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        let seed = self.next_random_32();
        let pw = generate_password(&self.gen_cfg, &seed);
        let bits = estimate_password_entropy(&pw);
        if let Some(e) = self.selected_entry_mut() {
            zeroize_string(&mut e.password);
            e.password = pw;
            e.is_demo = false;
        }
        self.dirty = true;
        self.set_status(
            format!("Generated fresh strong password ({bits} bits) for entry"),
            StatusTone::Success,
        );
        true
    }

    // --- Generator controls ---

    pub fn gen_regenerate(&mut self) {
        let seed = self.next_random_32();
        zeroize_string(&mut self.gen_password);
        self.gen_password = generate_password(&self.gen_cfg, &seed);
        let bits = self.gen_cfg.entropy_bits();
        self.set_status(
            format!(
                "Generated {} char password ({bits} bits · {})",
                self.gen_cfg.length,
                Strength::from_bits(bits).label()
            ),
            StatusTone::Success,
        );
    }

    pub fn gen_set_length(&mut self, len: usize) {
        let clamped = len.clamp(MIN_GEN_LEN, MAX_GEN_LEN);
        if clamped != self.gen_cfg.length {
            self.gen_cfg.length = clamped;
            self.gen_regenerate();
        }
    }

    pub fn gen_set_charset(&mut self, which: GenCharset, enabled: bool) -> bool {
        let current = match which {
            GenCharset::Upper => self.gen_cfg.uppercase,
            GenCharset::Lower => self.gen_cfg.lowercase,
            GenCharset::Digits => self.gen_cfg.digits,
            GenCharset::Symbols => self.gen_cfg.symbols,
        };
        if current == enabled {
            return true;
        }
        self.gen_toggle_charset(which)
    }

    pub fn set_selected_category(&mut self, cat: EntryCategory, visible_rows: usize) -> bool {
        let Some(entry) = self.selected_entry_mut() else {
            return false;
        };
        entry.category = cat;
        self.dirty = true;
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Moved entry to {}", cat.label()), StatusTone::Neutral);
        true
    }

    /// Update the master passphrase (only while unlocked), zeroizing the previous secret.
    /// SECURITY: NEVER logs or displays any passphrase characters!
    pub fn set_master_passphrase(&mut self, mut next_pass: String) -> bool {
        if self.locked || next_pass.is_empty() {
            zeroize_string(&mut next_pass);
            return false;
        }
        truncate_chars(&mut next_pass, MAX_PASS_LEN);
        zeroize_string(&mut self.master_passphrase);
        self.master_passphrase = next_pass;
        self.dirty = true;
        self.set_status(
            "Master passphrase rotated (save vault to persist)",
            StatusTone::Success,
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            NID_APP_CTL,
            "vault.master",
            "Master Passphrase",
        );
        true
    }

    /// Run a strictly zero-leak password hygiene audit across all entries.
    /// Uses SHA-256 digests to detect reused passwords so NO plaintext password EVER
    /// enters the audit report or status text!
    pub fn audit_vault(&mut self) -> VaultAuditSummary {
        let mut strong = 0usize;
        let mut fair = 0usize;
        let mut weak = 0usize;
        let mut empty = 0usize;
        let mut hashes: Vec<[u8; 32]> = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            hashes.push(sha256(e.password.as_bytes()));
        }
        let mut reused = 0usize;
        let mut report = String::from("KeyVault Security Audit Report (Zero-Leak / No Passwords)\n");
        report.push_str("=========================================================\n");
        for (i, e) in self.entries.iter().enumerate() {
            let is_empty = e.password.is_empty();
            let (bits, st) = e.strength();
            let dup_count = if is_empty {
                0
            } else {
                hashes.iter().filter(|h| **h == hashes[i]).count()
            };
            let is_reused = dup_count > 1;
            if is_reused {
                reused += 1;
            }
            if is_empty {
                empty += 1;
            } else {
                match st {
                    Strength::Weak => weak += 1,
                    Strength::Fair => fair += 1,
                    Strength::Strong | Strength::VeryStrong => strong += 1,
                }
            }
            let title = if e.title.is_empty() { "(Untitled)" } else { &e.title };
            report.push_str(&format!(
                "- [{}] {} ({}) : {} bits [{}]{}\n",
                e.category.short_tag(),
                title,
                e.id,
                bits,
                if is_empty { "Empty" } else { st.label() },
                if is_reused { " REUSED" } else { "" }
            ));
        }
        let total = self.entries.len();
        let summary_line = format!(
            "Audit: {total} items | {strong} strong | {fair} fair | {weak} weak | {empty} empty | {reused} reused"
        );
        report.push_str(&format!("\n{summary_line}\n"));
        let tone = if weak > 0 || empty > 0 || reused > 0 {
            StatusTone::Warning
        } else {
            StatusTone::Success
        };
        self.set_status(summary_line, tone);
        VaultAuditSummary {
            total,
            strong,
            fair,
            weak,
            empty,
            reused,
            report_text: report,
        }
    }

    pub fn gen_adjust_length(&mut self, delta: i32) {
        let next = (self.gen_cfg.length as i32 + delta).clamp(MIN_GEN_LEN as i32, MAX_GEN_LEN as i32)
            as usize;
        if next != self.gen_cfg.length {
            self.gen_cfg.length = next;
            self.gen_regenerate();
        }
    }

    pub fn gen_toggle_charset(&mut self, which: GenCharset) -> bool {
        let current = match which {
            GenCharset::Upper => self.gen_cfg.uppercase,
            GenCharset::Lower => self.gen_cfg.lowercase,
            GenCharset::Digits => self.gen_cfg.digits,
            GenCharset::Symbols => self.gen_cfg.symbols,
        };
        if current && self.gen_cfg.enabled_class_count() <= 1 {
            self.set_status("At least one character set must remain enabled", StatusTone::Warning);
            return false;
        }
        match which {
            GenCharset::Upper => self.gen_cfg.uppercase = !self.gen_cfg.uppercase,
            GenCharset::Lower => self.gen_cfg.lowercase = !self.gen_cfg.lowercase,
            GenCharset::Digits => self.gen_cfg.digits = !self.gen_cfg.digits,
            GenCharset::Symbols => self.gen_cfg.symbols = !self.gen_cfg.symbols,
        }
        self.gen_regenerate();
        true
    }

    pub fn gen_toggle_mask(&mut self) {
        self.gen_masked = !self.gen_masked;
        self.set_status(
            if self.gen_masked {
                "Generator preview masked"
            } else {
                "Generator preview visible on screen (redacted in OS semantic tree)"
            },
            StatusTone::Neutral,
        );
    }

    pub fn gen_copy_password(&mut self) -> Option<String> {
        if self.gen_password.is_empty() {
            return None;
        }
        // SECURITY: status message NEVER includes any password characters!
        self.set_status(
            format!(
                "Copied {} char generated password to clipboard",
                self.gen_password.len()
            ),
            StatusTone::Success,
        );
        Some(self.gen_password.clone())
    }

    pub fn gen_apply_to_selected(&mut self) -> bool {
        if self.gen_password.is_empty() || self.selected_entry().is_none() {
            self.set_status("Select an entry first to apply password", StatusTone::Warning);
            return false;
        }
        let pw = self.gen_password.clone();
        let title = if let Some(e) = self.selected_entry_mut() {
            zeroize_string(&mut e.password);
            e.password = pw;
            e.is_demo = false;
            e.title.clone()
        } else {
            return false;
        };
        self.dirty = true;
        self.set_status(
            format!("Applied generated password to '{title}' (unsaved)"),
            StatusTone::Success,
        );
        true
    }

    // --- Vault Encryption, Lock & Unlock ---

    /// Encrypt current vault state into a fresh `KVLT0001` authenticated binary blob.
    pub fn encrypt_vault_blob(&mut self) -> Result<Vec<u8>, CryptoError> {
        let mut plain = serialize_entries(self.next_id, &self.entries);
        let r1 = self.next_random_32();
        let mut salt = [0u8; 16];
        let mut nonce = [0u8; 12];
        salt.copy_from_slice(&r1[0..16]);
        nonce.copy_from_slice(&r1[16..28]);
        let res = encrypt_vault(
            &plain,
            self.master_passphrase.as_bytes(),
            salt,
            nonce,
            self.pbkdf2_iters,
        );
        zeroize_bytes(&mut plain);
        if let Ok(ref blob) = res {
            self.locked_blob = blob.clone();
        }
        res
    }

    /// Lock the vault: authenticate-encrypt entries into `locked_blob`, wipe plaintext entries
    /// and master passphrase from memory, and switch to Lock Screen.
    pub fn lock_vault(&mut self) -> bool {
        if self.locked {
            return false;
        }
        if self.encrypt_vault_blob().is_err() {
            self.set_status("Failed to encrypt vault before locking", StatusTone::Danger);
            return false;
        }
        for e in &mut self.entries {
            zeroize_string(&mut e.password);
        }
        self.entries.clear();
        zeroize_string(&mut self.master_passphrase);
        zeroize_string(&mut self.unlock_input);
        self.reveal_password = false;
        self.unlock_error = None;
        self.locked = true;
        self.focus = FocusField::UnlockPassphrase;
        self.set_status(
            "Vault locked — plaintext wiped from active memory",
            StatusTone::Neutral,
        );
        true
    }

    /// Attempt to unlock using `self.unlock_input` via real PBKDF2-SHA256 + HMAC + ChaCha20.
    pub fn unlock_vault(&mut self, visible_rows: usize) -> bool {
        if !self.locked {
            return false;
        }
        if self.unlock_input.is_empty() {
            self.unlock_error = Some(String::from("Enter a master passphrase to unlock"));
            self.set_status("Master passphrase required", StatusTone::Warning);
            return false;
        }
        match decrypt_vault(&self.locked_blob, self.unlock_input.as_bytes()) {
            Ok(mut plain) => {
                let parsed = deserialize_entries(&plain);
                zeroize_bytes(&mut plain);
                match parsed {
                    Some((next_id, entries)) => {
                        let count = entries.len();
                        self.entries = entries;
                        self.next_id = next_id;
                        self.master_passphrase = self.unlock_input.clone();
                        zeroize_string(&mut self.unlock_input);
                        self.locked = false;
                        self.reveal_password = false;
                        self.unlock_error = None;
                        self.focus = FocusField::None;
                        self.view = ActiveView::Vault;
                        self.ensure_valid_selection(visible_rows);
                        self.set_status(
                            format!(
                                "Vault unlocked · {count} entr{} decrypted",
                                if count == 1 { "y" } else { "ies" }
                            ),
                            StatusTone::Success,
                        );
                        true
                    }
                    None => {
                        zeroize_string(&mut self.unlock_input);
                        self.unlock_error = Some(String::from("Vault payload format is corrupted"));
                        self.set_status("Vault payload corrupted", StatusTone::Danger);
                        false
                    }
                }
            }
            Err(_) => {
                zeroize_string(&mut self.unlock_input);
                self.unlock_error =
                    Some(String::from("Authentication failed — invalid master passphrase"));
                self.set_status("Invalid master passphrase", StatusTone::Danger);
                false
            }
        }
    }

    pub fn set_unlock_input(&mut self, mut val: String) {
        truncate_chars(&mut val, MAX_PASS_LEN);
        zeroize_string(&mut self.unlock_input);
        self.unlock_input = val;
        self.unlock_error = None;
    }

    /// Push a single printable character to the currently focused text/password input.
    pub fn push_char_to_focused(&mut self, ch: char, visible_rows: usize) -> bool {
        if self.locked {
            if self.unlock_input.chars().count() < MAX_PASS_LEN {
                self.unlock_input.push(ch);
                self.unlock_error = None;
                return true;
            }
            return false;
        }
        match self.focus {
            FocusField::Search => {
                if self.search_query.chars().count() < MAX_SEARCH_LEN {
                    let mut q = self.search_query.clone();
                    q.push(ch);
                    self.set_search_query(q, visible_rows);
                    return true;
                }
            }
            FocusField::Title => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.title.chars().count() < MAX_FIELD_LEN {
                        e.title.push(ch);
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Username => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.username.chars().count() < MAX_FIELD_LEN {
                        e.username.push(ch);
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Password => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.password.chars().count() < MAX_PASS_LEN {
                        e.password.push(ch);
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Url => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.url.chars().count() < MAX_FIELD_LEN {
                        e.url.push(ch);
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Notes => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.notes.chars().count() < MAX_NOTES_LEN {
                        e.notes.push(ch);
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::None | FocusField::UnlockPassphrase => {}
        }
        false
    }

    pub fn backspace_focused(&mut self, visible_rows: usize) -> bool {
        if self.locked {
            if self.unlock_input.pop().is_some() {
                self.unlock_error = None;
                return true;
            }
            return false;
        }
        match self.focus {
            FocusField::Search => {
                if !self.search_query.is_empty() {
                    let mut q = self.search_query.clone();
                    q.pop();
                    self.set_search_query(q, visible_rows);
                    return true;
                }
            }
            FocusField::Title => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.title.pop().is_some() {
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Username => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.username.pop().is_some() {
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Password => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.password.pop().is_some() {
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Url => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.url.pop().is_some() {
                        e.is_demo = false;
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::Notes => {
                if let Some(e) = self.selected_entry_mut() {
                    if e.notes.pop().is_some() {
                        self.dirty = true;
                        return true;
                    }
                }
            }
            FocusField::None | FocusField::UnlockPassphrase => {}
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenCharset {
    Upper,
    Lower,
    Digits,
    Symbols,
}

// ---------------------------------------------------------------------------
// Demo Vault Entries
// ---------------------------------------------------------------------------

pub fn demo_entries() -> Vec<VaultEntry> {
    alloc::vec![
        VaultEntry {
            id: 1,
            title: String::from("GitHub Dev"),
            category: EntryCategory::Developer,
            username: String::from("dev-demo@example.org"),
            password: String::from("Gh9#vK2!mP8$xQ4@rT7"),
            url: String::from("https://github.com/demo-workspace"),
            notes: String::from("[Demo Entry] SSH signing key backup & CI release token notes."),
            is_demo: true,
        },
        VaultEntry {
            id: 2,
            title: String::from("FreeModOS Store"),
            category: EntryCategory::Logins,
            username: String::from("publisher.demo@appstore.local"),
            password: String::from("Fm4$nL7@wZ2!cB9#yH5"),
            url: String::from("https://store.appstore.local/publisher"),
            notes: String::from("[Demo Entry] App Store developer portal (Ed25519 + ML-DSA-65)."),
            is_demo: true,
        },
        VaultEntry {
            id: 3,
            title: String::from("Home Router"),
            category: EntryCategory::Network,
            username: String::from("admin"),
            password: String::from("Rt6!qW3#pM9$kV2@dJ8"),
            url: String::from("http://192.168.1.1"),
            notes: String::from("[Demo Entry] Wi-Fi 6E gateway admin panel. Guest VLAN 20 enabled."),
            is_demo: true,
        },
        VaultEntry {
            id: 4,
            title: String::from("Work Email"),
            category: EntryCategory::Logins,
            username: String::from("alex.demo@company.example"),
            password: String::from("Wk7@bN3#cX5$vR8!mF2"),
            url: String::from("https://mail.company.example"),
            notes: String::from("[Demo Entry] IMAP/SMTP workspace mailbox with hardware 2FA."),
            is_demo: true,
        },
    ]
}

// ---------------------------------------------------------------------------
// Deterministic Binary Payload Codec (`KVP1`)
// ---------------------------------------------------------------------------

fn write_str(out: &mut Vec<u8>, s: &str, max_bytes: usize) {
    let bytes = s.as_bytes();
    let mut take = bytes.len().min(max_bytes).min(u16::MAX as usize);
    while take > 0 && !s.is_char_boundary(take) {
        take -= 1;
    }
    out.extend_from_slice(&(take as u16).to_le_bytes());
    out.extend_from_slice(&bytes[..take]);
}

fn read_str(data: &[u8], pos: &mut usize, max_bytes: usize) -> Option<String> {
    if *pos + 2 > data.len() {
        return None;
    }
    let len = u16::from_le_bytes([data[*pos], data[*pos + 1]]) as usize;
    *pos += 2;
    if len > max_bytes || *pos + len > data.len() {
        return None;
    }
    let slice = &data[*pos..*pos + len];
    *pos += len;
    let s = core::str::from_utf8(slice).ok()?;
    Some(String::from(s))
}

pub fn serialize_entries(next_id: u64, entries: &[VaultEntry]) -> Vec<u8> {
    let count = entries.len().min(MAX_ENTRIES);
    let mut out = Vec::with_capacity(16 + count * 160);
    out.extend_from_slice(PAYLOAD_MAGIC);
    out.extend_from_slice(&next_id.to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    for e in entries.iter().take(count) {
        out.extend_from_slice(&e.id.to_le_bytes());
        out.push(e.category as u8);
        out.push(if e.is_demo { 1 } else { 0 });
        write_str(&mut out, &e.title, MAX_FIELD_LEN * 4);
        write_str(&mut out, &e.username, MAX_FIELD_LEN * 4);
        write_str(&mut out, &e.password, MAX_PASS_LEN * 4);
        write_str(&mut out, &e.url, MAX_FIELD_LEN * 4);
        write_str(&mut out, &e.notes, MAX_NOTES_LEN * 4);
    }
    out
}

pub fn deserialize_entries(data: &[u8]) -> Option<(u64, Vec<VaultEntry>)> {
    if data.len() < 16 || &data[0..4] != PAYLOAD_MAGIC {
        return None;
    }
    let mut next_id = u64::from_le_bytes([
        data[4], data[5], data[6], data[7], data[8], data[9], data[10], data[11],
    ]);
    let count = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
    if count > MAX_ENTRIES {
        return None;
    }
    let mut pos = 16usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if pos + 10 > data.len() {
            return None;
        }
        let id = u64::from_le_bytes([
            data[pos],
            data[pos + 1],
            data[pos + 2],
            data[pos + 3],
            data[pos + 4],
            data[pos + 5],
            data[pos + 6],
            data[pos + 7],
        ]);
        let cat = EntryCategory::from_u8(data[pos + 8])?;
        let is_demo = (data[pos + 9] & 1) != 0;
        pos += 10;

        let title = read_str(data, &mut pos, MAX_FIELD_LEN * 4)?;
        let username = read_str(data, &mut pos, MAX_FIELD_LEN * 4)?;
        let password = read_str(data, &mut pos, MAX_PASS_LEN * 4)?;
        let url = read_str(data, &mut pos, MAX_FIELD_LEN * 4)?;
        let notes = read_str(data, &mut pos, MAX_NOTES_LEN * 4)?;
        if id >= next_id {
            next_id = id.saturating_add(1);
        }
        entries.push(VaultEntry {
            id,
            title,
            category: cat,
            username,
            password,
            url,
            notes,
            is_demo,
        });
    }
    if pos != data.len() {
        return None;
    }
    Some((next_id.max(1), entries))
}

// ---------------------------------------------------------------------------
// Text Utilities (pure no_std)
// ---------------------------------------------------------------------------

pub fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let h = haystack.to_ascii_lowercase();
    h.contains(needle_lower)
}

pub fn truncate_chars(s: &mut String, max_chars: usize) {
    if let Some((byte_idx, _)) = s.char_indices().nth(max_chars) {
        s.truncate(byte_idx);
    }
}

pub fn plural_s(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

pub fn wrap_lines(text: &str, max_cols: usize) -> Vec<String> {
    let cols = max_cols.max(8);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut rem = raw;
        while !rem.is_empty() {
            // Find byte offset of the `cols`-th char (if any)
            let mut cut_byte = None;
            for (count, (idx, _)) in rem.char_indices().enumerate() {
                if count == cols {
                    cut_byte = Some(idx);
                    break;
                }
            }
            let Some(cut) = cut_byte else {
                lines.push(String::from(rem));
                break;
            };
            let prefix = &rem[..cut];
            let next_is_ws = rem[cut..]
                .chars()
                .next()
                .is_some_and(|ch| ch == ' ' || ch == '\t');
            if next_is_ws {
                lines.push(String::from(prefix.trim_end_matches([' ', '\t'])));
                rem = rem[cut..].trim_start_matches([' ', '\t']);
            } else if let Some(ws_pos) = prefix.rfind(|ch: char| ch == ' ' || ch == '\t') {
                let left = prefix[..ws_pos].trim_end_matches([' ', '\t']);
                if left.is_empty() {
                    // Leading whitespace only before first long word: hard-break at `cols`
                    lines.push(String::from(prefix));
                    rem = &rem[cut..];
                } else {
                    lines.push(String::from(left));
                    rem = rem[ws_pos..].trim_start_matches([' ', '\t']);
                }
            } else {
                // Single token wider than `cols`: hard-break at `cols`
                lines.push(String::from(prefix));
                rem = &rem[cut..];
            }
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::VISIBLE_ROWS;

    fn test_state() -> VaultState {
        let mut st = VaultState::new_demo([0x42u8; 32]);
        st.pbkdf2_iters = 200; // fast in unit tests while testing full PBKDF2 pipeline
        st
    }

    #[test]
    fn demo_vault_launches_unlocked_with_four_entries() {
        let st = test_state();
        assert!(!st.locked);
        assert_eq!(st.entries.len(), 4);
        assert_eq!(st.selected_entry().unwrap().title, "GitHub Dev");
        assert!(!st.reveal_password);
        assert_eq!(st.count_for_category(Category::All), 4);
        assert_eq!(st.count_for_category(Category::Logins), 2);
        assert_eq!(st.count_for_category(Category::Developer), 1);
        assert_eq!(st.count_for_category(Category::Network), 1);
        assert_eq!(st.count_for_category(Category::Notes), 0);
        assert_eq!(st.gen_password.len(), 20);
    }

    #[test]
    fn category_and_search_filtering_never_matches_password() {
        let mut st = test_state();
        // Search by title
        st.set_search_query(String::from("router"), VISIBLE_ROWS);
        assert_eq!(st.filtered_ids(), alloc::vec![3]);
        // Search by raw password must NOT match!
        let secret = st.entries[0].password.clone();
        st.set_search_query(secret, VISIBLE_ROWS);
        assert!(st.filtered_ids().is_empty());

        st.set_search_query(String::new(), VISIBLE_ROWS);
        st.select_category(Category::Network, VISIBLE_ROWS);
        assert_eq!(st.filtered_ids(), alloc::vec![3]);
        assert_eq!(st.selected_id, Some(3));
    }

    #[test]
    fn lock_wipes_plaintext_and_unlock_requires_correct_passphrase() {
        let mut st = test_state();
        let orig_entries = st.entries.clone();

        assert!(st.lock_vault());
        assert!(st.locked);
        assert!(st.entries.is_empty(), "plaintext entries must be cleared on lock");
        assert!(st.master_passphrase.is_empty(), "master passphrase must be zeroized on lock");
        assert!(!st.locked_blob.is_empty());

        // Wrong passphrase must fail and stay locked
        st.set_unlock_input(String::from("wrong-passphrase"));
        assert!(!st.unlock_vault(VISIBLE_ROWS));
        assert!(st.locked);
        assert!(st.unlock_input.is_empty());
        assert!(st.unlock_error.is_some());

        // Correct demo passphrase decrypts and restores all entries identically
        st.set_unlock_input(String::from(DEFAULT_DEMO_PASSPHRASE));
        assert!(st.unlock_vault(VISIBLE_ROWS));
        assert!(!st.locked);
        assert_eq!(st.entries, orig_entries);
        assert!(!st.reveal_password);
    }

    #[test]
    fn entry_crud_and_encrypted_disk_roundtrip() {
        let mut st = test_state();
        let new_id = st.create_new_entry(VISIBLE_ROWS).unwrap();
        assert_eq!(st.entries.len(), 5);
        st.set_selected_title(String::from("Prod Postgres"));
        st.set_selected_username(String::from("pgadmin"));
        st.set_selected_password(String::from("Ultra$ecret99!Vault"));
        st.set_selected_url(String::from("postgres://db.internal:5432"));
        st.set_selected_notes(String::from("Read-only replica credentials."));
        assert!(st.dirty);

        let blob = st.encrypt_vault_blob().unwrap();
        let reloaded = VaultState::from_disk_or_demo(Some(blob), [0x99u8; 32]);
        assert!(!reloaded.locked);
        assert_eq!(reloaded.entries.len(), 5);
        let found = reloaded.entry_by_id(new_id).unwrap();
        assert_eq!(found.title, "Prod Postgres");
        assert_eq!(found.username, "pgadmin");
        assert_eq!(found.password, "Ultra$ecret99!Vault");

        // Delete removes entry cleanly
        assert!(st.delete_selected(VISIBLE_ROWS));
        assert_eq!(st.entries.len(), 4);
    }

    #[test]
    fn malformed_disk_blobs_and_payloads_never_panic() {
        assert!(deserialize_entries(b"").is_none());
        assert!(deserialize_entries(b"KVP1\x00\x00").is_none());
        let bad = VaultState::from_disk_or_demo(Some(alloc::vec![0xFFu8; 64]), [0x12u8; 32]);
        assert!(!bad.locked);
        assert_eq!(bad.entries.len(), 4);

        // Custom passphrase vault opens cleanly into Locked screen
        let mut custom = test_state();
        custom.master_passphrase = String::from("custom-master-key-42");
        let custom_blob = custom.encrypt_vault_blob().unwrap();
        let mut reopened = VaultState::from_disk_or_demo(Some(custom_blob), [0x34u8; 32]);
        assert!(reopened.locked);
        assert!(reopened.entries.is_empty());
        reopened.set_unlock_input(String::from("custom-master-key-42"));
        assert!(reopened.unlock_vault(VISIBLE_ROWS));
        assert!(!reopened.locked);
        assert_eq!(reopened.entries.len(), 4);
    }

    #[test]
    fn generator_controls_enforce_bounds_and_min_one_charset() {
        let mut st = test_state();
        st.gen_adjust_length(-100);
        assert_eq!(st.gen_cfg.length, MIN_GEN_LEN);
        assert_eq!(st.gen_password.len(), MIN_GEN_LEN);

        st.gen_adjust_length(100);
        assert_eq!(st.gen_cfg.length, MAX_GEN_LEN);
        assert_eq!(st.gen_password.len(), MAX_GEN_LEN);

        assert!(st.gen_toggle_charset(GenCharset::Upper));
        assert!(st.gen_toggle_charset(GenCharset::Digits));
        assert!(st.gen_toggle_charset(GenCharset::Symbols));
        // Cannot disable last remaining charset (Lower)
        assert!(!st.gen_toggle_charset(GenCharset::Lower));
        assert!(st.gen_cfg.lowercase);
    }

    #[test]
    fn wrap_lines_breaks_on_word_boundaries_and_handles_long_tokens() {
        // Exact demo entries that previously broke mid-word ("CI r"/"elease", "(E"/"d25519")
        let n1 = "[Demo Entry] SSH signing key backup & CI release token notes.";
        let w1 = wrap_lines(n1, 42);
        assert_eq!(w1, alloc::vec![
            String::from("[Demo Entry] SSH signing key backup & CI"),
            String::from("release token notes."),
        ]);
        for line in &w1 {
            assert!(line.chars().count() <= 42);
        }

        let n2 = "[Demo Entry] App Store developer portal (Ed25519 + ML-DSA-65).";
        let w2 = wrap_lines(n2, 42);
        assert_eq!(w2, alloc::vec![
            String::from("[Demo Entry] App Store developer portal"),
            String::from("(Ed25519 + ML-DSA-65)."),
        ]);

        // All 4 demo entries at 40 cols wrap cleanly without mid-word splits
        for e in demo_entries() {
            let wrapped = wrap_lines(&e.notes, 40);
            assert!(wrapped.len() >= 2);
            for line in &wrapped {
                assert!(line.chars().count() <= 40, "line too long: {line}");
            }
            let rejoined = wrapped.join(" ");
            assert_eq!(rejoined, e.notes, "word wrapping must not lose or split characters");
        }

        // Single token wider than max_cols hard-breaks cleanly without panicking
        let long_tok = "0123456789abcdef0123456789abcdef0123456789abcdef";
        let w_long = wrap_lines(long_tok, 16);
        assert_eq!(w_long.len(), 3);
        assert_eq!(w_long.concat(), long_tok);

        // Explicit newlines preserved
        let multi = "First line\n\nSecond line here";
        assert_eq!(
            wrap_lines(multi, 20),
            alloc::vec![
                String::from("First line"),
                String::new(),
                String::from("Second line here"),
            ]
        );
    }

    #[test]
    fn default_pbkdf2_iters_lock_and_unlock_roundtrip() {
        let mut st = VaultState::new_demo([0x88u8; 32]);
        assert_eq!(st.pbkdf2_iters, DEFAULT_PBKDF2_ITERS);
        let orig = st.entries.clone();
        assert!(st.lock_vault());
        assert!(st.locked);
        assert!(st.entries.is_empty());
        st.set_unlock_input(String::from(DEFAULT_DEMO_PASSPHRASE));
        assert!(st.unlock_vault(VISIBLE_ROWS));
        assert!(!st.locked);
        assert_eq!(st.entries, orig);
    }
}
