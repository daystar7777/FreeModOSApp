//! FileCrypt core state machine (`FileCryptDoc`).
//! Manages the workspace + `/home` browser, RFC 8439 ChaCha20-Poly1305 `.fmcrypt`
//! encryption/decryption, multi-algorithm checksums & HMAC-SHA256 `.mac` signing,
//! 3-pass overwrite shredder, cryptographic audit trail, and strict zero-leak secret discipline.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use app_semantic::{LogActor, SemanticLogger};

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

use crate::crypto::{
    chacha20_block, chacha20_fill_prng, ct_eq, decrypt_fmcrypt, encrypt_fmcrypt,
    evaluate_passphrase_strength, format_mac_file, generate_passphrase_from_seed, hmac_sha256,
    normalize_hex, parse_fmcrypt_header, parse_mac_file, sha256, to_hex, zeroize_bytes,
    zeroize_string, FmcryptHeader, PassphraseStrength,
};
use crate::fs_ops::{platform_entropy_32, FileOps};
use crate::layout::{VISIBLE_AUDIT_ROWS, VISIBLE_FILE_ROWS};
use crate::model::{
    basename_of, build_showcase_items, AeadVerifyState, AuditCategory, AuditEntry, AuditFilter,
    CompareStatus, FileScope, FocusField, HashAlgo, ItemSource, KdfPreset, MacStatus,
    ShredReceipt, Tab, WorkspaceItem, DEFAULT_AUDIT_PATH, DEFAULT_MANIFEST_PATH,
    DEFAULT_SHRED_STAGE_PATH, DEMO_HMAC_KEY, DEMO_SHOWCASE_KEY,
};

const MAX_READ_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SECRET_LEN: usize = 96;
const MAX_AUDIT_ENTRIES: usize = 64;

pub struct FileCryptDoc {
    pub active_tab: Tab,
    pub focus: FocusField,
    pub kdf_preset: KdfPreset,

    // Workspace & /home browser
    pub items: Vec<WorkspaceItem>,
    pub next_item_id: u32,
    pub selected_id: u32,
    pub scope: FileScope,
    pub file_filter: String,
    pub file_scroll: usize,
    pub target_path_input: String,

    // Secret inputs (NEVER echoed in status, logs, semantic tree, or reports; volatile-zeroized on clear/drop!)
    passphrase: String,
    confirm_passphrase: String,
    hmac_key: String,
    entropy_pool: [u8; 32],
    entropy_seq: u64,

    // Encryption options & inspector
    pub require_confirm: bool,
    pub bind_header_aad: bool,
    pub save_output_to_home: bool,
    pub auto_verify_roundtrip: bool,
    pub last_inspected_name: String,
    pub last_inspected_header: Option<FmcryptHeader>,
    pub last_output_path: String,
    pub last_output_item_id: Option<u32>,
    pub last_aead_note: String,

    // Hash & Sign tab state
    pub hash_algo: HashAlgo,
    pub expected_hash_input: String,
    pub compare_status: CompareStatus,
    pub hmac_fallback_passphrase: bool,
    pub last_mac_hex: String,
    pub last_mac_path: String,
    pub last_mac_target: String,
    pub mac_status: MacStatus,

    // Secure Shred & Audit tab state
    pub shred_confirmed: bool,
    pub shred_unlink_after: bool,
    pub shred_verify_pass3: bool,
    pub last_shred_receipt: Option<ShredReceipt>,

    pub audit_log: Vec<AuditEntry>,
    pub next_audit_seq: u32,
    pub audit_filter: AuditFilter,
    pub audit_scroll: usize,
    pub selected_audit_seq: u32,
    pub audit_path_input: String,

    // Clipboard staging (non-secret hashes/tags only!) & status bar
    pub pending_clipboard: Option<String>,
    pub status: String,

    // Bounded Semantic Log v1 (strictly zero-leak: passphrases & keys NEVER logged)
    pub sem_log: SemanticLogger,
}

impl Drop for FileCryptDoc {
    fn drop(&mut self) {
        zeroize_string(&mut self.passphrase);
        zeroize_string(&mut self.confirm_passphrase);
        zeroize_string(&mut self.hmac_key);
        zeroize_bytes(&mut self.entropy_pool);
    }
}

impl FileCryptDoc {
    pub fn new() -> Self {
        let items = build_showcase_items();
        let initial_target_path = items
            .first()
            .map(|it| it.path.clone())
            .unwrap_or_else(|| String::from("/home/quarterly_budget.csv"));
        let demo_hdr = items.iter().find_map(|it| {
            it.fmcrypt_header
                .clone()
                .map(|h| (it.name.clone(), h))
        });
        let (insp_name, insp_hdr) = match demo_hdr {
            Some((n, h)) => (n, Some(h)),
            None => (String::from("None"), None),
        };
        let seed = platform_entropy_32(1);

        let mut doc = Self {
            active_tab: Tab::EncryptDecrypt,
            focus: FocusField::None,
            kdf_preset: KdfPreset::Fast1024,

            items,
            next_item_id: 5,
            selected_id: 1,
            scope: FileScope::All,
            file_filter: String::new(),
            file_scroll: 0,
            target_path_input: initial_target_path,

            passphrase: String::new(),
            confirm_passphrase: String::new(),
            hmac_key: String::new(),
            entropy_pool: seed,
            entropy_seq: 2,

            require_confirm: false,
            bind_header_aad: true,
            save_output_to_home: true,
            auto_verify_roundtrip: true,
            last_inspected_name: insp_name,
            last_inspected_header: insp_hdr,
            last_output_path: String::from("/home/vault_demo.fmcrypt"),
            last_output_item_id: Some(4),
            last_aead_note: String::from(
                "Showcase ready: 4 items loaded; vault_demo.fmcrypt sealed with FMCR1 ChaCha20-Poly1305.",
            ),

            hash_algo: HashAlgo::Sha256,
            expected_hash_input: String::new(),
            compare_status: CompareStatus::Idle,
            hmac_fallback_passphrase: true,
            last_mac_hex: String::new(),
            last_mac_path: String::new(),
            last_mac_target: String::new(),
            mac_status: MacStatus::Unsigned,

            shred_confirmed: false,
            shred_unlink_after: false,
            shred_verify_pass3: true,
            last_shred_receipt: None,

            audit_log: Vec::new(),
            next_audit_seq: 1,
            audit_filter: AuditFilter::All,
            audit_scroll: 0,
            selected_audit_seq: 1,
            audit_path_input: String::from(DEFAULT_AUDIT_PATH),

            pending_clipboard: None,
            status: String::from(
                "Ready — 4 showcase files loaded (ChaCha20-Poly1305 AEAD, SHA-256, PBKDF2-1024)",
            ),
            sem_log: SemanticLogger::new("filecrypt"),
        };

        doc.push_audit(
            AuditCategory::Security,
            true,
            "workspace",
            "Initialized FileCrypt v0.1.0 with 4 showcase files (zero-leak secret guards active)",
        );
        doc.push_audit(
            AuditCategory::Aead,
            true,
            "vault_demo.fmcrypt",
            "Verified FMCR1 header: ChaCha20-Poly1305 + PBKDF2-HMAC-SHA256 (1024 iter, AAD bound)",
        );
        doc.push_audit(
            AuditCategory::HashMac,
            true,
            "quarterly_budget.csv",
            "Computed live SHA-256, SHA-512/256, and CRC-32 digests across showcase",
        );
        doc
    }

    // ========================================================================
    // Zero-Leak Secret Accessors & Mutators
    // ========================================================================

    pub fn passphrase_len(&self) -> usize {
        self.passphrase.chars().count()
    }

    pub fn confirm_len(&self) -> usize {
        self.confirm_passphrase.chars().count()
    }

    pub fn hmac_key_len(&self) -> usize {
        self.hmac_key.chars().count()
    }

