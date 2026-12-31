//! TotpGuard — Vault Document Model, 16-level Undo/Redo, Zero-Leak Secret Discipline,
//! ChaCha20+HMAC-SHA256 Encrypted Vault Persistence, and Redacted Inventory JSON Export.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::crypto::{
    decrypt_vault_bytes, derive_entropy_bytes, encrypt_vault_bytes, zeroize_bytes, zeroize_string,
    zeroize_vec, DEFAULT_KDF_ITERS, VAULT_FLAG_CUSTOM_PASS,
};
use crate::otp::{
    base32_decode, base32_encode, build_compact_otpauth_uri, format_otp_grouped, format_otp_raw,
    hotp, parse_otpauth_uri, totp, totp_remaining_secs, Category, HashAlgo, OtpType,
};
use crate::qr::{encode_qr, QrMatrix};

pub const MAX_UNDO: usize = 16;
pub const VISIBLE_ACCOUNTS: usize = 6;
pub const DEFAULT_VAULT_PATH: &str = "/home/.appdata/totpguard/vault.totp.enc";
pub const DEFAULT_INVENTORY_PATH: &str = "/home/totp_inventory.json";

/// Deterministic initial Unix timestamp (`t % 30 == 11`, leaving 19s remaining out of 30s)
/// so `02_app_open.png` renders a rich 63% emerald countdown arc without burning CPU.
pub const INITIAL_EPOCH_SECS: u64 = 1_745_678_921;

const DEMO_VAULT_KEY: &[u8] = b"TotpGuard-FreeModOS-Demo-Session-Key-v1";
const PAYLOAD_MAGIC: [u8; 4] = *b"TGA1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterCategory {
    All,
    Work,
    Cloud,
    Personal,
}

impl FilterCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Work => "Work",
            Self::Cloud => "Cloud",
            Self::Personal => "Personal",
        }
    }

    pub fn matches(self, cat: Category) -> bool {
        match self {
            Self::All => true,
            Self::Work => cat == Category::Work,
            Self::Cloud => cat == Category::Cloud,
            Self::Personal => cat == Category::Personal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Passphrase,
    Search,
    Issuer,
    Account,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountEntry {
    pub id: u32,
    pub issuer: String,
    pub account: String,
    pub category: Category,
    pub otp_type: OtpType,
    pub algo: HashAlgo,
    pub digits: u8,
    pub period: u64,
    pub counter: u64,
    /// Raw decoded secret key bytes. Volatile-zeroized on Drop & Vault Lock!
    secret: Vec<u8>,
}

impl AccountEntry {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u32,
        issuer: &str,
        account: &str,
        category: Category,
        otp_type: OtpType,
        algo: HashAlgo,
        digits: u8,
        period: u64,
        counter: u64,
        secret: Vec<u8>,
    ) -> Self {
        Self {
            id,
            issuer: String::from(issuer),
            account: String::from(account),
            category,
            otp_type,
            algo,
            digits: if digits == 8 { 8 } else { 6 },
            period: if period == 60 { 60 } else { 30 },
            counter,
            secret,
        }
    }

    #[cfg(test)]
    pub fn secret_bytes(&self) -> &[u8] {
        &self.secret
    }

    pub fn compute_code(&self, unix_secs: u64) -> u32 {
        match self.otp_type {
            OtpType::Totp => totp(&self.secret, unix_secs, self.period, self.algo, self.digits),
            OtpType::Hotp => hotp(&self.secret, self.counter, self.algo, self.digits),
        }
    }

    pub fn compute_next_code(&self, unix_secs: u64) -> u32 {
        match self.otp_type {
            OtpType::Totp => totp(
                &self.secret,
                unix_secs.saturating_add(self.period.max(1)),
                self.period,
                self.algo,
                self.digits,
            ),
            OtpType::Hotp => hotp(
                &self.secret,
                self.counter.saturating_add(1),
                self.algo,
                self.digits,
            ),
        }
    }

    pub fn formatted_code(&self, unix_secs: u64) -> String {
        format_otp_grouped(self.compute_code(unix_secs), self.digits)
    }

    pub fn raw_code(&self, unix_secs: u64) -> String {
        format_otp_raw(self.compute_code(unix_secs), self.digits)
    }

    pub fn formatted_next_code(&self, unix_secs: u64) -> String {
        format_otp_grouped(self.compute_next_code(unix_secs), self.digits)
    }

    pub fn remaining_secs(&self, unix_secs: u64) -> u64 {
        totp_remaining_secs(unix_secs, self.period)
    }

    /// Build a scannable QR matrix for this account's `otpauth://` URI, immediately
    /// volatile-zeroizing the temporary URI buffer.
    pub fn build_qr_matrix(&self) -> Result<QrMatrix, &'static str> {
        let mut uri = build_compact_otpauth_uri(
            self.otp_type,
            &self.issuer,
            &self.account,
            &self.secret,
            self.algo,
            self.digits,
            self.period,
            self.counter,
        );
        let res = encode_qr(uri.as_bytes());
        zeroize_string(&mut uri);
        res
    }

    pub fn zeroize_secret(&mut self) {
        zeroize_vec(&mut self.secret);
    }
}

impl Drop for AccountEntry {
    fn drop(&mut self) {
        zeroize_vec(&mut self.secret);
    }
}

#[derive(Clone)]
struct Snapshot {
    accounts: Vec<AccountEntry>,
    selected_id: u32,
}

pub struct VaultDoc {
    pub accounts: Vec<AccountEntry>,
    pub selected_id: u32,
    pub next_id: u32,

    // Lock & Encryption state
    pub locked: bool,
    pub custom_passphrase_set: bool,
    /// Authenticated ChaCha20+HMAC-SHA256 blob holding encrypted accounts while locked.
    locked_blob: Vec<u8>,
    /// Active passphrase kept volatile-zeroized on lock/drop when user configured a custom key.
    active_passphrase: String,

    // Masked secret inputs (NEVER published in semantic tree or status!)
    pub passphrase_input: String,
    pub form_secret_input: String,

