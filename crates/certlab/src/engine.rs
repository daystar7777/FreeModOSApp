//! Pure-integer `CertLabDoc` application state machine (compiles on host & bare metal).
//! Enforces ZERO-LEAK secret discipline: `jwt_secret` and `pwd_input` are NEVER placed
//! into `status`, semantic labels/values, UI plaintext, or exported audit files.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, verb_eq, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};
use studio_io::FsBackend;

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

/// Detect PEM/OpenSSH private key headers or material (case-insensitive) so private keys
/// are strictly redacted and never leaked into semantic trees, status lines, or logs.
pub fn contains_private_key_material(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("private key")
        || lower.contains("-----begin rsa private")
        || lower.contains("-----begin ec private")
        || lower.contains("-----begin openssh private")
        || lower.contains("-----begin encrypted private")
        || lower.contains("-----begin pgp private")
        || lower.contains("proc-type: 4,encrypted")
}

use crate::export::{
    export_audit_json, export_audit_markdown, export_audit_pdf, RedactedAuditSnapshot,
};
use crate::jwt::{
    builtin_sample_jwts, inspect_jwt, resign_jwt_hs256, JwtReport, SampleJwtPreset,
    DEMO_HS256_SECRET,
};
use crate::ssh_pwd::{
    audit_password, builtin_sample_ssh_keys, generate_demo_ed25519_pubkey,
    generate_strong_demo_password, parse_openssh_pubkey, PasswordAudit, SampleSshPreset,
    SshKeyInfo,
};
use crate::x509::{
    builtin_sample_certs, parse_x509, CertValidityStatus, SampleCertPreset, X509Cert,
    AUDIT_REF_DATE, AUDIT_REF_UNIX,
};

pub const EXPORT_MD_PATH: &str = "/home/cert_audit.md";
pub const EXPORT_PDF_PATH: &str = "/home/cert_audit.pdf";
pub const EXPORT_JSON_PATH: &str = "/home/cert_report.json";
pub const DEFAULT_CERT_PATH: &str = "/home/cert.pem";
pub const DEFAULT_SSH_PUB_PATH: &str = "/home/certlab_id_ed25519.pub";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    X509,
    Jwt,
    SshPwd,
}