    pub fn passphrase_strength(&self) -> PassphraseStrength {
        evaluate_passphrase_strength(&self.passphrase)
    }

    pub fn passphrases_match(&self) -> bool {
        !self.passphrase.is_empty() && ct_eq(self.passphrase.as_bytes(), self.confirm_passphrase.as_bytes())
    }

    /// Masked bullet string (`********`) for UI rendering only (never exposes characters).
    pub fn masked_passphrase(&self) -> String {
        mask_len(self.passphrase_len())
    }

    pub fn masked_confirm(&self) -> String {
        mask_len(self.confirm_len())
    }

    pub fn masked_hmac_key(&self) -> String {
        mask_len(self.hmac_key_len())
    }

    pub fn set_passphrase(&mut self, value: &str) {
        zeroize_string(&mut self.passphrase);
        for ch in value.chars().take(MAX_SECRET_LEN) {
            if !ch.is_control() {
                self.passphrase.push(ch);
            }
        }
        let s = self.passphrase_strength();
        self.status = format!(
            "Passphrase updated (masked, strength: {}, ~{} bits)",
            s.label, s.entropy_bits
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_PASSPHRASE,
            "pass.set",
            "Encryption Passphrase",
        );
    }

    pub fn set_confirm_passphrase(&mut self, value: &str) {
        zeroize_string(&mut self.confirm_passphrase);
        for ch in value.chars().take(MAX_SECRET_LEN) {
            if !ch.is_control() {
                self.confirm_passphrase.push(ch);
            }
        }
        let matched = self.passphrases_match();
        self.status = format!(
            "Confirm passphrase updated (masked, match: {})",
            if matched { "YES" } else { "NO" }
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_CONFIRM_PASS,
            "confirm.set",
            "Confirm Passphrase",
        );
    }

    pub fn set_hmac_key(&mut self, value: &str) {
        zeroize_string(&mut self.hmac_key);
        for ch in value.chars().take(MAX_SECRET_LEN) {
            if !ch.is_control() {
                self.hmac_key.push(ch);
            }
        }
        self.status = format!(
            "HMAC signing key updated (masked, {} chars)",
            self.hmac_key_len()
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_HMAC_KEY,
            "hmac.set",
            "HMAC Signing Key",
        );
    }

    pub fn push_secret_char(&mut self, field: FocusField, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        match field {
            FocusField::Passphrase => {
                if self.passphrase.chars().count() < MAX_SECRET_LEN {
                    self.passphrase.push(ch);
                    return true;
                }
            }
            FocusField::ConfirmPassphrase => {
                if self.confirm_passphrase.chars().count() < MAX_SECRET_LEN {
                    self.confirm_passphrase.push(ch);
                    return true;
                }
            }
            FocusField::HmacKey => {
                if self.hmac_key.chars().count() < MAX_SECRET_LEN {
                    self.hmac_key.push(ch);
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    pub fn pop_secret_char(&mut self, field: FocusField) -> bool {
        match field {
            FocusField::Passphrase => self.passphrase.pop().is_some(),
            FocusField::ConfirmPassphrase => self.confirm_passphrase.pop().is_some(),
            FocusField::HmacKey => self.hmac_key.pop().is_some(),
            _ => false,
        }
    }

    pub fn clear_passphrases(&mut self) {
        zeroize_string(&mut self.passphrase);
        zeroize_string(&mut self.confirm_passphrase);
        self.status = String::from("Passphrase buffers volatile-zeroized");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_CLEAR_PASS,
            "pass.clear",
            "Passphrase Buffers",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "memory",
            "Volatile-zeroized passphrase & confirmation buffers",
        );
    }

    pub fn clear_hmac_key(&mut self) {
        zeroize_string(&mut self.hmac_key);
        self.status = String::from("HMAC signing key volatile-zeroized");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_HMAC_CLEAR_KEY,
            "hmac.clear",
            "HMAC Signing Key",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "memory",
            "Volatile-zeroized HMAC signing key buffer",
        );
    }

    pub fn zeroize_all_secrets(&mut self) {
        zeroize_string(&mut self.passphrase);
        zeroize_string(&mut self.confirm_passphrase);
        zeroize_string(&mut self.hmac_key);
        self.reseed_entropy();
        self.status = String::from("All secret keys & passphrase buffers volatile-zeroized");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_CLEAR_KEYS,
            "keys.zeroize",
            "All Secret Keys",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "memory",
            "Volatile-zeroized all passphrase, confirm, and HMAC key material",
        );
    }

    pub fn generate_strong_passphrase(&mut self) {
        self.reseed_entropy();
        let ctr = self.entropy_seq as u32;
        let mut generated = generate_passphrase_from_seed(&self.entropy_pool, ctr);
        zeroize_string(&mut self.passphrase);
        zeroize_string(&mut self.confirm_passphrase);
        self.passphrase.push_str(&generated);
        self.confirm_passphrase.push_str(&generated);
        zeroize_string(&mut generated);
        let st = self.passphrase_strength();
        self.status = format!(
            "Generated CSPRNG passphrase into masked fields ({}, ~{} bits)",
            st.label, st.entropy_bits
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_GEN_PASS,
            "pass.generate",
            "CSPRNG Passphrase",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "keygen",
            &format!("Generated masked CSPRNG passphrase (~{} bits)", st.entropy_bits),
        );
    }

    pub fn load_demo_passphrase(&mut self) {
        zeroize_string(&mut self.passphrase);
        zeroize_string(&mut self.confirm_passphrase);
        self.passphrase.push_str(DEMO_SHOWCASE_KEY);
        self.confirm_passphrase.push_str(DEMO_SHOWCASE_KEY);
        let st = self.passphrase_strength();
        self.status = format!(
            "Loaded showcase demo vault key (masked, ~{} bits — ready to decrypt vault_demo.fmcrypt)",
            st.entropy_bits
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_DEMO_KEY,
            "pass.demo",
            "Demo Vault Key",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "vault_demo.fmcrypt",
            "Loaded built-in showcase demo vault key into masked fields",
        );
    }

    pub fn load_demo_hmac_key(&mut self) {
        zeroize_string(&mut self.hmac_key);
        self.hmac_key.push_str(DEMO_HMAC_KEY);
        self.status = String::from("Loaded showcase demo HMAC key into masked field");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_HMAC_DEMO_KEY,
            "hmac.demo",
            "Demo HMAC Key",
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            "hmac",
            "Loaded built-in showcase HMAC signing key (masked)",
        );
    }

    fn reseed_entropy(&mut self) {
        self.entropy_seq = self.entropy_seq.wrapping_add(1);
        let fresh = platform_entropy_32(self.entropy_seq);
        let mut mix = [0u8; 64];
        mix[..32].copy_from_slice(&self.entropy_pool);
        mix[32..64].copy_from_slice(&fresh);
        self.entropy_pool = sha256(&mix);
        zeroize_bytes(&mut mix);
    }

    fn next_salt_and_nonce(&mut self) -> ([u8; 16], [u8; 12]) {
        self.reseed_entropy();
        let ctr = self.entropy_seq as u32;
        let mut n = [0u8; 12];
        n[0..8].copy_from_slice(&self.entropy_seq.to_le_bytes());
        n[8..12].copy_from_slice(b"SALT");
        let mut blk = chacha20_block(&self.entropy_pool, ctr, &n);
        let mut salt = [0u8; 16];
        let mut nonce = [0u8; 12];
        salt.copy_from_slice(&blk[0..16]);
        nonce.copy_from_slice(&blk[16..28]);
        zeroize_bytes(&mut blk);
        (salt, nonce)
    }

    // ========================================================================
    // Workspace & /home File Management
    // ========================================================================