    // Search & Filters
    pub search_query: String,
    pub filter_cat: FilterCategory,
    pub list_scroll: usize,

    // Editor form state
    pub form_issuer: String,
    pub form_account: String,
    pub form_category: Category,
    pub form_type: OtpType,
    pub form_algo: HashAlgo,
    pub form_digits: u8,
    pub form_period: u64,

    // Clock & QR preview
    pub unix_secs: u64,
    pub live_clock: bool,
    pub show_qr: bool,
    pub cached_qr: Option<QrMatrix>,

    // UI Focus & Status
    pub focus: FocusField,
    pub status: String,
    pub last_copied_code: Option<String>,
    pub entropy_counter: u64,

    // OS-Native Bounded Semantic Log v1 (capacity 64, 500ms coalescing, strict redaction)
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,

    // 16-level Undo / Redo
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl Drop for VaultDoc {
    fn drop(&mut self) {
        zeroize_string(&mut self.passphrase_input);
        zeroize_string(&mut self.form_secret_input);
        zeroize_string(&mut self.active_passphrase);
        for acc in &mut self.accounts {
            acc.zeroize_secret();
        }
        self.clear_history();
    }
}

impl VaultDoc {
    pub fn new() -> Self {
        let accounts = Self::demo_accounts();
        let selected_id = accounts.first().map(|a| a.id).unwrap_or(0);
        let mut doc = Self {
            accounts,
            selected_id,
            next_id: 7,
            locked: false,
            custom_passphrase_set: false,
            locked_blob: Vec::new(),
            active_passphrase: String::new(),
            passphrase_input: String::new(),
            form_secret_input: String::new(),
            search_query: String::new(),
            filter_cat: FilterCategory::All,
            list_scroll: 0,
            form_issuer: String::new(),
            form_account: String::new(),
            form_category: Category::Work,
            form_type: OtpType::Totp,
            form_algo: HashAlgo::Sha1,
            form_digits: 6,
            form_period: 30,
            unix_secs: INITIAL_EPOCH_SECS,
            live_clock: false,
            show_qr: false,
            cached_qr: None,
            focus: FocusField::None,
            status: String::from("Vault unlocked — 6 accounts ready (RFC 6238/4226)"),
            last_copied_code: None,
            entropy_counter: 1,
            sem_log: SemanticLogger::new("totpguard"),
            clock_ms: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.sync_form_from_selected();
        doc
    }

    #[inline]
    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn log_lifecycle(&mut self, ts_ms: u64, actor: LogActor, verb: &str, detail: &str) {
        self.clock_ms = ts_ms;
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            actor,
            false,
            true,
            verb,
            "totpguard",
            detail,
        );
    }

    fn demo_accounts() -> Vec<AccountEntry> {
        let must_b32 = |s: &str| base32_decode(s).unwrap_or_else(|_| b"1234567890".to_vec());
        alloc::vec![
            AccountEntry::new(
                1,
                "GitHub Dev",
                "dev@fmos.dev",
                Category::Work,
                OtpType::Totp,
                HashAlgo::Sha1,
                6,
                30,
                0,
                must_b32("JBSWY3DPEHPK3PXP"),
            ),
            AccountEntry::new(
                2,
                "Cloudflare Ops",
                "ops@fmos.dev",
                Category::Cloud,
                OtpType::Totp,
                HashAlgo::Sha256,
                6,
                30,
                0,
                must_b32("KRUGS4ZANFZSAYJAON2XEZLU"),
            ),
            AccountEntry::new(
                3,
                "AWS Prod",
                "root@prod.fmos.io",
                Category::Cloud,
                OtpType::Totp,
                HashAlgo::Sha1,
                6,
                30,
                0,
                must_b32("MFRGGZDFMZTWQ2LK"),
            ),
            AccountEntry::new(
                4,
                "FreeModOS Store",
                "pub@fmos.org",
                Category::Work,
                OtpType::Totp,
                HashAlgo::Sha256,
                8,
                30,
                0,
                must_b32("NBSWY3DPEB3W64TMMQ======"),
            ),
            AccountEntry::new(
                5,
                "Google Workspace",
                "alex@work.org",
                Category::Personal,
                OtpType::Totp,
                HashAlgo::Sha1,
                6,
                60,
                0,
                must_b32("ORSXG5A="),
            ),
            AccountEntry::new(
                6,
                "Tailscale Admin",
                "admin@tailnet",
                Category::Cloud,
                OtpType::Hotp,
                HashAlgo::Sha1,
                6,
                30,
                1,
                must_b32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"),
            ),
        ]
    }

    // ========================================================================
    // Undo / Redo (16-level)
    // ========================================================================