impl Tab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::X509 => "X.509 / PEM",
            Self::Jwt => "JWT / HS256",
            Self::SshPwd => "SSH & Password",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertSubView {
    Fields,
    Asn1Der,
    PemArmor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtSubView {
    Decoded,
    SecurityAudit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    CertPath,
    JwtToken,
    JwtSecret,
    SshKey,
    PwdInput,
}

pub struct CertLabDoc {
    pub tab: Tab,
    pub focus: FocusField,
    pub status: String,
    pub clipboard_preview: String,

    // Tab 1: X.509 / PEM Inspector
    pub cert_presets: Vec<SampleCertPreset>,
    pub cert_preset_idx: Option<usize>,
    pub cert_path: String,
    pub cert_raw_pem: String,
    pub cert_parsed: Result<X509Cert, String>,
    pub cert_view: CertSubView,
    pub cert_selected_row: usize,
    pub cert_scroll: usize,
    pub cert_detail_note: String,
    pub home_cert_files: Vec<String>,
    pub home_cert_cursor: usize,

    // Tab 2: JWT Decoder & HS256 Verifier
    pub jwt_presets: Vec<SampleJwtPreset>,
    pub jwt_preset_idx: Option<usize>,
    pub jwt_token: String,
    jwt_secret: String, // PRIVATE: never leaked into UI plaintext, status, semantic tree, or exports!
    pub jwt_report: JwtReport,
    pub jwt_view: JwtSubView,
    pub jwt_selected_row: usize,
    pub jwt_scroll: usize,
    pub jwt_detail_note: String,

    // Tab 3: SSH Key Fingerprint & Password Entropy Auditor
    pub ssh_presets: Vec<SampleSshPreset>,
    pub ssh_preset_idx: Option<usize>,
    pub ssh_input: String,
    pub ssh_parsed: Result<SshKeyInfo, String>,
    pub ssh_selected_row: usize,
    pub ssh_seed: u32,
    pwd_input: String, // PRIVATE: never leaked into UI plaintext, status, semantic tree, or exports!
    pub pwd_audit: PasswordAudit,
    pub pwd_gen_seed: u32,
    pub pwd_selected_check: usize,

    pub sem_log: SemanticLogger,
}

impl CertLabDoc {
    pub fn new() -> Self {
        let cert_presets = builtin_sample_certs();
        let cert_raw_pem = cert_presets[0].pem.clone();
        let cert_parsed = parse_x509(cert_raw_pem.as_bytes());

        let jwt_presets = builtin_sample_jwts();
        let jwt_token = jwt_presets[0].token.clone();
        let jwt_secret = String::from(DEMO_HS256_SECRET);
        let jwt_report = inspect_jwt(&jwt_token, jwt_secret.as_bytes());

        let ssh_presets = builtin_sample_ssh_keys();
        let ssh_input = ssh_presets[0].pubkey_line.clone();
        let ssh_parsed = parse_openssh_pubkey(&ssh_input);

        let initial_pwd = generate_strong_demo_password(1);
        let pwd_audit = audit_password(&initial_pwd);

        let mut sem_log = SemanticLogger::new("certlab");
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
            "certlab",
            "tab=x509 shield=zero-leak",
        );

        let mut doc = Self {
            tab: Tab::X509,
            focus: FocusField::None,
            status: String::from(
                "Ready — X.509 v3 ASN.1 DER parsed (store.freemodos.com) | Zero-Leak Shield Active",
            ),
            clipboard_preview: String::new(),

            cert_presets,
            cert_preset_idx: Some(0),
            cert_path: String::from(DEFAULT_CERT_PATH),
            cert_raw_pem,
            cert_parsed,
            cert_view: CertSubView::Fields,
            cert_selected_row: 0,
            cert_scroll: 0,
            cert_detail_note: String::new(),
            home_cert_files: Vec::new(),
            home_cert_cursor: 0,

            jwt_presets,
            jwt_preset_idx: Some(0),
            jwt_token,
            jwt_secret,
            jwt_report,
            jwt_view: JwtSubView::Decoded,
            jwt_selected_row: 0,
            jwt_scroll: 0,
            jwt_detail_note: String::new(),

            ssh_presets,
            ssh_preset_idx: Some(0),
            ssh_input,
            ssh_parsed,
            ssh_selected_row: 0,
            ssh_seed: 10,
            pwd_input: initial_pwd,
            pwd_audit,
            pwd_gen_seed: 2,
            pwd_selected_check: 0,

            sem_log,
        };
        doc.refresh_cert_detail();
        doc.refresh_jwt_detail();
        doc
    }

    // ---- Secret accessors (masked / length-only for UI and redacted exports) ----

    pub fn jwt_secret_len(&self) -> usize {
        self.jwt_secret.len()
    }

    pub fn jwt_secret_masked(&self) -> String {
        mask_stars(self.jwt_secret.chars().count())
    }

    #[cfg(test)]
    pub fn pwd_input_len(&self) -> usize {
        self.pwd_input.chars().count()
    }

    pub fn pwd_input_masked(&self) -> String {
        mask_stars(self.pwd_input.chars().count())
    }

    pub fn set_jwt_secret(&mut self, secret: &str) {
        self.jwt_secret = String::from(secret);
        self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
        self.refresh_jwt_detail();
        self.status = format!(
            "HMAC secret updated ({} bytes, redacted) — {}",
            self.jwt_secret.len(),
            self.jwt_report.sig_status.badge()
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_JWT_SECRET,
            "jwt.secret",
            "JWT HMAC Secret",
        );
    }

    pub fn push_jwt_secret_char(&mut self, ch: char) {
        if self.jwt_secret.len() < 128 {
            self.jwt_secret.push(ch);
            self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
            self.refresh_jwt_detail();
            self.status = format!(
                "HMAC secret edited ({} bytes, redacted) — {}",
                self.jwt_secret.len(),
                self.jwt_report.sig_status.badge()
            );
            self.sem_log.log_secret(
                now_ms(),
                LogActor::Human,
                crate::semantic::NID_JWT_SECRET,
                "jwt.secret.edit",
                "JWT HMAC Secret",
            );
        }
    }

    pub fn pop_jwt_secret_char(&mut self) {
        if self.jwt_secret.pop().is_some() {
            self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
            self.refresh_jwt_detail();
            self.status = format!(
                "HMAC secret edited ({} bytes, redacted) — {}",
                self.jwt_secret.len(),
                self.jwt_report.sig_status.badge()
            );
            self.sem_log.log_secret(
                now_ms(),
                LogActor::Human,
                crate::semantic::NID_JWT_SECRET,
                "jwt.secret.edit",
                "JWT HMAC Secret",
            );
        }
    }

    pub fn load_demo_jwt_secret(&mut self) {
        self.jwt_secret = String::from(DEMO_HS256_SECRET);
        self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
        self.refresh_jwt_detail();
        self.status = format!(
            "Demo HMAC secret loaded ({} bytes, redacted) — {}",
            self.jwt_secret.len(),
            self.jwt_report.sig_status.badge()
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_JWT_SECRET,
            "jwt.secret.demo",
            "JWT HMAC Secret",
        );
    }

    pub fn clear_jwt_secret(&mut self) {
        self.jwt_secret.clear();
        self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
        self.refresh_jwt_detail();
        self.status = String::from("HMAC secret wiped from memory (0 bytes)");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_JWT_SECRET,
            "jwt.secret.clear",
            "JWT HMAC Secret",
        );
    }

    pub fn set_password_input(&mut self, pwd: &str) {
        self.pwd_input = String::from(pwd);
        self.pwd_audit = audit_password(&self.pwd_input);
        self.status = format!(
            "Password audited (redacted): {} chars, pool {}, {}.{} bits [{}]",
            self.pwd_audit.length,
            self.pwd_audit.pool_size,
            self.pwd_audit.effective_entropy_tenths / 10,
            self.pwd_audit.effective_entropy_tenths % 10,
            self.pwd_audit.tier.label()
        );
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_PWD_INPUT,
            "pwd.audit",
            "Password Input",
        );
    }

    pub fn push_password_char(&mut self, ch: char) {
        if self.pwd_input.len() < 128 {
            self.pwd_input.push(ch);
            self.pwd_audit = audit_password(&self.pwd_input);
            self.status = format!(
                "Password audited (redacted): {} chars, {}.{} bits [{}]",
                self.pwd_audit.length,
                self.pwd_audit.effective_entropy_tenths / 10,
                self.pwd_audit.effective_entropy_tenths % 10,
                self.pwd_audit.tier.label()
            );
            self.sem_log.log_secret(
                now_ms(),
                LogActor::Human,
                crate::semantic::NID_PWD_INPUT,
                "pwd.edit",
                "Password Input",
            );
        }
    }

    pub fn pop_password_char(&mut self) {
        if self.pwd_input.pop().is_some() {
            self.pwd_audit = audit_password(&self.pwd_input);
            self.status = format!(
                "Password audited (redacted): {} chars, {}.{} bits [{}]",
                self.pwd_audit.length,
                self.pwd_audit.effective_entropy_tenths / 10,
                self.pwd_audit.effective_entropy_tenths % 10,
                self.pwd_audit.tier.label()
            );
            self.sem_log.log_secret(
                now_ms(),
                LogActor::Human,
                crate::semantic::NID_PWD_INPUT,
                "pwd.edit",
                "Password Input",
            );
        }
    }

    pub fn clear_password(&mut self) {
        self.pwd_input.clear();
        self.pwd_audit = audit_password("");
        self.status = String::from("Password auditor buffer wiped (0 chars)");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_PWD_INPUT,
            "pwd.clear",
            "Password Input",
        );
    }

    pub fn load_password_preset(&mut self, tier_idx: usize) {
        self.tab = Tab::SshPwd;
        self.focus = FocusField::None;
        let sample = match tier_idx {
            0 => "password123",
            1 => "BlueSky2026!",
            _ => "K9#vQ2!mZ8@rL5$xP4&tW",
        };
        self.set_password_input(sample);
    }

    pub fn generate_strong_password(&mut self) {
        self.tab = Tab::SshPwd;
        self.focus = FocusField::None;
        self.pwd_gen_seed = self.pwd_gen_seed.wrapping_add(1);
        let generated = generate_strong_demo_password(self.pwd_gen_seed);
        self.set_password_input(&generated);
    }

    pub fn wipe_all_secrets(&mut self) {
        self.jwt_secret.clear();
        self.pwd_input.clear();
        self.jwt_report = inspect_jwt(&self.jwt_token, &[]);
        self.pwd_audit = audit_password("");
        self.refresh_jwt_detail();
        self.status = String::from("Zero-Leak Wipe: HMAC secret & password buffer cleared");
        self.sem_log.log_secret(
            now_ms(),
            LogActor::App,
            crate::semantic::NID_WIPE_SECRETS,
            "secrets.wipe",
            "Zero-Leak Shield",
        );
    }

    // ---- Navigation & Global Actions ----

    pub fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.focus = FocusField::None;
        self.status = format!("Switched to {} workbench", tab.label());
    }

    pub fn reset_all_demos(&mut self) {
        let mut prev_log = core::mem::replace(&mut self.sem_log, SemanticLogger::new("certlab"));
        *self = Self::new();
        prev_log.log_state(now_ms(), "demo.reset", "certlab", "reset all demos");
        self.sem_log = prev_log;
        self.status = String::from("Reset all CertLab demos (X.509 / JWT / SSH / Password)");
    }

    // ---- Tab 1: X.509 / PEM Actions ----

    pub fn select_cert_preset(&mut self, idx: usize) {
        if idx >= self.cert_presets.len() {
            return;
        }
        self.tab = Tab::X509;
        self.focus = FocusField::None;
        self.cert_preset_idx = Some(idx);
        self.cert_raw_pem = self.cert_presets[idx].pem.clone();
        self.cert_parsed = parse_x509(self.cert_raw_pem.as_bytes());
        self.cert_selected_row = 0;
        self.cert_scroll = 0;
        self.refresh_cert_detail();
        match &self.cert_parsed {
            Ok(c) => {
                self.status = format!(
                    "Loaded X.509 v{}: {} [{}] ({} DER bytes)",
                    c.version,
                    c.subject.cn,
                    c.validity_status.badge(),
                    c.der_len
                );
            }
            Err(e) => {
                self.status = format!("Cert parse error: {e}");
            }
        }
    }

    pub fn prev_cert_preset(&mut self) {
        let next = match self.cert_preset_idx {
            Some(0) | None => self.cert_presets.len().saturating_sub(1),
            Some(i) => i - 1,
        };
        self.select_cert_preset(next);
    }

    pub fn next_cert_preset(&mut self) {
        let next = match self.cert_preset_idx {
            Some(i) => (i + 1) % self.cert_presets.len(),
            None => 0,
        };
        self.select_cert_preset(next);
    }

    pub fn set_cert_view(&mut self, view: CertSubView) {
        self.tab = Tab::X509;
        self.cert_view = view;
        self.cert_scroll = 0;
        self.cert_selected_row = 0;
        self.refresh_cert_detail();
        let name = match view {
            CertSubView::Fields => "Structured X.509 v3 Fields",
            CertSubView::Asn1Der => "ASN.1 DER TLV Structure",
            CertSubView::PemArmor => "Base64 PEM Armor",
        };
        self.status = format!("X.509 view: {name}");
    }

    pub fn select_cert_row(&mut self, row: usize) {
        self.cert_selected_row = row;
        self.refresh_cert_detail();
        self.status = format!("Selected X.509 row #{}", row + 1);
    }

    pub fn scroll_cert(&mut self, delta: i32) {
        let max_rows = match self.cert_view {
            CertSubView::Fields => 10usize,
            CertSubView::Asn1Der => self
                .cert_parsed
                .as_ref()
                .map(|c| c.der_tree.len())
                .unwrap_or(0),
            CertSubView::PemArmor => self.cert_raw_pem.lines().count(),
        };
        let max_scroll = max_rows.saturating_sub(10);
        if delta < 0 {
            self.cert_scroll = self.cert_scroll.saturating_sub((-delta) as usize);
        } else {
            self.cert_scroll = (self.cert_scroll + delta as usize).min(max_scroll);
        }
        self.refresh_cert_detail();
        self.status = format!("X.509 scroll offset: {}", self.cert_scroll);
    }

    pub fn scroll_cert_arg(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let max_rows = match self.cert_view {
            CertSubView::Fields => 10usize,
            CertSubView::Asn1Der => self
                .cert_parsed
                .as_ref()
                .map(|c| c.der_tree.len())
                .unwrap_or(0),
            CertSubView::PemArmor => self.cert_raw_pem.lines().count(),
        };
        let max_scroll = max_rows.saturating_sub(10);
        if verb_eq(s, "up") {
            self.cert_scroll = self.cert_scroll.saturating_sub(4);
        } else if verb_eq(s, "down") {
            self.cert_scroll = (self.cert_scroll + 4).min(max_scroll);
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            self.cert_scroll = self.cert_scroll.saturating_sub(10);
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            self.cert_scroll = (self.cert_scroll + 10).min(max_scroll);
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            self.cert_scroll = 0;
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            self.cert_scroll = max_scroll;
        } else if let Some(v) = parse_adjust_delta(s, self.cert_scroll as i32, 4, 0, max_scroll as i32) {
            self.cert_scroll = v.max(0) as usize;
        } else {
            return false;
        }
        self.refresh_cert_detail();
        self.status = format!("X.509 scroll offset: {}/{}", self.cert_scroll, max_scroll);
        true
    }

    pub fn verify_cert_chain(&mut self) {
        self.tab = Tab::X509;
        let root_cn = "FreeModOS Official Root CA";
        match &self.cert_parsed {
            Ok(c) => {
                let expired = c.validity_status == CertValidityStatus::Expired;
                let msg = if c.self_signed && c.is_ca {
                    format!(
                        "Chain Audit: Trust Anchor Root CA '{}' (CA=TRUE, self-signed) | Validity: {}",
                        c.subject.cn,
                        c.validity_status.badge()
                    )
                } else if c.issuer.cn == root_cn && !expired {
                    format!(
                        "Chain Audit: VERIFIED LEAF -> Issued by '{}' (Trusted Root CA) | RSA/EC {}-bit OK",
                        root_cn, c.pubkey_bits
                    )
                } else if expired {
                    format!(
                        "Chain Audit: FAILED — Certificate '{}' EXPIRED on {} (Issuer: {})",
                        c.subject.cn, c.not_after, c.issuer.cn
                    )
                } else {
                    format!(
                        "Chain Audit: UNTRUSTED ISSUER '{}' (not matched in local FreeModOS root store)",
                        c.issuer.cn
                    )
                };
                self.cert_detail_note = msg.clone();
                self.status = msg;
            }
            Err(e) => {
                self.status = format!("Cannot verify chain: {e}");
            }
        }
    }

    pub fn check_cert_expiry(&mut self) {
        self.tab = Tab::X509;
        match &self.cert_parsed {
            Ok(c) => {
                let delta_days = (c.not_after_unix - AUDIT_REF_UNIX) / 86_400;
                let msg = if delta_days < 0 {
                    format!(
                        "Expiry Audit ({AUDIT_REF_DATE}): EXPIRED {} days ago! NotAfter: {}",
                        -delta_days, c.not_after
                    )
                } else if AUDIT_REF_UNIX < c.not_before_unix {
                    let wait_days = (c.not_before_unix - AUDIT_REF_UNIX) / 86_400;
                    format!(
                        "Expiry Audit ({AUDIT_REF_DATE}): Not yet valid (starts in {wait_days} days)"
                    )
                } else {
                    format!(
                        "Expiry Audit ({AUDIT_REF_DATE}): VALID — {delta_days} days remaining until {}",
                        c.not_after
                    )
                };
                self.cert_detail_note = msg.clone();
                self.status = msg;
            }
            Err(e) => {
                self.status = format!("Cannot check expiry: {e}");
            }
        }
    }

    pub fn copy_cert_sha256(&mut self) -> Option<String> {
        if let Ok(c) = &self.cert_parsed {
            let fp = c.sha256_fp.clone();
            self.clipboard_preview = fp.clone();
            self.cert_detail_note = format!("SHA-256 Fingerprint: {fp}");
            self.status = String::from("Copied X.509 SHA-256 fingerprint");
            Some(fp)
        } else {
            self.status = String::from("No valid certificate to copy SHA-256");
            None
        }
    }

    pub fn load_cert_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        self.tab = Tab::X509;
        let path = String::from(self.cert_path.trim());
        if path.is_empty() {
            let err = String::from("Certificate file path is empty");
            self.sem_log.log_error(now_ms(), 0, "cert.load", "path", &err);
            return Err(err);
        }
        let bytes = match fs.read_file(&path, 256 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "cert.load", &path, &e);
                return Err(e);
            }
        };
        if let Ok(as_text) = core::str::from_utf8(&bytes) {
            if contains_private_key_material(as_text) {
                self.sem_log.log_secret(
                    now_ms(),
                    LogActor::App,
                    crate::semantic::NID_CERT_LOAD,
                    "cert.private_key_redacted",
                    &path,
                );
                if !as_text.contains("-----BEGIN CERTIFICATE-----") {
                    let err = String::from(
                        "Private key block detected and redacted — load a public X.509 certificate only",
                    );
                    self.status = err.clone();
                    return Err(err);
                }
            }
        }
        let parsed = match parse_x509(&bytes) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "cert.load", &path, &e);
                return Err(e);
            }
        };
        self.cert_preset_idx = None;
        self.cert_raw_pem = parsed.pem_text.clone();
        self.status = format!(
            "Loaded {} ({} — {} bytes, [{}])",
            path,
            parsed.subject.cn,
            parsed.der_len,
            parsed.validity_status.badge()
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "cert.load",
            &path,
            &format!("cn={} {}B", parsed.subject.cn, parsed.der_len),
        );
        self.cert_parsed = Ok(parsed);
        self.cert_selected_row = 0;
        self.cert_scroll = 0;
        self.refresh_cert_detail();
        Ok(())
    }

    pub fn scan_home_certs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        self.tab = Tab::X509;
        let entries = match fs.list_dir("/home") {
            Ok(e) => e,
            Err(err) => {
                self.sem_log.log_error(now_ms(), 0, "cert.scan", "/home", &err);
                return Err(err);
            }
        };
        let mut found = Vec::new();
        for e in entries {
            if !e.is_dir {
                let lower = e.name.to_ascii_lowercase();
                if lower.ends_with(".pem") || lower.ends_with(".crt") || lower.ends_with(".der") {
                    found.push(format!("/home/{}", e.name));
                }
            }
        }
        found.sort();
        let count = found.len();
        self.home_cert_files = found;
        if count > 0 {
            let idx = self.home_cert_cursor % count;
            self.cert_path = self.home_cert_files[idx].clone();
            self.home_cert_cursor = (idx + 1) % count;
            self.cert_detail_note = format!(
                "Found {count} cert file(s) in /home: {}",
                self.home_cert_files.join(", ")
            );
            self.status = format!("Scanned /home: {count} cert(s) — selected {}", self.cert_path);
        } else {
            self.cert_detail_note = String::from(
                "No .pem/.crt/.der files in /home yet. Click 'Save .pem' to write one!",
            );
            self.status = String::from("Scanned /home: 0 .pem/.crt/.der files found");
        }
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "cert.scan",
            "/home",
            &format!("{} cert(s)", count),
        );
        Ok(count)
    }

    pub fn save_current_pem(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let path = if self.cert_path.trim().is_empty() {
            String::from(DEFAULT_CERT_PATH)
        } else {
            String::from(self.cert_path.trim())
        };
        let pem = match &self.cert_parsed {
            Ok(c) => c.pem_text.clone(),
            Err(_) => self.cert_raw_pem.clone(),
        };
        if let Err(e) = fs.write_file(&path, pem.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "cert.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved PEM certificate to {} ({} bytes)", path, pem.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "cert.save",
            &path,
            &format!("{}B", pem.len()),
        );
        Ok(())
    }

    /// Return the 10 structured X.509 field `(key, value)` pairs for Tab 1 Fields view.
    pub fn cert_field_rows(&self) -> Vec<(String, String)> {
        let Ok(c) = &self.cert_parsed else {
            let err = self
                .cert_parsed
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| String::from("Invalid certificate"));
            return alloc::vec![(String::from("Parse Error"), err)];
        };
        let bc = match (c.is_ca, c.path_len) {
            (true, Some(pl)) => format!("CA: TRUE (pathlen:{pl})"),
            (true, None) => String::from("CA: TRUE"),
            (false, _) => String::from("CA: FALSE (End-Entity Leaf)"),
        };
        let sans = if c.san_dns.is_empty() {
            String::from("(none)")
        } else {
            c.san_dns.join(", ")
        };
        alloc::vec![
            (String::from("Subject DN"), c.subject.formatted.clone()),
            (String::from("Issuer DN"), c.issuer.formatted.clone()),
            (
                String::from("Version & Serial"),
                format!("X.509 v{}  |  {}", c.version, c.serial_hex)
            ),
            (
                String::from("Signature Alg"),
                format!("{} ({})", c.sig_alg_name, c.sig_alg_oid)
            ),
            (
                String::from("Validity Window"),
                format!(
                    "{} -> {} [{}]",
                    c.not_before,
                    c.not_after,
                    c.validity_status.badge()
                )
            ),
            (
                String::from("Public Key"),
                format!("{} (OID {})", c.pubkey_alg_name, c.pubkey_alg_oid)
            ),
            (
                String::from("Basic Constraints"),
                if c.key_usage.is_empty() {
                    bc
                } else {
                    format!("{} | KU: {}", bc, c.key_usage.join(","))
                }
            ),
            (String::from("SAN DNS Entries"), sans),
            (String::from("SHA-256 Fingerprint"), c.sha256_fp.clone()),
            (String::from("SHA-1 Fingerprint"), c.sha1_fp.clone()),
        ]
    }

    pub fn refresh_cert_detail(&mut self) {
        match self.cert_view {
            CertSubView::Fields => {
                let rows = self.cert_field_rows();
                let idx = self.cert_selected_row.min(rows.len().saturating_sub(1));
                if let Some((k, v)) = rows.get(idx) {
                    self.cert_detail_note = format!("{k}: {v}");
                }
            }
            CertSubView::Asn1Der => {
                if let Ok(c) = &self.cert_parsed {
                    let abs_idx = self.cert_scroll + self.cert_selected_row;
                    if let Some(row) = c.der_tree.get(abs_idx) {
                        self.cert_detail_note = format!(
                            "DER @0x{:04X} (depth {}, tag 0x{:02X} {}, len {}B): {}",
                            row.offset, row.depth, row.tag, row.tag_name, row.length, row.preview
                        );
                    }
                }
            }
            CertSubView::PemArmor => {
                let lines: Vec<&str> = self.cert_raw_pem.lines().collect();
                let abs_idx = self.cert_scroll + self.cert_selected_row;
                if let Some(line) = lines.get(abs_idx) {
                    self.cert_detail_note = format!("PEM Line {}: {}", abs_idx + 1, line);
                }
            }
        }
    }

    // ---- Tab 2: JWT Decoder & HS256 Verifier Actions ----

    pub fn select_jwt_preset(&mut self, idx: usize) {
        if idx >= self.jwt_presets.len() {
            return;
        }
        self.tab = Tab::Jwt;
        self.focus = FocusField::None;
        self.jwt_preset_idx = Some(idx);
        self.jwt_token = self.jwt_presets[idx].token.clone();
        self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
        self.jwt_selected_row = 0;
        self.jwt_scroll = 0;
        self.refresh_jwt_detail();
        self.status = format!(
            "Loaded JWT '{}': alg={} [{}]",
            self.jwt_presets[idx].title,
            self.jwt_report.alg,
            self.jwt_report.sig_status.badge()
        );
    }

    pub fn set_jwt_token(&mut self, token: &str) {
        self.jwt_preset_idx = None;
        self.jwt_token = String::from(token.trim());
        self.decode_jwt();
    }

    pub fn decode_jwt(&mut self) {
        self.tab = Tab::Jwt;
        self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
        self.refresh_jwt_detail();
        if let Some(err) = &self.jwt_report.error {
            self.status = format!("JWT decode failed: {err}");
        } else {
            self.status = format!(
                "JWT decoded: alg={} sub={} [{}]",
                self.jwt_report.alg,
                self.jwt_report.sub,
                self.jwt_report.sig_status.badge()
            );
        }
    }

    pub fn tamper_jwt_signature(&mut self) {
        self.tab = Tab::Jwt;
        let parts: Vec<&str> = self.jwt_token.trim().split('.').collect();
        if parts.len() == 3 {
            let mut sig = String::from(parts[2]);
            if sig.is_empty() {
                sig.push_str("tamperedSigByte");
            } else {
                let mut bytes = sig.into_bytes();
                bytes[0] = if bytes[0] == b'A' { b'B' } else { b'A' };
                sig = String::from_utf8(bytes).unwrap_or_else(|_| String::from("bad"));
            }
            self.jwt_token = format!("{}.{}.{}", parts[0], parts[1], sig);
            self.jwt_preset_idx = None;
            self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
            self.refresh_jwt_detail();
            self.status = format!(
                "Tampered JWT signature byte -> {}",
                self.jwt_report.sig_status.badge()
            );
        }
    }

    pub fn resign_current_jwt(&mut self) {
        self.tab = Tab::Jwt;
        if self.jwt_secret.is_empty() {
            self.status = String::from("Cannot sign HS256: HMAC secret is empty");
            return;
        }
        match resign_jwt_hs256(&self.jwt_token, self.jwt_secret.as_bytes()) {
            Ok(signed) => {
                self.jwt_token = signed;
                self.jwt_preset_idx = None;
                self.jwt_report = inspect_jwt(&self.jwt_token, self.jwt_secret.as_bytes());
                self.refresh_jwt_detail();
                self.status = format!(
                    "Re-signed JWT with masked HMAC-SHA256 key -> {}",
                    self.jwt_report.sig_status.badge()
                );
            }
            Err(e) => {
                self.status = format!("HS256 sign error: {e}");
            }
        }
    }

    pub fn set_jwt_view(&mut self, view: JwtSubView) {
        self.tab = Tab::Jwt;
        self.jwt_view = view;
        self.jwt_scroll = 0;
        self.refresh_jwt_detail();
        self.status = format!(
            "JWT view: {}",
            match view {
                JwtSubView::Decoded => "Decoded Header & Claims JSON",
                JwtSubView::SecurityAudit => "Security Findings & Threat Checks",
            }
        );
    }

    pub fn scroll_jwt(&mut self, delta: i32) {
        if delta < 0 {
            self.jwt_scroll = self.jwt_scroll.saturating_sub((-delta) as usize);
        } else {
            self.jwt_scroll = (self.jwt_scroll + delta as usize).min(24);
        }
        self.status = format!("JWT JSON scroll: line {}", self.jwt_scroll + 1);
    }

    pub fn scroll_jwt_arg(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        if verb_eq(s, "up") {
            self.jwt_scroll = self.jwt_scroll.saturating_sub(3);
        } else if verb_eq(s, "down") {
            self.jwt_scroll = (self.jwt_scroll + 3).min(24);
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            self.jwt_scroll = self.jwt_scroll.saturating_sub(8);
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            self.jwt_scroll = (self.jwt_scroll + 8).min(24);
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            self.jwt_scroll = 0;
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            self.jwt_scroll = 24;
        } else if let Some(v) = parse_adjust_delta(s, self.jwt_scroll as i32, 3, 0, 24) {
            self.jwt_scroll = v.max(0) as usize;
        } else {
            return false;
        }
        self.status = format!("JWT JSON scroll: line {}", self.jwt_scroll + 1);
        true
    }

    pub fn jwt_header_rows(&self) -> [(String, String); 4] {
        let r = &self.jwt_report;
        let sec = if r.alg_none_vuln {
            String::from("CRITICAL: alg=none bypass!")
        } else if r.is_expired {
            String::from("WARN: Token exp is in the past")
        } else {
            String::from(r.sig_status.badge())
        };
        [
            (String::from("alg"), r.alg.clone()),
            (String::from("typ"), r.typ.clone()),
            (String::from("kid"), r.kid.clone()),
            (String::from("Audit"), sec),
        ]
    }

    pub fn jwt_claim_rows(&self) -> [(String, String); 8] {
        let r = &self.jwt_report;
        let exp_val = if r.is_expired {
            format!("{} [EXPIRED]", r.exp_utc)
        } else {
            r.exp_utc.clone()
        };
        let sig_val = format!("{} ({} bytes)", r.sig_status.badge(), r.sig_bytes);
        [
            (String::from("iss"), r.iss.clone()),
            (String::from("sub"), r.sub.clone()),
            (String::from("aud"), r.aud.clone()),
            (String::from("role"), r.role.clone()),
            (String::from("scope"), r.scope.clone()),
            (String::from("iat"), r.iat_utc.clone()),
            (String::from("exp"), exp_val),
            (String::from("sig"), sig_val),
        ]
    }

    pub fn select_jwt_row(&mut self, idx: usize) {
        self.jwt_selected_row = idx;
        self.refresh_jwt_detail();
        self.status = format!("Selected JWT field #{}", idx + 1);
    }

    pub fn refresh_jwt_detail(&mut self) {
        let h_rows = self.jwt_header_rows();
        let c_rows = self.jwt_claim_rows();
        if self.jwt_selected_row < 4 {
            let (k, v) = &h_rows[self.jwt_selected_row];
            self.jwt_detail_note = format!("Header {k}: {v}");
        } else {
            let ci = (self.jwt_selected_row - 4).min(7);
            let (k, v) = &c_rows[ci];
            self.jwt_detail_note = format!("Claim {k}: {v}");
        }
    }

    pub fn copy_jwt_claims(&mut self) -> String {
        let text = self.jwt_report.payload_json_pretty.clone();
        self.clipboard_preview = text.clone();
        self.status = format!("Copied decoded JWT claims ({} bytes)", text.len());
        text
    }

    // ---- Tab 3: SSH Key & Password Actions ----

    pub fn select_ssh_preset(&mut self, idx: usize) {
        if idx >= self.ssh_presets.len() {
            return;
        }
        self.tab = Tab::SshPwd;
        self.focus = FocusField::None;
        self.ssh_preset_idx = Some(idx);
        self.ssh_input = self.ssh_presets[idx].pubkey_line.clone();
        self.parse_ssh();
    }

    pub fn set_ssh_key(&mut self, key_line: &str) {
        self.ssh_preset_idx = None;
        if contains_private_key_material(key_line) {
            self.ssh_parsed = Err(String::from(
                "Private SSH key rejected & redacted — paste a public key (.pub) only",
            ));
            self.status = String::from(
                "Private SSH key blocked by Zero-Leak Shield (redacted)",
            );
            self.sem_log.log_secret(
                now_ms(),
                LogActor::App,
                crate::semantic::NID_SSH_KEY_INPUT,
                "ssh.private_key_blocked",
                "SSH Key Input",
            );
            return;
        }
        self.ssh_input = String::from(key_line.trim());
        self.parse_ssh();
    }

    pub fn parse_ssh(&mut self) {
        self.tab = Tab::SshPwd;
        self.ssh_parsed = parse_openssh_pubkey(&self.ssh_input);
        match &self.ssh_parsed {
            Ok(k) => {
                self.status = format!(
                    "Parsed {} ({}-bit) — {}",
                    k.key_type, k.key_bits, k.sha256_fp
                );
            }
            Err(e) => {
                self.status = format!("SSH key parse error: {e}");
            }
        }
    }

    pub fn generate_next_demo_ssh(&mut self) {
        self.tab = Tab::SshPwd;
        self.focus = FocusField::None;
        self.ssh_seed = self.ssh_seed.wrapping_add(1);
        let comment = format!("certlab-demo-{}@freemodos", self.ssh_seed);
        self.ssh_input = generate_demo_ed25519_pubkey(self.ssh_seed, &comment);
        self.ssh_preset_idx = None;
        self.parse_ssh();
    }

    pub fn ssh_result_rows(&self) -> [(String, String); 5] {
        match &self.ssh_parsed {
            Ok(k) => [
                (
                    String::from("Key Type"),
                    format!("{} ({}-bit) [{}]", k.key_type, k.key_bits, k.grade),
                ),
                (String::from("Comment"), k.comment.clone()),
                (String::from("SHA256 FP"), k.sha256_fp.clone()),
                (String::from("MD5 FP"), k.md5_fp.clone()),
                (
                    String::from("Wire Blob"),
                    format!("{} bytes | {}", k.wire_len, k.notes),
                ),
            ],
            Err(e) => [
                (String::from("Parse Error"), e.clone()),
                (String::from("Comment"), String::from("-")),
                (String::from("SHA256 FP"), String::from("-")),
                (String::from("MD5 FP"), String::from("-")),
                (String::from("Wire Blob"), String::from("0 bytes")),
            ],
        }
    }

    pub fn select_ssh_row(&mut self, idx: usize) {
        self.ssh_selected_row = idx.min(4);
        let rows = self.ssh_result_rows();
        self.status = format!("SSH {}: {}", rows[self.ssh_selected_row].0, rows[self.ssh_selected_row].1);
    }

    pub fn copy_ssh_sha256(&mut self) -> Option<String> {
        if let Ok(k) = &self.ssh_parsed {
            self.clipboard_preview = k.sha256_fp.clone();
            self.status = format!("Copied {}", k.sha256_fp);
            Some(k.sha256_fp.clone())
        } else {
            self.status = String::from("No valid SSH key to copy SHA256");
            None
        }
    }

    pub fn copy_ssh_md5(&mut self) -> Option<String> {
        if let Ok(k) = &self.ssh_parsed {
            self.clipboard_preview = k.md5_fp.clone();
            self.status = format!("Copied {}", k.md5_fp);
            Some(k.md5_fp.clone())
        } else {
            self.status = String::from("No valid SSH key to copy MD5");
            None
        }
    }

    pub fn save_current_ssh_pub(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let mut content = self.ssh_input.clone();
        if !content.ends_with('\n') {
            content.push('\n');
        }
        if let Err(e) = fs.write_file(DEFAULT_SSH_PUB_PATH, content.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 0, "ssh.save", DEFAULT_SSH_PUB_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Saved SSH public key to {} ({} bytes)",
            DEFAULT_SSH_PUB_PATH,
            content.len()
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "ssh.save",
            DEFAULT_SSH_PUB_PATH,
            &format!("{}B", content.len()),
        );
        Ok(())
    }

    pub fn select_pwd_check(&mut self, idx: usize) {
        if let Some(chk) = self.pwd_audit.checks.get(idx) {
            self.pwd_selected_check = idx;
            let state = if chk.passed { "PASS" } else { "FAIL" };
            self.status = format!("[{state}] {} — {}", chk.label, chk.advice);
        }
    }

    // ---- Redacted Exports via studio-io ----

    pub fn snapshot(&self) -> RedactedAuditSnapshot<'_> {
        RedactedAuditSnapshot {
            cert: self.cert_parsed.as_ref().ok(),
            cert_error: self.cert_parsed.as_ref().err().map(|s| s.as_str()),
            jwt: &self.jwt_report,
            jwt_secret_present: !self.jwt_secret.is_empty(),
            jwt_secret_len: self.jwt_secret.len(),
            ssh: self.ssh_parsed.as_ref().ok(),
            ssh_error: self.ssh_parsed.as_ref().err().map(|s| s.as_str()),
            pwd_audit: &self.pwd_audit,
        }
    }

    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let md = export_audit_markdown(&self.snapshot());
        if let Err(e) = fs.write_file(EXPORT_MD_PATH, md.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 0, "export.md", EXPORT_MD_PATH, &e);
            return Err(e);
        }
        let n = md.len();
        self.status = format!("Exported redacted audit to {EXPORT_MD_PATH} ({n} bytes)");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.md",
            EXPORT_MD_PATH,
            &format!("{}B redacted", n),
        );
        Ok(n)
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let pdf = export_audit_pdf(&self.snapshot());
        if let Err(e) = fs.write_file(EXPORT_PDF_PATH, &pdf) {
            self.sem_log
                .log_error(now_ms(), 0, "export.pdf", EXPORT_PDF_PATH, &e);
            return Err(e);
        }
        let n = pdf.len();
        self.status = format!("Exported redacted A4 PDF 1.4 to {EXPORT_PDF_PATH} ({n} bytes)");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            EXPORT_PDF_PATH,
            &format!("{}B redacted", n),
        );
        Ok(n)
    }

    pub fn export_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let json = export_audit_json(&self.snapshot());
        if let Err(e) = fs.write_file(EXPORT_JSON_PATH, json.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 0, "export.json", EXPORT_JSON_PATH, &e);
            return Err(e);
        }
        let n = json.len();
        self.status = format!("Exported redacted JSON to {EXPORT_JSON_PATH} ({n} bytes)");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.json",
            EXPORT_JSON_PATH,
            &format!("{}B redacted", n),
        );
        Ok(n)
    }
}

fn mask_stars(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    let capped = count.min(32);
    let mut s = String::with_capacity(capped);
    for _ in 0..capped {
        s.push('*');
    }
    s
}