    pub fn reset_showcase(&mut self) {
        self.items = build_showcase_items();
        self.next_item_id = 5;
        self.selected_id = 1;
        self.scope = FileScope::All;
        self.file_filter.clear();
        self.file_scroll = 0;
        self.target_path_input = String::from("/home/quarterly_budget.csv");
        self.compare_status = CompareStatus::Idle;
        self.shred_confirmed = false;
        self.last_shred_receipt = None;
        if let Some(vault) = self.items.iter().find(|it| it.id == 4) {
            self.last_inspected_name = vault.name.clone();
            self.last_inspected_header = vault.fmcrypt_header.clone();
        }
        self.status = String::from("Showcase reset to 4 preloaded items");
        self.push_audit(
            AuditCategory::Security,
            true,
            "workspace",
            "Reset workspace to 4 preloaded showcase items",
        );
    }

    pub fn filtered_item_indices(&self) -> Vec<usize> {
        let q = self.file_filter.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (i, it) in self.items.iter().enumerate() {
            let scope_ok = match self.scope {
                FileScope::All => true,
                FileScope::Demo => it.source == ItemSource::Demo,
                FileScope::HomeDisk => it.on_disk || it.source == ItemSource::HomeDisk,
                FileScope::Encrypted => it.is_encrypted(),
            };
            if !scope_ok {
                continue;
            }
            if !q.is_empty() {
                let name_l = it.name.to_ascii_lowercase();
                let path_l = it.path.to_ascii_lowercase();
                if !name_l.contains(&q) && !path_l.contains(&q) {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    pub fn visible_file_count(&self) -> usize {
        let total = self.filtered_item_indices().len();
        total.saturating_sub(self.file_scroll).min(VISIBLE_FILE_ROWS)
    }

    pub fn clamp_file_scroll(&mut self) {
        let total = self.filtered_item_indices().len();
        let max_scroll = total.saturating_sub(VISIBLE_FILE_ROWS);
        if self.file_scroll > max_scroll {
            self.file_scroll = max_scroll;
        }
    }

    pub fn selected_item(&self) -> Option<&WorkspaceItem> {
        self.items
            .iter()
            .find(|it| it.id == self.selected_id)
            .or_else(|| self.items.first())
    }

    pub fn selected_item_mut(&mut self) -> Option<&mut WorkspaceItem> {
        let sid = self.selected_id;
        if let Some(pos) = self.items.iter().position(|it| it.id == sid) {
            return self.items.get_mut(pos);
        }
        self.items.first_mut()
    }

    pub fn select_visible_row(&mut self, row: usize) -> bool {
        let filtered = self.filtered_item_indices();
        let idx = self.file_scroll + row;
        if let Some(&item_idx) = filtered.get(idx) {
            let item = &self.items[item_idx];
            self.selected_id = item.id;
            self.target_path_input = item.path.clone();
            self.shred_confirmed = false;
            if let Some(hdr) = item.fmcrypt_header.clone() {
                self.last_inspected_name = item.name.clone();
                self.last_inspected_header = Some(hdr);
            }
            self.compare_status = CompareStatus::Idle;
            self.status = format!(
                "Selected {} ({} B, {})",
                item.name,
                item.data.len(),
                item.aead_state.badge()
            );
            return true;
        }
        false
    }

    pub fn select_item_by_id(&mut self, id: u32) -> bool {
        if let Some(item) = self.items.iter().find(|it| it.id == id) {
            let name = item.name.clone();
            let path = item.path.clone();
            let size = item.data.len();
            let badge = item.aead_state.badge();
            let hdr = item.fmcrypt_header.clone();
            self.selected_id = id;
            self.target_path_input = path;
            self.shred_confirmed = false;
            if let Some(h) = hdr {
                self.last_inspected_name = name.clone();
                self.last_inspected_header = Some(h);
            }
            self.status = format!("Selected {name} ({size} B, {badge})");
            return true;
        }
        false
    }

    fn upsert_workspace_item(
        &mut self,
        path: String,
        source: ItemSource,
        on_disk: bool,
        data: Vec<u8>,
    ) -> u32 {
        let name = basename_of(&path);
        if let Some(existing) = self.items.iter_mut().find(|it| it.path == path) {
            existing.name = name;
            existing.data = data;
            existing.on_disk = existing.on_disk || on_disk;
            existing.shredded = false;
            existing.aead_state = AeadVerifyState::Plaintext;
            existing.recompute_metadata();
            return existing.id;
        }
        let id = self.next_item_id;
        self.next_item_id += 1;
        let item = WorkspaceItem::from_bytes(id, name, path, source, on_disk, data);
        self.items.push(item);
        id
    }

    pub fn refresh_home_dir<F: FileOps>(&mut self, fs: &F) -> usize {
        let Ok(entries) = fs.list_dir("/home") else {
            self.status = String::from("/home scan unavailable (using showcase workspace)");
            return 0;
        };
        let mut loaded = 0usize;
        for ent in entries {
            if ent.is_dir || ent.name.starts_with('.') {
                continue;
            }
            let full = format!("/home/{}", ent.name);
            if let Ok(bytes) = fs.read_file(&full, MAX_READ_FILE_BYTES) {
                self.upsert_workspace_item(full, ItemSource::HomeDisk, true, bytes);
                loaded += 1;
            }
        }
        self.clamp_file_scroll();
        self.status = format!("Scanned /home: {loaded} file(s) synced ({} total)", self.items.len());
        self.push_audit(
            AuditCategory::Security,
            true,
            "/home",
            &format!("Refreshed /home directory listing ({loaded} disk file(s))"),
        );
        loaded
    }

    pub fn open_target_path<F: FileOps>(&mut self, fs: &F) -> Result<(), String> {
        let path = self.target_path_input.trim().to_string();
        if path.is_empty() || !path.starts_with('/') {
            let msg = String::from("Path must start with '/' (e.g. /home/secret.txt)");
            self.status = msg.clone();
            return Err(msg);
        }
        let bytes = fs.read_file(&path, MAX_READ_FILE_BYTES).map_err(|e| {
            self.status = format!("Open failed for {path}: {e}");
            e
        })?;
        let id = self.upsert_workspace_item(path.clone(), ItemSource::HomeDisk, true, bytes);
        self.select_item_by_id(id);
        self.push_audit(
            AuditCategory::Security,
            true,
            &path,
            &format!("Loaded disk file {} into workspace", basename_of(&path)),
        );
        Ok(())
    }

    pub fn sync_selected_to_home<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let (path, data, id) = match self.selected_item() {
            Some(it) => (it.path.clone(), it.data.clone(), it.id),
            None => return Err(String::from("No file selected")),
        };
        fs.write_file(&path, &data).map_err(|e| {
            self.status = format!("Sync failed: {e}");
            e
        })?;
        if let Some(it) = self.items.iter_mut().find(|x| x.id == id) {
            it.on_disk = true;
        }
        self.status = format!("Synced {} ({} B) to /home disk", basename_of(&path), data.len());
        self.push_audit(
            AuditCategory::Security,
            true,
            &path,
            &format!("Wrote {} B to {path}", data.len()),
        );
        Ok(path)
    }

    pub fn create_sample_home_note<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = String::from("/home/secret_note.txt");
        let content = format!(
            "FreeModOS FileCrypt Scratch Note #{}\nCreated for AEAD encryption, SHA-256 verification, and 3-pass shred testing.\nClassification: LOCAL-DEMO\n",
            self.next_item_id
        );
        let wrote_disk = fs.write_file(&path, content.as_bytes()).is_ok();
        let id = self.upsert_workspace_item(
            path.clone(),
            if wrote_disk {
                ItemSource::HomeDisk
            } else {
                ItemSource::Generated
            },
            wrote_disk,
            content.into_bytes(),
        );
        self.select_item_by_id(id);
        self.status = format!(
            "Created {path} ({})",
            if wrote_disk { "saved on /home" } else { "in workspace" }
        );
        self.push_audit(
            AuditCategory::Security,
            true,
            &path,
            "Created fresh scratch note /home/secret_note.txt",
        );
        Ok(path)
    }

    // ========================================================================
    // Tab 0: RFC 8439 ChaCha20-Poly1305 Encrypt / Decrypt / Inspect
    // ========================================================================

    pub fn encrypt_selected<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        if self.passphrase.is_empty() {
            let msg = String::from("Enter a passphrase before encrypting (masked input)");
            self.status = msg.clone();
            self.push_audit(AuditCategory::Aead, false, "encrypt", "Blocked: empty passphrase");
            return Err(msg);
        }
        if self.require_confirm && !self.passphrases_match() {
            let msg = String::from("Passphrase confirmation mismatch — verify masked inputs");
            self.status = msg.clone();
            self.push_audit(
                AuditCategory::Aead,
                false,
                "encrypt",
                "Blocked: confirm passphrase did not match",
            );
            return Err(msg);
        }
        let (src_path, src_name, src_data) = match self.selected_item() {
            Some(it) => (it.path.clone(), it.name.clone(), it.data.clone()),
            None => return Err(String::from("No file selected")),
        };

        let (salt, nonce) = self.next_salt_and_nonce();
        let iters = self.kdf_preset.iterations();
        let bind_aad = self.bind_header_aad;

        let (blob, hdr) = encrypt_fmcrypt(
            &src_data,
            self.passphrase.as_bytes(),
            iters,
            salt,
            nonce,
            bind_aad,
        )
        .map_err(|e| {
            let msg = String::from(e.as_str());
            self.status = format!("Encrypt error: {msg}");
            msg
        })?;

        if self.auto_verify_roundtrip {
            let (check_pt, _) = decrypt_fmcrypt(&blob, self.passphrase.as_bytes()).map_err(|e| {
                let msg = format!("Post-encrypt verification failed: {}", e.as_str());
                self.status = msg.clone();
                msg
            })?;
            if check_pt != src_data {
                let msg = String::from("Post-encrypt round-trip mismatch");
                self.status = msg.clone();
                return Err(msg);
            }
        }

        let out_path = if src_path.ends_with(".fmcrypt") {
            format!("{src_path}.fmcrypt")
        } else {
            format!("{src_path}.fmcrypt")
        };
        let wrote_disk = if self.save_output_to_home {
            fs.write_file(&out_path, &blob).is_ok()
        } else {
            false
        };

        let out_id = self.upsert_workspace_item(
            out_path.clone(),
            ItemSource::Generated,
            wrote_disk,
            blob.clone(),
        );
        if let Some(it) = self.items.iter_mut().find(|x| x.id == out_id) {
            it.aead_state = AeadVerifyState::AuthenticatedOk;
        }

        self.last_inspected_name = basename_of(&out_path);
        self.last_inspected_header = Some(hdr.clone());
        self.last_output_path = out_path.clone();
        self.last_output_item_id = Some(out_id);
        self.last_aead_note = format!(
            "Encrypted {src_name} -> {} ({} B, PBKDF2-{iters}, Tag {}...)",
            basename_of(&out_path),
            blob.len(),
            &to_hex(&hdr.tag)[..16]
        );
        self.status = format!(
            "Encrypted -> {} ({} B, ChaCha20-Poly1305{})",
            out_path,
            blob.len(),
            if wrote_disk { ", saved" } else { "" }
        );
        self.push_audit(
            AuditCategory::Aead,
            true,
            &out_path,
            &format!(
                "Encrypted {} ({} B) -> {} ({} B) [PBKDF2-{iters}, AAD={}]",
                src_name,
                src_data.len(),
                basename_of(&out_path),
                blob.len(),
                if bind_aad { "ON" } else { "OFF" }
            ),
        );
        Ok(out_path)
    }

    pub fn decrypt_selected<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        if self.passphrase.is_empty() {
            let msg = String::from("Enter passphrase before decrypting (or click Demo Key for vault_demo.fmcrypt)");
            self.status = msg.clone();
            self.push_audit(AuditCategory::Aead, false, "decrypt", "Blocked: empty passphrase");
            return Err(msg);
        }
        let (src_id, src_path, src_name, src_data) = match self.selected_item() {
            Some(it) => (it.id, it.path.clone(), it.name.clone(), it.data.clone()),
            None => return Err(String::from("No file selected")),
        };

        match decrypt_fmcrypt(&src_data, self.passphrase.as_bytes()) {
            Ok((plaintext, hdr)) => {
                if let Some(it) = self.items.iter_mut().find(|x| x.id == src_id) {
                    it.aead_state = AeadVerifyState::AuthenticatedOk;
                }
                let out_path = if let Some(stem) = src_path.strip_suffix(".fmcrypt") {
                    format!("{stem}.dec")
                } else {
                    format!("{src_path}.dec")
                };
                let wrote_disk = if self.save_output_to_home {
                    fs.write_file(&out_path, &plaintext).is_ok()
                } else {
                    false
                };
                let out_id = self.upsert_workspace_item(
                    out_path.clone(),
                    ItemSource::Generated,
                    wrote_disk,
                    plaintext.clone(),
                );
                self.last_inspected_name = src_name.clone();
                self.last_inspected_header = Some(hdr.clone());
                self.last_output_path = out_path.clone();
                self.last_output_item_id = Some(out_id);
                self.last_aead_note = format!(
                    "AEAD AUTH OK: Decrypted {src_name} -> {} ({} B, Tag {}... verified)",
                    basename_of(&out_path),
                    plaintext.len(),
                    &to_hex(&hdr.tag)[..16]
                );
                self.status = format!(
                    "Decrypted -> {} ({} B, Poly1305 verified{})",
                    out_path,
                    plaintext.len(),
                    if wrote_disk { ", saved" } else { "" }
                );
                self.push_audit(
                    AuditCategory::Aead,
                    true,
                    &out_path,
                    &format!(
                        "Decrypted {} -> {} ({} B, Poly1305 tag authentic)",
                        src_name,
                        basename_of(&out_path),
                        plaintext.len()
                    ),
                );
                Ok(out_path)
            }
            Err(e) => {
                if let Some(it) = self.items.iter_mut().find(|x| x.id == src_id) {
                    if it.is_encrypted() {
                        it.aead_state = AeadVerifyState::TamperOrWrongKey;
                    }
                }
                let msg = String::from(e.as_str());
                self.last_aead_note = format!("DECRYPT REJECTED ({src_name}): {msg}");
                self.status = format!("Decrypt rejected: {msg}");
                self.push_audit(
                    AuditCategory::Aead,
                    false,
                    &src_path,
                    &format!("Decrypt rejected for {src_name}: {msg}"),
                );
                Err(msg)
            }
        }
    }