    pub fn can_undo(&self) -> bool {
        !self.locked && !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.locked && !self.redo_stack.is_empty()
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            accounts: self.accounts.clone(),
            selected_id: self.selected_id,
        });
        self.redo_stack.clear();
    }

    fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        if self.locked {
            return false;
        }
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        self.redo_stack.push(Snapshot {
            accounts: self.accounts.clone(),
            selected_id: self.selected_id,
        });
        self.accounts = prev.accounts;
        self.selected_id = prev.selected_id;
        self.hide_qr();
        self.ensure_valid_selection();
        self.sync_form_from_selected();
        self.status = format!("Undo restored ({} accounts)", self.accounts.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.locked {
            return false;
        }
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        self.undo_stack.push(Snapshot {
            accounts: self.accounts.clone(),
            selected_id: self.selected_id,
        });
        self.accounts = next.accounts;
        self.selected_id = next.selected_id;
        self.hide_qr();
        self.ensure_valid_selection();
        self.sync_form_from_selected();
        self.status = format!("Redo applied ({} accounts)", self.accounts.len());
        true
    }

    // ========================================================================
    // Filtering & Selection
    // ========================================================================

    pub fn filtered_indices(&self) -> Vec<usize> {
        if self.locked {
            return Vec::new();
        }
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (idx, acc) in self.accounts.iter().enumerate() {
            if !self.filter_cat.matches(acc.category) {
                continue;
            }
            if !q.is_empty() {
                let hay_iss = acc.issuer.to_ascii_lowercase();
                let hay_acc = acc.account.to_ascii_lowercase();
                let hay_cat = acc.category.as_str().to_ascii_lowercase();
                if !hay_iss.contains(&q) && !hay_acc.contains(&q) && !hay_cat.contains(&q) {
                    continue;
                }
            }
            out.push(idx);
        }
        out
    }

    pub fn visible_account_indices(&self) -> Vec<usize> {
        let filtered = self.filtered_indices();
        let max_scroll = filtered.len().saturating_sub(VISIBLE_ACCOUNTS);
        let scroll = self.list_scroll.min(max_scroll);
        filtered
            .into_iter()
            .skip(scroll)
            .take(VISIBLE_ACCOUNTS)
            .collect()
    }

    pub fn selected_account(&self) -> Option<&AccountEntry> {
        if self.locked {
            return None;
        }
        self.accounts.iter().find(|a| a.id == self.selected_id)
    }

    fn selected_account_mut(&mut self) -> Option<&mut AccountEntry> {
        if self.locked {
            return None;
        }
        let id = self.selected_id;
        self.accounts.iter_mut().find(|a| a.id == id)
    }

    fn ensure_valid_selection(&mut self) {
        let filtered = self.filtered_indices();
        let max_scroll = filtered.len().saturating_sub(VISIBLE_ACCOUNTS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
        if filtered.is_empty() {
            return;
        }
        if !filtered.iter().any(|&i| self.accounts[i].id == self.selected_id) {
            self.selected_id = self.accounts[filtered[0]].id;
        }
    }

    pub fn sync_form_from_selected(&mut self) {
        if let Some(acc) = self.selected_account() {
            let issuer = acc.issuer.clone();
            let account = acc.account.clone();
            let category = acc.category;
            let otp_type = acc.otp_type;
            let algo = acc.algo;
            let digits = acc.digits;
            let period = acc.period;
            self.form_issuer = issuer;
            self.form_account = account;
            self.form_category = category;
            self.form_type = otp_type;
            self.form_algo = algo;
            self.form_digits = digits;
            self.form_period = period;
        }
        // NEVER copy raw secret back into form_secret_input! Always keep secret field clean/zeroized.
        zeroize_string(&mut self.form_secret_input);
    }

    pub fn select_visible_row(&mut self, row: usize) -> bool {
        if self.locked {
            return false;
        }
        let vis = self.visible_account_indices();
        if let Some(&idx) = vis.get(row) {
            let new_id = self.accounts[idx].id;
            if new_id != self.selected_id {
                self.selected_id = new_id;
                self.hide_qr();
                self.sync_form_from_selected();
                let name = self.accounts[idx].issuer.clone();
                self.status = format!("Selected {name}");
            }
            return true;
        }
        false
    }

    pub fn select_relative(&mut self, delta: isize) {
        if self.locked {
            return;
        }
        let filtered = self.filtered_indices();
        if filtered.is_empty() {
            return;
        }
        let cur_pos = filtered
            .iter()
            .position(|&i| self.accounts[i].id == self.selected_id)
            .unwrap_or(0);
        let next_pos = (cur_pos as isize + delta).clamp(0, (filtered.len() - 1) as isize) as usize;
        self.selected_id = self.accounts[filtered[next_pos]].id;
        if next_pos < self.list_scroll {
            self.list_scroll = next_pos;
        } else if next_pos >= self.list_scroll + VISIBLE_ACCOUNTS {
            self.list_scroll = next_pos + 1 - VISIBLE_ACCOUNTS;
        }
        self.hide_qr();
        self.sync_form_from_selected();
    }

    pub fn set_filter_cat(&mut self, cat: FilterCategory) {
        if self.locked {
            return;
        }
        self.filter_cat = cat;
        self.list_scroll = 0;
        self.hide_qr();
        self.ensure_valid_selection();
        self.sync_form_from_selected();
        let cnt = self.filtered_indices().len();
        self.status = format!("Filter: {} ({cnt} accounts)", cat.as_str());
    }

    pub fn set_search_query(&mut self, query: &str) {
        if self.locked {
            return;
        }
        self.search_query = String::from(query);
        self.list_scroll = 0;
        self.ensure_valid_selection();
        let cnt = self.filtered_indices().len();
        if self.search_query.trim().is_empty() {
            self.status = format!("Showing all {cnt} accounts");
        } else {
            self.status = format!("Search matched {cnt} account(s)");
        }
    }

    pub fn clear_search(&mut self) {
        self.set_search_query("");
    }

    pub fn scroll_list(&mut self, delta: isize) {
        if self.locked {
            return;
        }
        let max_scroll = self.filtered_indices().len().saturating_sub(VISIBLE_ACCOUNTS);
        let next = (self.list_scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
        self.list_scroll = next;
    }

    // ========================================================================
    // Clock, Counter, Copy, & QR Preview
    // ========================================================================

    pub fn toggle_live_clock(&mut self) {
        if self.locked {
            return;
        }
        self.live_clock = !self.live_clock;
        self.status = if self.live_clock {
            String::from("Live 1Hz TOTP clock enabled")
        } else {
            String::from("TOTP clock paused (0% idle CPU)")
        };
    }

    pub fn step_clock_secs(&mut self, secs: u64) {
        if self.locked {
            return;
        }
        self.unix_secs = self.unix_secs.saturating_add(secs);
        self.status = format!("Clock stepped +{secs}s (epoch {})", self.unix_secs);
    }

    pub fn increment_hotp_or_step(&mut self) {
        if self.locked {
            return;
        }
        let is_hotp = self
            .selected_account()
            .map(|a| a.otp_type == OtpType::Hotp)
            .unwrap_or(false);
        if is_hotp {
            self.push_undo();
            if let Some(acc) = self.selected_account_mut() {
                acc.counter = acc.counter.saturating_add(1);
                let ctr = acc.counter;
                let iss = acc.issuer.clone();
                self.status = format!("{iss} HOTP counter incremented to #{ctr}");
            }
            self.hide_qr();
        } else {
            self.step_clock_secs(30);
        }
    }

    /// Returns the raw OTP code for the currently selected account (for clipboard copy)
    /// and updates `status` safely without exposing any secret seed.
    pub fn copy_selected_code(&mut self) -> Option<String> {
        if self.locked {
            self.status = String::from("Vault locked — unlock to copy codes");
            return None;
        }
        let acc = self.selected_account()?;
        let raw = acc.raw_code(self.unix_secs);
        let digits = acc.digits;
        let iss = acc.issuer.clone();
        self.last_copied_code = Some(raw.clone());
        self.status = format!("Copied {digits}-digit code for {iss}");
        Some(raw)
    }

    /// Verify a candidate 6- or 8-digit TOTP/HOTP code against the selected account
    /// using constant-time byte comparison within `+-window` steps (clamped to `0..=3`).
    /// Never leaks secret seeds or expected OTP codes in status or semantic logs.
    pub fn verify_selected_code(&mut self, raw_code: &str, window: u64) -> Result<bool, &'static str> {
        if self.locked {
            self.status = String::from("Vault locked — unlock to verify codes");
            return Err("Vault is locked");
        }
        let cleaned: String = raw_code
            .chars()
            .filter(|c| !matches!(c, ' ' | '-' | '\t'))
            .collect();
        let Some(acc) = self.selected_account() else {
            self.status = String::from("No account selected to verify");
            return Err("No selection");
        };
        let digits = acc.digits;
        if cleaned.len() != digits as usize || !cleaned.bytes().all(|b| b.is_ascii_digit()) {
            self.status = format!("Verify requires {digits} ASCII digits");
            return Err("Invalid code length or characters");
        }
        let w = window.min(3);
        let cand = cleaned.as_bytes();
        let mut matched = false;
        let iss = acc.issuer.clone();
        let is_totp = acc.otp_type == OtpType::Totp;
        match acc.otp_type {
            OtpType::Totp => {
                let period = acc.period.max(1);
                let base_step = self.unix_secs / period;
                let lo = base_step.saturating_sub(w);
                let hi = base_step.saturating_add(w);
                for step in lo..=hi {
                    let expected = format_otp_raw(
                        hotp(&acc.secret, step, acc.algo, digits),
                        digits,
                    );
                    if ct_eq_bytes(cand, expected.as_bytes()) {
                        matched = true;
                    }
                }
            }
            OtpType::Hotp => {
                let hi = acc.counter.saturating_add(w);
                for ctr in acc.counter..=hi {
                    let expected = format_otp_raw(
                        hotp(&acc.secret, ctr, acc.algo, digits),
                        digits,
                    );
                    if ct_eq_bytes(cand, expected.as_bytes()) {
                        matched = true;
                    }
                }
            }
        }
        self.status = if matched {
            format!(
                "{} verify: MATCH for {} (win={})",
                if is_totp { "TOTP" } else { "HOTP" },
                iss,
                w
            )
        } else {
            format!(
                "{} verify: NO MATCH for {}",
                if is_totp { "TOTP" } else { "HOTP" },
                iss
            )
        };
        Ok(matched)
    }

    pub fn hide_qr(&mut self) {
        self.show_qr = false;
        self.cached_qr = None;
    }

    pub fn toggle_show_qr(&mut self) {
        if self.locked {
            self.hide_qr();
            self.status = String::from("Vault locked — QR hidden");
            return;
        }
        if self.show_qr {
            self.hide_qr();
            self.status = String::from("QR provisioning matrix hidden");
            return;
        }
        let Some(acc) = self.selected_account() else {
            self.status = String::from("No account selected for QR");
            return;
        };
        match acc.build_qr_matrix() {
            Ok(mat) => {
                let ver = mat.version;
                let sz = mat.size;
                let iss = acc.issuer.clone();
                self.cached_qr = Some(mat);
                self.show_qr = true;
                self.status = format!("QR v{ver} ({sz}x{sz}) revealed for {iss}");
            }
            Err(e) => {
                self.hide_qr();
                self.status = format!("QR unavailable: {e}");
            }
        }
    }

    // ========================================================================
    // Account CRUD & `otpauth://` Import
    // ========================================================================

    pub fn prepare_new_form(&mut self) {
        if self.locked {
            return;
        }
        self.form_issuer.clear();
        self.form_account.clear();
        zeroize_string(&mut self.form_secret_input);
        self.form_category = Category::Work;
        self.form_type = OtpType::Totp;
        self.form_algo = HashAlgo::Sha1;
        self.form_digits = 6;
        self.form_period = 30;
        self.focus = FocusField::Issuer;
        self.status = String::from("Form cleared for new 2FA account");
    }

    /// Generate a fresh 160-bit Base32 secret into the masked secret input buffer.
    pub fn generate_fresh_seed(&mut self, clock_mix: u64) {
        if self.locked {
            return;
        }
        self.entropy_counter = self.entropy_counter.wrapping_add(1);
        let mut ent = derive_entropy_bytes(
            self.unix_secs ^ clock_mix,
            self.entropy_counter,
            b"new-totp-seed",
        );
        let mut seed_160 = [0u8; 20];
        seed_160.copy_from_slice(&ent[..20]);
        zeroize_bytes(&mut ent);
        zeroize_string(&mut self.form_secret_input);
        self.form_secret_input = base32_encode(&seed_160, false);
        zeroize_bytes(&mut seed_160);
        // Never print raw seed in status!
        self.status = String::from("Generated 160-bit Base32 seed (masked in secret box)");
    }

    /// Parse `otpauth://` URI from the masked `form_secret_input` box, add account, and zeroize input.
    pub fn import_otpauth_from_secret_field(&mut self) -> Result<(), &'static str> {
        if self.locked {
            return Err("Vault is locked");
        }
        let parsed = parse_otpauth_uri(&self.form_secret_input);
        zeroize_string(&mut self.form_secret_input);
        let p = match parsed {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("URI import failed: {e}");
                return Err(e);
            }
        };
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let iss = p.issuer.clone();
        let entry = AccountEntry::new(
            id,
            &p.issuer,
            &p.account,
            self.form_category,
            p.otp_type,
            p.algo,
            p.digits,
            p.period,
            p.counter,
            p.secret,
        );
        self.accounts.push(entry);
        self.selected_id = id;
        self.filter_cat = FilterCategory::All;
        self.search_query.clear();
        self.hide_qr();
        self.scroll_to_selected();
        self.sync_form_from_selected();
        self.status = format!("Imported otpauth:// account '{iss}'");
        Ok(())
    }

    pub fn add_account_from_form(&mut self, clock_mix: u64) -> Result<(), &'static str> {
        if self.locked {
            return Err("Vault is locked");
        }
        let trimmed_secret = self.form_secret_input.trim();
        if trimmed_secret.starts_with("otpauth://") || trimmed_secret.starts_with("OTPAUTH://") {
            return self.import_otpauth_from_secret_field();
        }
        let issuer = self.form_issuer.trim();
        if issuer.is_empty() {
            self.status = String::from("Enter an Issuer name before adding");
            return Err("Issuer required");
        }
        let account = if self.form_account.trim().is_empty() {
            "user@local"
        } else {
            self.form_account.trim()
        };

        let secret = if trimmed_secret.is_empty() {
            // Auto-generate a 160-bit seed if user did not enter one
            self.entropy_counter = self.entropy_counter.wrapping_add(1);
            let mut ent = derive_entropy_bytes(
                self.unix_secs ^ clock_mix,
                self.entropy_counter,
                b"auto-account-seed",
            );
            let out = ent[..20].to_vec();
            zeroize_bytes(&mut ent);
            out
        } else {
            let res = base32_decode(trimmed_secret);
            zeroize_string(&mut self.form_secret_input);
            let bytes = match res {
                Ok(b) if !b.is_empty() => b,
                Ok(_) => {
                    self.status = String::from("Base32 secret is empty");
                    return Err("Empty Base32 secret");
                }
                Err(e) => {
                    self.status = format!("Invalid Base32 secret: {e}");
                    return Err(e);
                }
            };
            bytes
        };
        zeroize_string(&mut self.form_secret_input);

        let iss_owned = String::from(issuer);
        let acc_owned = String::from(account);
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let entry = AccountEntry::new(
            id,
            &iss_owned,
            &acc_owned,
            self.form_category,
            self.form_type,
            self.form_algo,
            self.form_digits,
            self.form_period,
            if self.form_type == OtpType::Hotp { 1 } else { 0 },
            secret,
        );
        self.accounts.push(entry);
        self.selected_id = id;
        self.filter_cat = FilterCategory::All;
        self.search_query.clear();
        self.hide_qr();
        self.scroll_to_selected();
        self.sync_form_from_selected();
        self.status = format!("Added 2FA account '{iss_owned}'");
        Ok(())
    }

    pub fn update_selected_from_form(&mut self) -> Result<(), &'static str> {
        if self.locked {
            return Err("Vault is locked");
        }
        if self.selected_account().is_none() {
            self.status = String::from("No account selected to update");
            return Err("No selection");
        }
        let new_issuer = String::from(self.form_issuer.trim());
        if new_issuer.is_empty() {
            self.status = String::from("Issuer name cannot be empty");
            return Err("Issuer empty");
        }
        let new_account = if self.form_account.trim().is_empty() {
            String::from("user@local")
        } else {
            String::from(self.form_account.trim())
        };

        let new_secret: Option<Vec<u8>> = if !self.form_secret_input.trim().is_empty() {
            let res = base32_decode(self.form_secret_input.trim());
            zeroize_string(&mut self.form_secret_input);
            match res {
                Ok(b) if !b.is_empty() => Some(b),
                Ok(_) => {
                    self.status = String::from("Invalid Base32 secret");
                    return Err("Empty secret");
                }
                Err(e) => {
                    self.status = format!("Invalid Base32 secret: {e}");
                    return Err(e);
                }
            }
        } else {
            None
        };

        let cat = self.form_category;
        let otp_type = self.form_type;
        let algo = self.form_algo;
        let digits = self.form_digits;
        let period = self.form_period;

        self.push_undo();
        if let Some(acc) = self.selected_account_mut() {
            acc.issuer = new_issuer.clone();
            acc.account = new_account;
            acc.category = cat;
            acc.otp_type = otp_type;
            acc.algo = algo;
            acc.digits = digits;
            acc.period = period;
            if let Some(sec) = new_secret {
                acc.zeroize_secret();
                acc.secret = sec;
            }
        }
        self.hide_qr();
        self.status = format!("Updated account '{new_issuer}'");
        Ok(())
    }

    pub fn duplicate_selected(&mut self) {
        if self.locked {
            return;
        }
        let Some(orig) = self.selected_account().cloned() else {
            self.status = String::from("No account selected to duplicate");
            return;
        };
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let mut copy = orig;
        copy.id = id;
        copy.issuer = format!("{} Copy", copy.issuer);
        let iss = copy.issuer.clone();
        self.accounts.push(copy);
        self.selected_id = id;
        self.hide_qr();
        self.scroll_to_selected();
        self.sync_form_from_selected();
        self.status = format!("Duplicated as '{iss}'");
    }

    pub fn delete_selected(&mut self) {
        if self.locked {
            return;
        }
        let Some(pos) = self.accounts.iter().position(|a| a.id == self.selected_id) else {
            self.status = String::from("No account selected to delete");
            return;
        };
        self.push_undo();
        let mut removed = self.accounts.remove(pos);
        let iss = removed.issuer.clone();
        removed.zeroize_secret();
        self.hide_qr();
        if let Some(next) = self.accounts.get(pos).or_else(|| self.accounts.last()) {
            self.selected_id = next.id;
        } else {
            self.selected_id = 0;
        }
        self.ensure_valid_selection();
        self.sync_form_from_selected();
        self.status = format!("Deleted '{iss}' and zeroized seed");
    }

    fn scroll_to_selected(&mut self) {
        let filtered = self.filtered_indices();
        if let Some(pos) = filtered
            .iter()
            .position(|&i| self.accounts[i].id == self.selected_id)
        {
            if pos < self.list_scroll {
                self.list_scroll = pos;
            } else if pos >= self.list_scroll + VISIBLE_ACCOUNTS {
                self.list_scroll = pos + 1 - VISIBLE_ACCOUNTS;
            }
        }
    }

    // ========================================================================
    // Vault Lock / Unlock & Authenticated Binary Serialization (`TGV1`)
    // ========================================================================

    fn serialize_accounts_plaintext(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.accounts.len() * 64 + 16);
        buf.extend_from_slice(&PAYLOAD_MAGIC);
        buf.extend_from_slice(&(self.accounts.len() as u32).to_le_bytes());
        buf.extend_from_slice(&self.selected_id.to_le_bytes());
        buf.extend_from_slice(&self.next_id.to_le_bytes());
        for acc in &self.accounts {
            buf.extend_from_slice(&acc.id.to_le_bytes());
            let cat_b = match acc.category {
                Category::Work => 0u8,
                Category::Cloud => 1u8,
                Category::Personal => 2u8,
            };
            let type_b = match acc.otp_type {
                OtpType::Totp => 0u8,
                OtpType::Hotp => 1u8,
            };
            let algo_b = match acc.algo {
                HashAlgo::Sha1 => 0u8,
                HashAlgo::Sha256 => 1u8,
            };
            buf.push(cat_b);
            buf.push(type_b);
            buf.push(algo_b);
            buf.push(acc.digits);
            buf.extend_from_slice(&acc.period.to_le_bytes());
            buf.extend_from_slice(&acc.counter.to_le_bytes());
            write_len_bytes(&mut buf, acc.issuer.as_bytes());
            write_len_bytes(&mut buf, acc.account.as_bytes());
            write_len_bytes(&mut buf, &acc.secret);
        }
        buf
    }

    fn deserialize_accounts_plaintext(data: &[u8]) -> Result<(Vec<AccountEntry>, u32, u32), &'static str> {
        if data.len() < 16 || data[0..4] != PAYLOAD_MAGIC {
            return Err("Corrupt vault payload header");
        }
        let mut cur = 4usize;
        let count = read_u32(data, &mut cur)? as usize;
        if count > 512 {
            return Err("Vault account count exceeds limit");
        }
        let selected_id = read_u32(data, &mut cur)?;
        let next_id = read_u32(data, &mut cur)?;
        let mut accounts = Vec::with_capacity(count);
        for _ in 0..count {
            let id = read_u32(data, &mut cur)?;
            if cur + 4 > data.len() {
                return Err("Truncated account header");
            }
            let cat = match data[cur] {
                0 => Category::Work,
                1 => Category::Cloud,
                _ => Category::Personal,
            };
            let otp_type = if data[cur + 1] == 1 {
                OtpType::Hotp
            } else {
                OtpType::Totp
            };
            let algo = if data[cur + 2] == 1 {
                HashAlgo::Sha256
            } else {
                HashAlgo::Sha1
            };
            let digits = if data[cur + 3] == 8 { 8 } else { 6 };
            cur += 4;
            let period = read_u64(data, &mut cur)?;
            let counter = read_u64(data, &mut cur)?;
            let iss_b = read_len_bytes(data, &mut cur)?;
            let acc_b = read_len_bytes(data, &mut cur)?;
            let sec_b = read_len_bytes(data, &mut cur)?;
            let issuer = String::from_utf8_lossy(iss_b).into_owned();
            let account = String::from_utf8_lossy(acc_b).into_owned();
            accounts.push(AccountEntry::new(
                id,
                &issuer,
                &account,
                cat,
                otp_type,
                algo,
                digits,
                period,
                counter,
                sec_b.to_vec(),
            ));
        }
        Ok((accounts, selected_id, next_id.max(1)))
    }

    fn effective_encrypt_passphrase(&mut self) -> (Vec<u8>, u8) {
        if !self.passphrase_input.is_empty() {
            let pass = self.passphrase_input.as_bytes().to_vec();
            zeroize_string(&mut self.active_passphrase);
            self.active_passphrase = self.passphrase_input.clone();
            self.custom_passphrase_set = true;
            (pass, VAULT_FLAG_CUSTOM_PASS)
        } else if self.custom_passphrase_set && !self.active_passphrase.is_empty() {
            (self.active_passphrase.as_bytes().to_vec(), VAULT_FLAG_CUSTOM_PASS)
        } else {
            (DEMO_VAULT_KEY.to_vec(), 0)
        }
    }

    /// Lock the vault: encrypt all accounts into `locked_blob` via ChaCha20+HMAC-SHA256,
    /// hide QR & codes, and volatile-zeroize all plaintext secrets, history, and passphrases!
    pub fn lock_vault(&mut self, clock_mix: u64) {
        if self.locked {
            return;
        }
        let (mut pass_bytes, flags) = self.effective_encrypt_passphrase();
        let mut plaintext = self.serialize_accounts_plaintext();
        self.entropy_counter = self.entropy_counter.wrapping_add(1);
        let ent = derive_entropy_bytes(
            self.unix_secs ^ clock_mix,
            self.entropy_counter,
            b"vault-lock",
        );
        let mut salt = [0u8; 16];
        let mut nonce = [0u8; 12];
        salt.copy_from_slice(&ent[..16]);
        nonce.copy_from_slice(&ent[16..28]);

        self.locked_blob = encrypt_vault_bytes(
            &plaintext,
            &pass_bytes,
            salt,
            nonce,
            flags,
            DEFAULT_KDF_ITERS,
        );
        zeroize_vec(&mut plaintext);
        zeroize_vec(&mut pass_bytes);

        // Volatile-zeroize all in-memory plaintext secrets, buffers & undo history
        for acc in &mut self.accounts {
            acc.zeroize_secret();
        }
        self.accounts.clear();
        self.clear_history();
        zeroize_string(&mut self.passphrase_input);
        zeroize_string(&mut self.form_secret_input);
        zeroize_string(&mut self.active_passphrase);
        self.form_issuer.clear();
        self.form_account.clear();
        self.last_copied_code = None;
        self.hide_qr();
        self.live_clock = false;
        self.locked = true;
        self.focus = FocusField::Passphrase;
        self.status = if self.custom_passphrase_set {
            String::from("Vault LOCKED — secrets zeroized (enter master passphrase to unlock)")
        } else {
            String::from("Vault LOCKED — secrets zeroized (click Unlock Vault to resume)")
        };
        self.sem_log.log_state(
            self.clock_ms,
            "vault.lock",
            "vault",
            if self.custom_passphrase_set { "locked (custom key)" } else { "locked (demo key)" },
        );
    }

    /// Attempt to unlock the vault using `passphrase_input` (or demo session key if unlocked without custom key).
    pub fn unlock_vault(&mut self) -> Result<(), &'static str> {
        if !self.locked {
            return Ok(());
        }
        let mut candidate: Vec<u8> = if self.passphrase_input.is_empty() && !self.custom_passphrase_set {
            DEMO_VAULT_KEY.to_vec()
        } else {
            self.passphrase_input.as_bytes().to_vec()
        };

        let res = decrypt_vault_bytes(&self.locked_blob, &candidate);
        match res {
            Ok((mut plaintext, flags)) => {
                let decoded = Self::deserialize_accounts_plaintext(&plaintext);
                zeroize_vec(&mut plaintext);
                match decoded {
                    Ok((accounts, selected_id, next_id)) => {
                        self.accounts = accounts;
                        self.selected_id = selected_id;
                        self.next_id = next_id;
                        self.custom_passphrase_set = (flags & VAULT_FLAG_CUSTOM_PASS) != 0;
                        zeroize_string(&mut self.active_passphrase);
                        if self.custom_passphrase_set {
                            self.active_passphrase = self.passphrase_input.clone();
                        }
                        zeroize_string(&mut self.passphrase_input);
                        zeroize_vec(&mut candidate);
                        self.locked_blob.clear();
                        self.locked = false;
                        self.focus = FocusField::None;
                        self.ensure_valid_selection();
                        self.sync_form_from_selected();
                        self.status = format!(
                            "Vault unlocked — {} accounts authenticated",
                            self.accounts.len()
                        );
                        self.sem_log.log_state(
                            self.clock_ms,
                            "vault.unlock",
                            "vault",
                            &format!("unlocked ({} accounts)", self.accounts.len()),
                        );
                        Ok(())
                    }
                    Err(e) => {
                        zeroize_vec(&mut candidate);
                        zeroize_string(&mut self.passphrase_input);
                        self.status = format!("Unlock failed: {e}");
                        self.sem_log
                            .log_error(self.clock_ms, 0, "vault.unlock", "vault", e);
                        Err(e)
                    }
                }
            }
            Err(e) => {
                zeroize_vec(&mut candidate);
                zeroize_string(&mut self.passphrase_input);
                self.status = format!("Unlock failed: {e}");
                self.sem_log
                    .log_error(self.clock_ms, 0, "vault.unlock", "vault", e);
                Err(e)
            }
        }
    }

    /// Save authenticated ChaCha20+HMAC-SHA256 encrypted `.totp.enc` vault to filesystem.
    pub fn save_vault_to_fs(&mut self, fs: &mut dyn FsBackend, clock_mix: u64) -> Result<(), String> {
        if self.locked {
            self.status = String::from("Unlock vault before saving");
            self.sem_log
                .log_error(self.clock_ms, 0, "vault.save", DEFAULT_VAULT_PATH, "vault locked");
            return Err(String::from("Vault is locked"));
        }
        let (mut pass_bytes, flags) = self.effective_encrypt_passphrase();
        let mut plaintext = self.serialize_accounts_plaintext();
        self.entropy_counter = self.entropy_counter.wrapping_add(1);
        let ent = derive_entropy_bytes(
            self.unix_secs ^ clock_mix,
            self.entropy_counter,
            b"vault-disk-save",
        );
        let mut salt = [0u8; 16];
        let mut nonce = [0u8; 12];
        salt.copy_from_slice(&ent[..16]);
        nonce.copy_from_slice(&ent[16..28]);

        let blob = encrypt_vault_bytes(
            &plaintext,
            &pass_bytes,
            salt,
            nonce,
            flags,
            DEFAULT_KDF_ITERS,
        );
        zeroize_vec(&mut plaintext);
        zeroize_vec(&mut pass_bytes);
        zeroize_string(&mut self.passphrase_input);

        if let Err(e) = fs.write_file(DEFAULT_VAULT_PATH, &blob) {
            self.sem_log
                .log_error(self.clock_ms, 0, "vault.save", DEFAULT_VAULT_PATH, &e);
            return Err(e);
        }
        let mode = if (flags & VAULT_FLAG_CUSTOM_PASS) != 0 {
            "custom key"
        } else {
            "demo key"
        };
        self.status = format!(
            "Saved encrypted vault ({} B, {mode}) -> {}",
            blob.len(),
            DEFAULT_VAULT_PATH
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "vault.save",
            DEFAULT_VAULT_PATH,
            &format!("{}B ({mode})", blob.len()),
        );
        Ok(())
    }

    /// Load & authenticate an encrypted `.totp.enc` vault from filesystem.
    pub fn load_vault_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let blob = match fs.read_file(DEFAULT_VAULT_PATH, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(self.clock_ms, 0, "vault.load", DEFAULT_VAULT_PATH, &e);
                return Err(e);
            }
        };
        let mut candidate: Vec<u8> = if !self.passphrase_input.is_empty() {
            self.passphrase_input.as_bytes().to_vec()
        } else if self.custom_passphrase_set && !self.active_passphrase.is_empty() {
            self.active_passphrase.as_bytes().to_vec()
        } else {
            DEMO_VAULT_KEY.to_vec()
        };

        let dec = decrypt_vault_bytes(&blob, &candidate);
        zeroize_vec(&mut candidate);
        let (mut plaintext, flags) = match dec {
            Ok(v) => v,
            Err(e) => {
                zeroize_string(&mut self.passphrase_input);
                self.status = format!("Load vault failed: {e}");
                self.sem_log
                    .log_error(self.clock_ms, 0, "vault.load", DEFAULT_VAULT_PATH, e);
                return Err(String::from(e));
            }
        };
        let parsed = Self::deserialize_accounts_plaintext(&plaintext);
        zeroize_vec(&mut plaintext);
        let (accounts, selected_id, next_id) = match parsed {
            Ok(v) => v,
            Err(e) => {
                zeroize_string(&mut self.passphrase_input);
                self.status = format!("Load vault failed: {e}");
                self.sem_log
                    .log_error(self.clock_ms, 0, "vault.load", DEFAULT_VAULT_PATH, e);
                return Err(String::from(e));
            }
        };

        self.push_undo();
        self.accounts = accounts;
        self.selected_id = selected_id;
        self.next_id = next_id;
        self.custom_passphrase_set = (flags & VAULT_FLAG_CUSTOM_PASS) != 0;
        if self.custom_passphrase_set && !self.passphrase_input.is_empty() {
            zeroize_string(&mut self.active_passphrase);
            self.active_passphrase = self.passphrase_input.clone();
        }
        zeroize_string(&mut self.passphrase_input);
        self.locked = false;
        self.locked_blob.clear();
        self.hide_qr();
        self.ensure_valid_selection();
        self.sync_form_from_selected();
        self.status = format!(
            "Loaded & verified {} accounts from {}",
            self.accounts.len(),
            DEFAULT_VAULT_PATH
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "vault.load",
            DEFAULT_VAULT_PATH,
            &format!("{} accounts", self.accounts.len()),
        );
        Ok(())
    }

    // ========================================================================
    // Redacted Inventory JSON Export (ZERO Secrets!)
    // ========================================================================

    /// Build a strictly redacted JSON inventory containing issuer, account, category,
    /// type, algorithm, digits, period, and counter ONLY — ZERO Base32 seeds or URIs!
    pub fn build_redacted_inventory_json(&self) -> String {
        let mut out = String::from("{\n  \"app\": \"TotpGuard\",\n  \"format\": \"redacted-inventory-v1\",\n  \"secrets_included\": false,\n  \"accounts\": [\n");
        for (idx, acc) in self.accounts.iter().enumerate() {
            let comma = if idx + 1 < self.accounts.len() { "," } else { "" };
            out.push_str(&format!(
                "    {{\n      \"id\": {},\n      \"issuer\": \"{}\",\n      \"account\": \"{}\",\n      \"category\": \"{}\",\n      \"type\": \"{}\",\n      \"algorithm\": \"{}\",\n      \"digits\": {},\n      \"period\": {},\n      \"counter\": {}\n    }}{}\n",
                acc.id,
                escape_json(&acc.issuer),
                escape_json(&acc.account),
                acc.category.as_str(),
                acc.otp_type.as_str(),
                acc.algo.as_str(),
                acc.digits,
                acc.period,
                acc.counter,
                comma
            ));
        }
        out.push_str("  ]\n}\n");
        out
    }

    pub fn export_redacted_inventory_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        if self.locked {
            self.status = String::from("Unlock vault before exporting inventory");
            self.sem_log.log_error(
                self.clock_ms,
                0,
                "export.redacted",
                DEFAULT_INVENTORY_PATH,
                "vault locked",
            );
            return Err(String::from("Vault is locked"));
        }
        let json = self.build_redacted_inventory_json();
        if let Err(e) = fs.write_file(DEFAULT_INVENTORY_PATH, json.as_bytes()) {
            self.sem_log
                .log_error(self.clock_ms, 0, "export.redacted", DEFAULT_INVENTORY_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported redacted inventory ({} accounts, 0 secrets) -> {}",
            self.accounts.len(),
            DEFAULT_INVENTORY_PATH
        );
        self.sem_log.log_file(
            self.clock_ms,
            LogActor::App,
            "export.redacted",
            DEFAULT_INVENTORY_PATH,
            &format!("{} accounts (0 secrets)", self.accounts.len()),
        );
        Ok(())
    }
}

fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn write_len_bytes(dst: &mut Vec<u8>, bytes: &[u8]) {
    let len = bytes.len().min(u16::MAX as usize) as u16;
    dst.extend_from_slice(&len.to_le_bytes());
    dst.extend_from_slice(&bytes[..len as usize]);
}

fn read_u32(src: &[u8], cur: &mut usize) -> Result<u32, &'static str> {
    if *cur + 4 > src.len() {
        return Err("Unexpected EOF reading u32");
    }
    let v = u32::from_le_bytes([src[*cur], src[*cur + 1], src[*cur + 2], src[*cur + 3]]);
    *cur += 4;
    Ok(v)
}

fn read_u64(src: &[u8], cur: &mut usize) -> Result<u64, &'static str> {
    if *cur + 8 > src.len() {
        return Err("Unexpected EOF reading u64");
    }
    let v = u64::from_le_bytes([
        src[*cur],
        src[*cur + 1],
        src[*cur + 2],
        src[*cur + 3],
        src[*cur + 4],
        src[*cur + 5],
        src[*cur + 6],
        src[*cur + 7],
    ]);
    *cur += 8;
    Ok(v)
}

fn read_len_bytes<'a>(src: &'a [u8], cur: &mut usize) -> Result<&'a [u8], &'static str> {
    if *cur + 2 > src.len() {
        return Err("Unexpected EOF reading length");
    }
    let len = u16::from_le_bytes([src[*cur], src[*cur + 1]]) as usize;
    *cur += 2;
    if *cur + len > src.len() {
        return Err("Unexpected EOF reading slice");
    }
    let s = &src[*cur..*cur + len];
    *cur += len;
    Ok(s)
}