    pub fn verify_selected_aead_tag(&mut self) -> Result<(), String> {
        let (src_id, src_name, src_path, src_data) = match self.selected_item() {
            Some(it) => (it.id, it.name.clone(), it.path.clone(), it.data.clone()),
            None => return Err(String::from("No file selected")),
        };
        let hdr = parse_fmcrypt_header(&src_data).map_err(|e| {
            let msg = format!("Not a valid FMCR1 container: {}", e.as_str());
            self.status = msg.clone();
            msg
        })?;
        self.last_inspected_name = src_name.clone();
        self.last_inspected_header = Some(hdr.clone());

        if self.passphrase.is_empty() {
            self.last_aead_note = format!(
                "FMCR1 Header Valid ({src_name}): PBKDF2-{}, {} B ct. Enter key to verify Poly1305 tag.",
                hdr.iterations, hdr.ciphertext_len
            );
            self.status = format!("Inspected {src_name} header (enter passphrase to authenticate tag)");
            return Ok(());
        }

        match decrypt_fmcrypt(&src_data, self.passphrase.as_bytes()) {
            Ok((mut pt, _)) => {
                zeroize_bytes(&mut pt);
                if let Some(it) = self.items.iter_mut().find(|x| x.id == src_id) {
                    it.aead_state = AeadVerifyState::AuthenticatedOk;
                }
                self.last_aead_note = format!(
                    "POLY1305 TAG AUTHENTIC ({src_name}): {} B payload verified cleanly.",
                    hdr.ciphertext_len
                );
                self.status = format!("AEAD Tag VERIFIED for {src_name}");
                self.push_audit(
                    AuditCategory::Aead,
                    true,
                    &src_path,
                    &format!("Verified Poly1305 AEAD tag on {src_name}"),
                );
                Ok(())
            }
            Err(e) => {
                if let Some(it) = self.items.iter_mut().find(|x| x.id == src_id) {
                    it.aead_state = AeadVerifyState::TamperOrWrongKey;
                }
                let msg = String::from(e.as_str());
                self.last_aead_note = format!("POLY1305 TAG REJECTED ({src_name}): {msg}");
                self.status = format!("Tag check FAILED: {msg}");
                self.push_audit(
                    AuditCategory::Aead,
                    false,
                    &src_path,
                    &format!("Poly1305 AEAD tag failed on {src_name}: {msg}"),
                );
                Err(msg)
            }
        }
    }

    /// Clone a sealed `.fmcrypt` container (using selected item or `vault_demo.fmcrypt`)
    /// and flip 1 ciphertext bit to demonstrate real Poly1305 tamper rejection!
    pub fn run_tamper_test(&mut self) {
        let candidate = self
            .selected_item()
            .filter(|it| it.is_encrypted())
            .or_else(|| self.items.iter().find(|it| it.is_encrypted()))
            .cloned();

        let Some(item) = candidate else {
            self.status = String::from("No .fmcrypt container available to tamper-test");
            return;
        };

        let mut tampered = item.data.clone();
        if tampered.len() > 41 {
            tampered[40] ^= 0x01; // Flip exactly 1 bit of ciphertext
        }
        let key_bytes = if !self.passphrase.is_empty() {
            self.passphrase.as_bytes()
        } else {
            DEMO_SHOWCASE_KEY.as_bytes()
        };
        let rejected = decrypt_fmcrypt(&tampered, key_bytes).is_err();
        let hdr = parse_fmcrypt_header(&tampered).ok();
        self.last_inspected_name = format!("{} [1-bit flipped]", item.name);
        self.last_inspected_header = hdr;
        self.last_aead_note = if rejected {
            format!(
                "TAMPER TEST PASSED: 1-bit flip in {} cleanly rejected by Poly1305 AEAD!",
                item.name
            )
        } else {
            String::from("TAMPER TEST UNEXPECTED: verify key state")
        };
        self.status = if rejected {
            format!("Tamper test: 1-bit flip in {} REJECTED by Poly1305 AEAD", item.name)
        } else {
            String::from("Tamper test inconclusive")
        };
        self.push_audit(
            AuditCategory::Aead,
            rejected,
            &item.path,
            &format!("1-bit ciphertext tamper test on {}: Poly1305 rejected={rejected}", item.name),
        );
    }

    pub fn run_roundtrip_selftest<F: FileOps>(&mut self, fs: &mut F) {
        if self.passphrase.is_empty() {
            self.load_demo_passphrase();
        }
        let target_is_enc = self
            .selected_item()
            .map(|it| it.is_encrypted())
            .unwrap_or(false);
        if target_is_enc {
            let _ = self.decrypt_selected(fs);
        } else if let Ok(enc_path) = self.encrypt_selected(fs) {
            if let Some(out_id) = self.last_output_item_id {
                let prev_id = self.selected_id;
                self.selected_id = out_id;
                let dec_res = self.decrypt_selected(fs);
                self.selected_id = prev_id;
                if let Ok(dec_path) = dec_res {
                    self.status = format!(
                        "Round-trip OK: {} -> {} verified!",
                        basename_of(&enc_path),
                        basename_of(&dec_path)
                    );
                }
            }
        }
    }

    pub fn inspect_selected_container(&mut self) {
        let Some(it) = self.selected_item().cloned() else {
            return;
        };
        if let Some(hdr) = it.fmcrypt_header {
            self.last_inspected_name = it.name.clone();
            self.last_inspected_header = Some(hdr.clone());
            self.last_aead_note = format!(
                "Inspected {}: FMCR1, PBKDF2-{}, {} B ciphertext, AAD={}",
                it.name,
                hdr.iterations,
                hdr.ciphertext_len,
                if hdr.bind_aad() { "BOUND" } else { "NONE" }
            );
            self.status = format!("Inspected FMCR1 container {}", it.name);
        } else {
            self.last_aead_note = format!(
                "{} is plaintext ({} B, SHA-256 {}...). Click Encrypt -> .fmcrypt to seal.",
                it.name,
                it.data.len(),
                &it.sha256_hex[..16]
            );
            self.status = format!("{} is plaintext (ready to encrypt)", it.name);
        }
    }

    pub fn select_last_output(&mut self) {
        if let Some(id) = self.last_output_item_id {
            if self.select_item_by_id(id) {
                return;
            }
        }
        self.status = String::from("No recent output file in workspace");
    }

    pub fn copy_inspected_tag_hex(&mut self) {
        if let Some(hdr) = &self.last_inspected_header {
            let hex = to_hex(&hdr.tag);
            self.pending_clipboard = Some(hex);
            self.status = String::from("Copied 16-byte Poly1305 AEAD tag hex to clipboard");
        } else {
            self.status = String::from("No AEAD container inspected yet");
        }
    }

    // ========================================================================
    // Tab 1: Multi-Algorithm Checksums, Expected Compare, Manifest & HMAC .mac
    // ========================================================================

    pub fn active_digest_hex(&self) -> String {
        let Some(it) = self.selected_item() else {
            return String::new();
        };
        match self.hash_algo {
            HashAlgo::Sha256 => it.sha256_hex.clone(),
            HashAlgo::Sha512_256 => it.sha512_256_hex.clone(),
            HashAlgo::Crc32 => it.crc32_hex.clone(),
            HashAlgo::HmacSha256 => {
                if !self.last_mac_hex.is_empty() && self.last_mac_target == it.name {
                    self.last_mac_hex.clone()
                } else if let Some(key) = self.effective_hmac_key_bytes() {
                    to_hex(&hmac_sha256(key, &it.data))
                } else {
                    String::new()
                }
            }
        }
    }

    pub fn recompute_selected_hashes(&mut self) {
        if let Some(it) = self.selected_item_mut() {
            it.recompute_metadata();
            let name = it.name.clone();
            let prefix = it.sha256_hex[..16].to_string();
            self.status = format!("Recomputed digests for {name} (SHA-256: {prefix}...)");
            self.push_audit(
                AuditCategory::HashMac,
                true,
                &name,
                &format!("Computed SHA-256/SHA-512-256/CRC-32 for {name}"),
            );
        }
        if !self.expected_hash_input.trim().is_empty() {
            self.compare_expected_hash();
        }
    }

    pub fn copy_digest(&mut self, algo: HashAlgo) {
        let Some(it) = self.selected_item() else {
            return;
        };
        let val = match algo {
            HashAlgo::Sha256 => it.sha256_hex.clone(),
            HashAlgo::Sha512_256 => it.sha512_256_hex.clone(),
            HashAlgo::Crc32 => it.crc32_hex.clone(),
            HashAlgo::HmacSha256 => self.last_mac_hex.clone(),
        };
        if val.is_empty() {
            self.status = format!("No {} digest available to copy", algo.label());
            return;
        }
        self.pending_clipboard = Some(val);
        self.status = format!("Copied {} hex digest to clipboard", algo.label());
    }

    pub fn fill_expected_with_current(&mut self) {
        let cur = self.active_digest_hex();
        if cur.is_empty() {
            self.status = String::from("Compute digest or set HMAC key first");
            return;
        }
        self.expected_hash_input = cur;
        self.compare_expected_hash();
    }

    pub fn clear_expected_hash(&mut self) {
        self.expected_hash_input.clear();
        self.compare_status = CompareStatus::Idle;
        self.status = String::from("Cleared expected hash input");
    }

    pub fn mutate_expected_hash(&mut self) {
        if self.expected_hash_input.trim().is_empty() {
            self.expected_hash_input = self.active_digest_hex();
        }
        let mut norm = normalize_hex(&self.expected_hash_input);
        if let Some(last) = norm.pop() {
            let flipped = if last == '0' { '1' } else { '0' };
            norm.push(flipped);
            self.expected_hash_input = norm;
            self.compare_expected_hash();
        }
    }

    pub fn compare_expected_hash(&mut self) -> CompareStatus {
        let exp = normalize_hex(&self.expected_hash_input);
        if exp.is_empty() {
            self.compare_status = CompareStatus::Idle;
            self.status = String::from("Paste an expected hex hash to compare");
            return CompareStatus::Idle;
        }
        let actual = normalize_hex(&self.active_digest_hex());
        let matched = !actual.is_empty() && ct_eq(exp.as_bytes(), actual.as_bytes());
        self.compare_status = if matched {
            CompareStatus::Match
        } else {
            CompareStatus::Mismatch
        };
        let fname = self
            .selected_item()
            .map(|it| it.name.clone())
            .unwrap_or_else(|| String::from("target"));
        self.status = format!(
            "{} compare on {fname}: {}",
            self.hash_algo.label(),
            self.compare_status.badge()
        );
        self.push_audit(
            AuditCategory::HashMac,
            matched,
            &fname,
            &format!(
                "Expected {} comparison: {}",
                self.hash_algo.label(),
                self.compare_status.badge()
            ),
        );
        self.compare_status
    }

    pub fn export_sha256_manifest<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let mut text = String::from("# FileCrypt SHA-256 Checksum Manifest\n");
        let mut count = 0usize;
        for it in &self.items {
            if it.shredded {
                continue;
            }
            text.push_str(&format!("{}  {}\n", it.sha256_hex, it.name));
            count += 1;
        }
        fs.write_file(DEFAULT_MANIFEST_PATH, text.as_bytes())
            .map_err(|e| {
                self.status = format!("Manifest write failed: {e}");
                e
            })?;
        self.upsert_workspace_item(
            String::from(DEFAULT_MANIFEST_PATH),
            ItemSource::HomeDisk,
            true,
            text.into_bytes(),
        );
        self.status = format!("Exported {count} SHA-256 entries -> {DEFAULT_MANIFEST_PATH}");
        self.push_audit(
            AuditCategory::HashMac,
            true,
            DEFAULT_MANIFEST_PATH,
            &format!("Exported SHA-256 manifest with {count} entries"),
        );
        Ok(String::from(DEFAULT_MANIFEST_PATH))
    }

    pub fn verify_sha256_manifest<F: FileOps>(&mut self, fs: &F) -> Result<(usize, usize), String> {
        let bytes = fs
            .read_file(DEFAULT_MANIFEST_PATH, MAX_READ_FILE_BYTES)
            .map_err(|e| {
                self.status = format!("Manifest read failed ({DEFAULT_MANIFEST_PATH}): {e}");
                e
            })?;
        let text = core::str::from_utf8(&bytes).unwrap_or("");
        let mut ok_cnt = 0usize;
        let mut fail_cnt = 0usize;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            let Some(hex_part) = parts.next() else { continue };
            let Some(file_part) = parts.next() else { continue };
            let exp = normalize_hex(hex_part);
            let fname = file_part.trim_start_matches('*');
            if let Some(it) = self.items.iter().find(|x| x.name == fname || x.path == fname) {
                if ct_eq(exp.as_bytes(), it.sha256_hex.as_bytes()) {
                    ok_cnt += 1;
                } else {
                    fail_cnt += 1;
                }
            } else {
                fail_cnt += 1;
            }
        }
        self.compare_status = if fail_cnt == 0 && ok_cnt > 0 {
            CompareStatus::Match
        } else {
            CompareStatus::Mismatch
        };
        self.status = format!(
            "Manifest verify ({DEFAULT_MANIFEST_PATH}): {ok_cnt} OK, {fail_cnt} failed"
        );
        self.push_audit(
            AuditCategory::HashMac,
            fail_cnt == 0 && ok_cnt > 0,
            DEFAULT_MANIFEST_PATH,
            &format!("Verified SHA-256 manifest: {ok_cnt} passed, {fail_cnt} failed"),
        );
        Ok((ok_cnt, fail_cnt))
    }

    fn effective_hmac_key_bytes(&self) -> Option<&[u8]> {
        if !self.hmac_key.is_empty() {
            Some(self.hmac_key.as_bytes())
        } else if self.hmac_fallback_passphrase && !self.passphrase.is_empty() {
            Some(self.passphrase.as_bytes())
        } else {
            None
        }
    }

    pub fn sign_selected_hmac<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let Some(key_slice) = self.effective_hmac_key_bytes() else {
            let msg = String::from("Enter an HMAC signing key (or click Use Demo Key)");
            self.status = msg.clone();
            return Err(msg);
        };
        let key_copy: Vec<u8> = key_slice.to_vec();
        let (path, name, data) = match self.selected_item() {
            Some(it) => (it.path.clone(), it.name.clone(), it.data.clone()),
            None => return Err(String::from("No file selected")),
        };
        let mac = hmac_sha256(&key_copy, &data);
        let mut kc = key_copy;
        zeroize_bytes(&mut kc);

        let mac_hex = to_hex(&mac);
        let mac_path = format!("{path}.mac");
        let mac_text = format_mac_file(&name, data.len(), &mac_hex);
        let wrote_disk = fs.write_file(&mac_path, mac_text.as_bytes()).is_ok();
        self.upsert_workspace_item(
            mac_path.clone(),
            ItemSource::Generated,
            wrote_disk,
            mac_text.into_bytes(),
        );
        self.last_mac_hex = mac_hex.clone();
        self.last_mac_path = mac_path.clone();
        self.last_mac_target = name.clone();
        self.mac_status = MacStatus::Signed;
        self.status = format!(
            "Signed {name} -> {} (HMAC-SHA256 {}...)",
            basename_of(&mac_path),
            &mac_hex[..16]
        );
        self.push_audit(
            AuditCategory::HashMac,
            true,
            &mac_path,
            &format!("Signed {name} with detached HMAC-SHA256 (.mac)"),
        );
        Ok(mac_path)
    }

    pub fn verify_selected_hmac<F: FileOps>(&mut self, fs: &F) -> Result<bool, String> {
        let Some(key_slice) = self.effective_hmac_key_bytes() else {
            let msg = String::from("Enter an HMAC signing key to verify .mac signature");
            self.status = msg.clone();
            return Err(msg);
        };
        let mut key_copy = key_slice.to_vec();
        let (path, name, data) = match self.selected_item() {
            Some(it) => (it.path.clone(), it.name.clone(), it.data.clone()),
            None => {
                zeroize_bytes(&mut key_copy);
                return Err(String::from("No file selected"));
            }
        };

        let mac_path = format!("{path}.mac");
        let mac_raw = if let Ok(disk_bytes) = fs.read_file(&mac_path, 65_536) {
            disk_bytes
        } else if let Some(ws_mac) = self.items.iter().find(|x| x.path == mac_path) {
            ws_mac.data.clone()
        } else if !self.last_mac_hex.is_empty() && self.last_mac_target == name {
            format_mac_file(&name, data.len(), &self.last_mac_hex).into_bytes()
        } else {
            zeroize_bytes(&mut key_copy);
            let msg = format!("Detached signature not found: {mac_path}");
            self.mac_status = MacStatus::Unsigned;
            self.status = msg.clone();
            return Err(msg);
        };

        let mac_text = core::str::from_utf8(&mac_raw).unwrap_or("");
        let Some((expected_hex, _)) = parse_mac_file(mac_text) else {
            zeroize_bytes(&mut key_copy);
            let msg = format!("Malformed .mac signature file: {mac_path}");
            self.mac_status = MacStatus::InvalidMac;
            self.status = msg.clone();
            return Err(msg);
        };

        let computed = hmac_sha256(&key_copy, &data);
        zeroize_bytes(&mut key_copy);
        let computed_hex = to_hex(&computed);
        let valid = ct_eq(expected_hex.as_bytes(), computed_hex.as_bytes());

        self.last_mac_hex = expected_hex;
        self.last_mac_path = mac_path.clone();
        self.last_mac_target = name.clone();
        self.mac_status = if valid {
            MacStatus::VerifiedOk
        } else {
            MacStatus::InvalidMac
        };
        self.status = format!(
            "HMAC-SHA256 verify on {name}: {}",
            self.mac_status.badge()
        );
        self.push_audit(
            AuditCategory::HashMac,
            valid,
            &mac_path,
            &format!("Verified detached HMAC-SHA256 for {name}: {}", self.mac_status.badge()),
        );
        Ok(valid)
    }

    pub fn load_mac_for_selected<F: FileOps>(&mut self, fs: &F) {
        let Some(it) = self.selected_item().cloned() else {
            return;
        };
        let mac_path = format!("{}.mac", it.path);
        let bytes = fs
            .read_file(&mac_path, 65_536)
            .ok()
            .or_else(|| self.items.iter().find(|x| x.path == mac_path).map(|x| x.data.clone()));
        if let Some(raw) = bytes {
            if let Some((hex, _)) = parse_mac_file(core::str::from_utf8(&raw).unwrap_or("")) {
                self.last_mac_hex = hex;
                self.last_mac_path = mac_path.clone();
                self.last_mac_target = it.name.clone();
                self.mac_status = MacStatus::Signed;
                self.status = format!("Loaded detached signature {}", basename_of(&mac_path));
                return;
            }
        }
        self.status = format!("No detached signature found at {mac_path}");
    }

    // ========================================================================
    // Tab 2: 3-Pass Secure Shredder & Cryptographic Audit Report
    // ========================================================================

    pub fn stage_shred_test_file<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = String::from(DEFAULT_SHRED_STAGE_PATH);
        let payload = b"SENSITIVE_TEMP_EXPORT_DATA_DO_NOT_ARCHIVE\n\
AccountBatch=DEMO-99182\n\
SessionScratch=7f9a22b18c44e019\n\
Ready for 3-pass overwrite (0x00 -> 0xFF -> ChaCha20 PRNG).\n";
        fs.write_file(&path, payload).map_err(|e| {
            self.status = format!("Stage failed: {e}");
            e
        })?;
        let id = self.upsert_workspace_item(
            path.clone(),
            ItemSource::HomeDisk,
            true,
            payload.to_vec(),
        );
        self.select_item_by_id(id);
        self.shred_confirmed = false;
        self.status = format!("Staged {path} ({} B on /home) — check Confirm to arm shredder", payload.len());
        self.push_audit(
            AuditCategory::Shred,
            true,
            &path,
            &format!("Staged {path} ({} B) on /home for 3-pass shred", payload.len()),
        );
        Ok(path)
    }

    /// Execute 3-pass overwrite shredder (`0x00` -> `0xFF` -> deterministic ChaCha20 PRNG)
    /// on the selected `/home` file. Strictly requires `self.shred_confirmed == true`!
    pub fn execute_secure_shred<F: FileOps>(&mut self, fs: &mut F) -> Result<ShredReceipt, String> {
        if !self.shred_confirmed {
            let msg = String::from("SAFETY LOCK: Check 'Confirm 3-Pass Destructive Shred' first!");
            self.status = msg.clone();
            self.push_audit(
                AuditCategory::Shred,
                false,
                &self.target_path_input.clone(),
                "Blocked destructive shred: confirmation checkbox unchecked",
            );
            return Err(msg);
        }

        let target_path = if let Some(it) = self.selected_item() {
            it.path.clone()
        } else {
            self.target_path_input.trim().to_string()
        };
        if !target_path.starts_with("/home/") {
            let msg = String::from("Shredder restricted to /home/* paths for system safety");
            self.status = msg.clone();
            self.shred_confirmed = false;
            return Err(msg);
        }

        // Determine file size on disk (if not yet on disk, check workspace item or fail cleanly)
        let orig_len = match fs.read_file(&target_path, MAX_READ_FILE_BYTES) {
            Ok(bytes) => bytes.len().max(64),
            Err(_) => {
                // If workspace item exists on disk flag false, require it to exist on /home first!
                let msg = format!(
                    "Target {target_path} not on /home disk (click 'Sync to /home' or 'Stage /home Test File')"
                );
                self.status = msg.clone();
                self.shred_confirmed = false;
                self.push_audit(
                    AuditCategory::Shred,
                    false,
                    &target_path,
                    "Skipped shred: target not present on /home disk",
                );
                return Err(msg);
            }
        };

        // Pass 1: 0x00 all-zero overwrite
        let mut buf = vec![0x00u8; orig_len];
        fs.write_file(&target_path, &buf).map_err(|e| {
            self.status = format!("Shred Pass 1 (0x00) failed: {e}");
            e
        })?;
        let pass1_ok = true;

        // Pass 2: 0xFF all-ones overwrite
        for b in &mut buf {
            *b = 0xFF;
        }
        fs.write_file(&target_path, &buf).map_err(|e| {
            self.status = format!("Shred Pass 2 (0xFF) failed: {e}");
            e
        })?;
        let pass2_ok = true;

        // Pass 3: Deterministic ChaCha20 PRNG stream overwrite
        self.reseed_entropy();
        let mut prng_key = sha256(&self.entropy_pool);
        let mut prng_nonce = [0u8; 12];
        prng_nonce[0..8].copy_from_slice(&self.entropy_seq.to_le_bytes());
        prng_nonce[8..12].copy_from_slice(b"SHRD");
        chacha20_fill_prng(&prng_key, &prng_nonce, &mut buf);
        zeroize_bytes(&mut prng_key);

        fs.write_file(&target_path, &buf).map_err(|e| {
            self.status = format!("Shred Pass 3 (ChaCha20) failed: {e}");
            e
        })?;

        let pass3_digest = sha256(&buf);
        let pass3_hex = to_hex(&pass3_digest);
        let mut pass3_ok = true;
        if self.shred_verify_pass3 {
            if let Ok(readback) = fs.read_file(&target_path, orig_len + 16) {
                pass3_ok = readback.len() == buf.len() && ct_eq(&readback, &buf);
            } else {
                pass3_ok = false;
            }
        }

        let mut unlinked = false;
        if self.shred_unlink_after {
            if fs.unlink_file(&target_path).is_ok() {
                unlinked = true;
            }
        }

        // Update or wipe workspace representation so original plaintext is gone from memory too!
        if let Some(it) = self.items.iter_mut().find(|x| x.path == target_path) {
            zeroize_bytes(&mut it.data);
            if unlinked {
                it.data.clear();
                it.on_disk = false;
            } else {
                it.data = buf.clone();
                it.on_disk = true;
            }
            it.shredded = true;
            it.aead_state = AeadVerifyState::Plaintext;
            it.recompute_metadata();
        }
        zeroize_bytes(&mut buf);

        // Always disarm guard immediately after execution!
        self.shred_confirmed = false;

        let receipt = ShredReceipt {
            target_path: target_path.clone(),
            bytes_wiped: orig_len,
            pass1_zeros_ok: pass1_ok,
            pass2_ones_ok: pass2_ok,
            pass3_prng_ok: pass3_ok,
            pass3_sha256_prefix: pass3_hex[..16].to_string(),
            unlinked,
        };
        self.last_shred_receipt = Some(receipt.clone());
        self.status = format!(
            "SHREDDED {} ({} B, 3 passes: 0x00->0xFF->ChaCha20{})",
            basename_of(&target_path),
            orig_len,
            if unlinked { ", unlinked" } else { "" }
        );
        self.push_audit(
            AuditCategory::Shred,
            pass1_ok && pass2_ok && pass3_ok,
            &target_path,
            &format!(
                "3-pass overwrite ({orig_len} B: 0x00 -> 0xFF -> ChaCha20, p3={}..., unlinked={unlinked})",
                &pass3_hex[..12]
            ),
        );
        Ok(receipt)
    }

    pub fn verify_shredded_bytes<F: FileOps>(&mut self, fs: &F) {
        let Some(rec) = self.last_shred_receipt.clone() else {
            self.status = String::from("No shred receipt yet — stage & execute a 3-pass shred first");
            return;
        };
        if rec.unlinked {
            let gone = fs.read_file(&rec.target_path, 64).is_err();
            self.status = if gone {
                format!("Verified: {} unlinked & absent from /home", rec.target_path)
            } else {
                format!("Warning: {} still visible on disk", rec.target_path)
            };
            return;
        }
        match fs.read_file(&rec.target_path, MAX_READ_FILE_BYTES) {
            Ok(bytes) => {
                let d = to_hex(&sha256(&bytes));
                let matches = d.starts_with(&rec.pass3_sha256_prefix);
                self.status = format!(
                    "Wiped bytes verify ({}): {} ({} B, sha256={}...)",
                    basename_of(&rec.target_path),
                    if matches { "PASS-3 MATCH" } else { "CHANGED" },
                    bytes.len(),
                    &d[..16]
                );
            }
            Err(e) => {
                self.status = format!("Verify wiped bytes failed: {e}");
            }
        }
    }

    // ========================================================================
    // Audit Trail & Markdown Export (`/home/filecrypt_audit.md`)
    // ========================================================================

    pub fn push_audit(&mut self, category: AuditCategory, ok: bool, target: &str, detail: &str) {
        let seq = self.next_audit_seq;
        self.next_audit_seq += 1;
        if self.audit_log.len() >= MAX_AUDIT_ENTRIES {
            self.audit_log.remove(0);
        }
        self.audit_log.push(AuditEntry {
            seq,
            category,
            ok,
            target: String::from(target),
            detail: String::from(detail),
        });
        self.selected_audit_seq = seq;
        self.clamp_audit_scroll();
        let ts = now_ms();
        let verb = match category {
            AuditCategory::Aead => "aead",
            AuditCategory::HashMac => "hash_mac",
            AuditCategory::Shred => "shred",
            AuditCategory::Security => "security",
        };
        if !ok {
            self.sem_log.log_error(ts, 0, verb, target, detail);
        } else if target.starts_with('/') {
            self.sem_log.log_file(ts, LogActor::App, verb, target, detail);
        } else {
            self.sem_log.log_state(ts, verb, target, detail);
        }
    }

    pub fn filtered_audit_indices(&self) -> Vec<usize> {
        // Newest first
        let mut out = Vec::new();
        for i in (0..self.audit_log.len()).rev() {
            if self.audit_filter.matches(self.audit_log[i].category) {
                out.push(i);
            }
        }
        out
    }

    pub fn visible_audit_count(&self) -> usize {
        let total = self.filtered_audit_indices().len();
        total.saturating_sub(self.audit_scroll).min(VISIBLE_AUDIT_ROWS)
    }

    pub fn clamp_audit_scroll(&mut self) {
        let total = self.filtered_audit_indices().len();
        let max_scroll = total.saturating_sub(VISIBLE_AUDIT_ROWS);
        if self.audit_scroll > max_scroll {
            self.audit_scroll = max_scroll;
        }
    }

    pub fn clear_audit_log(&mut self) {
        self.audit_log.clear();
        self.audit_scroll = 0;
        self.push_audit(
            AuditCategory::Security,
            true,
            "audit",
            "Cleared previous activity log (new audit epoch started)",
        );
        self.status = String::from("Activity log cleared");
    }

    pub fn build_audit_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str("# FileCrypt Cryptographic Audit Report\n\n");
        md.push_str("## Configuration\n");
        md.push_str("- Cipher: RFC 8439 ChaCha20-Poly1305 AEAD (`FMCR1` container)\n");
        md.push_str(&format!(
            "- Key Derivation: PBKDF2-HMAC-SHA256 (`{}` iterations)\n",
            self.kdf_preset.iterations()
        ));
        md.push_str("- Secret Handling: Zero-leak `Role::Password` + `ST_SECRET`, volatile zeroization (NO passphrases or keys recorded)\n\n");

        md.push_str("## Workspace Inventory\n");
        md.push_str("| File | Bytes | State | SHA-256 (first 16 hex) |\n");
        md.push_str("|---|---:|---|---|\n");
        for it in &self.items {
            let short_sha = if it.sha256_hex.len() >= 16 {
                &it.sha256_hex[..16]
            } else {
                &it.sha256_hex
            };
            md.push_str(&format!(
                "| {} | {} | {} | `{}` |\n",
                it.name,
                it.data.len(),
                if it.shredded {
                    "SHREDDED"
                } else {
                    it.aead_state.badge()
                },
                short_sha
            ));
        }

        if let Some(rec) = &self.last_shred_receipt {
            md.push_str("\n## Latest Secure Shred Receipt\n");
            md.push_str(&format!("- Target: `{}` ({} bytes)\n", rec.target_path, rec.bytes_wiped));
            md.push_str(&format!(
                "- Passes: Pass 1 (0x00)={}, Pass 2 (0xFF)={}, Pass 3 (ChaCha20 PRNG)={}\n",
                rec.pass1_zeros_ok, rec.pass2_ones_ok, rec.pass3_prng_ok
            ));
            md.push_str(&format!(
                "- Pass 3 SHA-256 Prefix: `{}...` | Unlinked: {}\n",
                rec.pass3_sha256_prefix, rec.unlinked
            ));
        }

        md.push_str("\n## Cryptographic Activity Log\n");
        for e in &self.audit_log {
            md.push_str(&format!(
                "- `#{:03}` [{}][{}] `{}` — {}\n",
                e.seq,
                e.category.tag(),
                if e.ok { "OK" } else { "FAIL" },
                e.target,
                e.detail
            ));
        }
        md
    }

    pub fn export_audit_report<F: FileOps>(&mut self, fs: &mut F) -> Result<String, String> {
        let path = if self.audit_path_input.trim().starts_with('/') {
            self.audit_path_input.trim().to_string()
        } else {
            String::from(DEFAULT_AUDIT_PATH)
        };
        let md = self.build_audit_markdown();
        fs.write_file(&path, md.as_bytes()).map_err(|e| {
            self.status = format!("Audit export failed: {e}");
            e
        })?;
        self.upsert_workspace_item(path.clone(), ItemSource::HomeDisk, true, md.into_bytes());
        self.status = format!("Exported cryptographic audit report -> {path}");
        self.push_audit(
            AuditCategory::Security,
            true,
            &path,
            &format!("Exported audit report ({} events) to {path}", self.audit_log.len()),
        );
        Ok(path)
    }
}

fn mask_len(n: usize) -> String {
    let clamped = n.min(28);
    let mut s = String::with_capacity(clamped);
    for _ in 0..clamped {
        s.push('*');
    }
    s
}
