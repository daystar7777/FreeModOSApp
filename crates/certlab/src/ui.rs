//! CertLab — Native FreeModOS `uitk` bare-metal dark-glass security workbench UI.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, strict `uitk::fonts::text_width` truncation/wrapping (ZERO
//! text overflow/clipping), and ZERO-LEAK secret masking (`********`) for HMAC secret
//! and password inputs.
#![deny(clippy::float_arithmetic)]

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    clipboard, desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, CertLabDoc, CertSubView, FocusField, JwtSubView, Tab};
use crate::jwt::JwtSigStatus;
use crate::layout::{
    self, UiTarget, CERT_VISIBLE_ROWS, SIDEBAR_RECT, STATUS_RECT, TOPBAR_RECT, WIN_H, WIN_W,
    WIN_X, WIN_Y, WORKSPACE_RECT,
};
use crate::semantic;
use crate::ssh_pwd::PasswordTier;
use crate::x509::CertValidityStatus;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

// Semantic status accent colors (high-contrast on dark-glass surfaces)
const COL_OK_BG: Color = Color::rgb(16, 72, 48);
const COL_OK_FG: Color = Color::rgb(110, 240, 172);
const COL_WARN_BG: Color = Color::rgb(88, 62, 16);
const COL_WARN_FG: Color = Color::rgb(252, 212, 102);
const COL_ERR_BG: Color = Color::rgb(96, 24, 34);
const COL_ERR_FG: Color = Color::rgb(255, 146, 152);
const COL_INFO_BG: Color = Color::rgb(22, 58, 92);
const COL_INFO_FG: Color = Color::rgb(142, 212, 255);

/// Measure and truncate `text` using `uitk::fonts::text_width` so it NEVER overflows `max_w`.
fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let limit = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if fonts::text_width(weight, px, &candidate) > limit {
            break;
        }
        out = candidate;
    }
    out.push_str(ell);
    out
}

/// Wrap `text` into at most `max_lines` lines, each strictly within `max_w` measured by `text_width`.
fn wrap_text(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_w <= 12 || max_lines == 0 {
        return lines;
    }
    let mut rest = text.trim();
    while !rest.is_empty() && lines.len() < max_lines {
        if lines.len() + 1 == max_lines {
            lines.push(fit_text(weight, px, rest, max_w));
            break;
        }
        if fonts::text_width(weight, px, rest) <= max_w {
            lines.push(String::from(rest));
            break;
        }
        let mut split_byte = 0usize;
        let mut last_space = 0usize;
        for (bi, ch) in rest.char_indices() {
            let next = bi + ch.len_utf8();
            if fonts::text_width(weight, px, &rest[..next]) > max_w {
                break;
            }
            split_byte = next;
            if ch == ' ' || ch == ',' || ch == ':' || ch == '/' {
                last_space = next;
            }
        }
        if split_byte == 0 {
            // Single glyph wider than max_w; advance by one char to avoid infinite loop
            if let Some(ch) = rest.chars().next() {
                split_byte = ch.len_utf8();
            } else {
                break;
            }
        }
        let cut = if last_space > split_byte / 2 {
            last_space
        } else {
            split_byte
        };
        lines.push(String::from(rest[..cut].trim_end()));
        rest = rest[cut..].trim_start();
    }
    lines
}

pub struct App {
    doc: CertLabDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: CertLabDoc::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "certlab",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn copy_to_clipboard(&self, text: &str) {
        let _ = clipboard::fs_set(clipboard::CF_UTF8, text.as_bytes());
    }

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::TabX509 => {
                self.doc.select_tab(Tab::X509);
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_X509, "tab.select", "X.509", "switch");
            }
            UiTarget::TabJwt => {
                self.doc.select_tab(Tab::Jwt);
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_JWT, "tab.select", "JWT", "switch");
            }
            UiTarget::TabSshPwd => {
                self.doc.select_tab(Tab::SshPwd);
                self.doc.sem_log.log_human(ts, semantic::NID_TAB_SSH_PWD, "tab.select", "SSH & Pwd", "switch");
            }
            UiTarget::ResetDemo => {
                self.doc.reset_all_demos();
                self.doc.sem_log.log_human(ts, semantic::NID_RESET_DEMO, "reset", "certlab", "demos reset");
            }
            UiTarget::ExportMd | UiTarget::CertExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("MD export failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::ExportJson => {
                if let Err(e) = self.doc.export_json_to_fs(&mut self.fs) {
                    self.doc.status = format!("JSON export failed: {e}");
                }
            }

            // Left Vault
            UiTarget::CertPreset(i) => {
                self.doc.select_cert_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_PRESET_BASE + i as u32, "cert.preset", "x509", &format!("idx={i}"));
            }
            UiTarget::CertPathInput => {
                self.doc.focus = FocusField::CertPath;
                self.doc.status = String::from("Editing certificate path — press Enter to load");
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_PATH, "focus", "Cert Path", "editing");
            }
            UiTarget::LoadCertFile => {
                if let Err(e) = self.doc.load_cert_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::ScanHomeCerts => {
                if let Err(e) = self.doc.scan_home_certs(&self.fs) {
                    self.doc.status = format!("Scan failed: {e}");
                }
            }
            UiTarget::JwtPreset(i) => {
                self.doc.select_jwt_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_PRESET_BASE + i as u32, "jwt.preset", "jwt", &format!("idx={i}"));
            }
            UiTarget::SshPreset(i) => {
                self.doc.select_ssh_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_PRESET_BASE + i as u32, "ssh.preset", "ssh", &format!("idx={i}"));
            }
            UiTarget::GenDemoSsh | UiTarget::SshGenBtn => {
                self.doc.generate_next_demo_ssh();
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_GEN, "ssh.gen", "ed25519", "generated");
            }
            UiTarget::PwdPreset(i) => self.doc.load_password_preset(i),
            UiTarget::LoadDemoSecret | UiTarget::JwtDemoKeyBtn => self.doc.load_demo_jwt_secret(),
            UiTarget::WipeSecrets => self.doc.wipe_all_secrets(),

            // Tab 1: X.509
            UiTarget::CertScrollArea => {
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_BANNER, "focus", "X.509 View", "active");
            }
            UiTarget::CertViewFields => {
                self.doc.set_cert_view(CertSubView::Fields);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_VIEW_FIELDS, "cert.view", "fields", "selected");
            }
            UiTarget::CertViewDer => {
                self.doc.set_cert_view(CertSubView::Asn1Der);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_VIEW_DER, "cert.view", "der", "selected");
            }
            UiTarget::CertViewPem => {
                self.doc.set_cert_view(CertSubView::PemArmor);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_VIEW_PEM, "cert.view", "pem", "selected");
            }
            UiTarget::CertVerifyChain => {
                self.doc.verify_cert_chain();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_VERIFY_CHAIN, "cert.verify", "x509", &detail);
            }
            UiTarget::CertCopySha256 => {
                if let Some(fp) = self.doc.copy_cert_sha256() {
                    self.copy_to_clipboard(&fp);
                    self.doc.sem_log.log_human(ts, semantic::NID_CERT_COPY_SHA256, "cert.sha256", "clipboard", "copied");
                }
            }
            UiTarget::CertSavePem => {
                if let Err(e) = self.doc.save_current_pem(&mut self.fs) {
                    self.doc.status = format!("Save PEM failed: {e}");
                }
            }
            UiTarget::CertRow(r) => {
                self.doc.select_cert_row(r);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_ROW_BASE + r as u32, "cert.row", "x509", &format!("row={r}"));
            }
            UiTarget::CertScrollUp => {
                self.doc.scroll_cert(-4);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_SCROLL_UP, "scroll", "x509", "up");
            }
            UiTarget::CertScrollDown => {
                self.doc.scroll_cert(4);
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_SCROLL_DOWN, "scroll", "x509", "down");
            }
            UiTarget::CertCheckExpiry => {
                self.doc.check_cert_expiry();
                let detail = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_CHECK_EXPIRY, "cert.expiry", "x509", &detail);
            }
            UiTarget::CertPrev => {
                self.doc.prev_cert_preset();
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_PREV, "cert.prev", "x509", "prev");
            }
            UiTarget::CertNext => {
                self.doc.next_cert_preset();
                self.doc.sem_log.log_human(ts, semantic::NID_CERT_NEXT, "cert.next", "x509", "next");
            }

            // Tab 2: JWT
            UiTarget::JwtTokenInput => {
                self.doc.focus = FocusField::JwtToken;
                self.doc.status = String::from("Editing JWT token — Ctrl+V to paste, Enter to decode");
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_TOKEN, "focus", "JWT Token", "editing");
            }
            UiTarget::JwtDecodeBtn | UiTarget::JwtVerifyBtn => {
                self.doc.decode_jwt();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_JWT_DECODE,
                    "jwt.verify",
                    "jwt",
                    self.doc.jwt_report.sig_status.badge(),
                );
            }
            UiTarget::JwtTamperBtn => {
                self.doc.tamper_jwt_signature();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_JWT_TAMPER,
                    "jwt.tamper",
                    "jwt",
                    self.doc.jwt_report.sig_status.badge(),
                );
            }
            UiTarget::JwtSecretInput => {
                self.doc.focus = FocusField::JwtSecret;
                self.doc.status = String::from("Editing HMAC secret (masked, zero-leak) — Enter to verify");
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_JWT_SECRET, "focus", "JWT HMAC Secret");
            }
            UiTarget::JwtClearKeyBtn => self.doc.clear_jwt_secret(),
            UiTarget::JwtViewDecoded => {
                self.doc.set_jwt_view(JwtSubView::Decoded);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_VIEW_DECODED, "jwt.view", "decoded", "selected");
            }
            UiTarget::JwtViewAudit => {
                self.doc.set_jwt_view(JwtSubView::SecurityAudit);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_VIEW_AUDIT, "jwt.view", "audit", "selected");
            }
            UiTarget::JwtSignBtn => {
                self.doc.resign_current_jwt();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_JWT_SIGN,
                    "jwt.sign",
                    "jwt",
                    self.doc.jwt_report.sig_status.badge(),
                );
            }
            UiTarget::JwtScrollUp => {
                self.doc.scroll_jwt(-3);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_SCROLL_UP, "scroll", "jwt", "up");
            }
            UiTarget::JwtScrollDown => {
                self.doc.scroll_jwt(3);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_SCROLL_DOWN, "scroll", "jwt", "down");
            }
            UiTarget::JwtJsonScroll => {
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_JSON_SCROLL, "focus", "JWT JSON", "active");
            }
            UiTarget::JwtCopyClaims => {
                let text = self.doc.copy_jwt_claims();
                self.copy_to_clipboard(&text);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_COPY_CLAIMS, "jwt.copy", "clipboard", "copied");
            }
            UiTarget::JwtHeaderRow(i) => {
                self.doc.select_jwt_row(i);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_HEADER_ROW_BASE + i as u32, "jwt.row", "header", &format!("row={i}"));
            }
            UiTarget::JwtClaimRow(i) => {
                self.doc.select_jwt_row(4 + i);
                self.doc.sem_log.log_human(ts, semantic::NID_JWT_CLAIM_ROW_BASE + i as u32, "jwt.row", "claim", &format!("row={i}"));
            }

            // Tab 3: SSH & Password
            UiTarget::SshKeyInput => {
                self.doc.focus = FocusField::SshKey;
                self.doc.status = String::from("Editing OpenSSH public key — Ctrl+V to paste, Enter to parse");
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_KEY_INPUT, "focus", "SSH Key", "editing");
            }
            UiTarget::SshParseBtn => {
                self.doc.parse_ssh();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SSH_PARSE,
                    "ssh.parse",
                    "ssh",
                    if self.doc.ssh_parsed.is_ok() { "ok" } else { "error" },
                );
            }
            UiTarget::SshRow(i) => {
                self.doc.select_ssh_row(i);
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_ROW_BASE + i as u32, "ssh.row", "ssh", &format!("row={i}"));
            }
            UiTarget::SshLoadEd25519 => {
                self.doc.select_ssh_preset(0);
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_LOAD_ED25519, "ssh.preset", "ed25519", "loaded");
            }
            UiTarget::SshLoadRsa2048 => {
                self.doc.select_ssh_preset(1);
                self.doc.sem_log.log_human(ts, semantic::NID_SSH_LOAD_RSA2048, "ssh.preset", "rsa2048", "loaded");
            }
            UiTarget::SshCopySha256 => {
                if let Some(fp) = self.doc.copy_ssh_sha256() {
                    self.copy_to_clipboard(&fp);
                    self.doc.sem_log.log_human(ts, semantic::NID_SSH_COPY_SHA256, "ssh.sha256", "clipboard", "copied");
                }
            }
            UiTarget::SshCopyMd5 => {
                if let Some(fp) = self.doc.copy_ssh_md5() {
                    self.copy_to_clipboard(&fp);
                    self.doc.sem_log.log_human(ts, semantic::NID_SSH_COPY_MD5, "ssh.md5", "clipboard", "copied");
                }
            }
            UiTarget::SshSavePub => {
                if let Err(e) = self.doc.save_current_ssh_pub(&mut self.fs) {
                    self.doc.status = format!("Save .pub failed: {e}");
                }
            }
            UiTarget::PwdInput => {
                self.doc.focus = FocusField::PwdInput;
                self.doc.status = String::from("Editing password input (masked, zero-leak)");
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_PWD_INPUT, "focus", "Password Input");
            }
            UiTarget::PwdAuditBtn => {
                self.doc.status = format!(
                    "Password audited (redacted): {} chars, {}.{} bits [{}]",
                    self.doc.pwd_audit.length,
                    self.doc.pwd_audit.effective_entropy_tenths / 10,
                    self.doc.pwd_audit.effective_entropy_tenths % 10,
                    self.doc.pwd_audit.tier.label()
                );
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_PWD_AUDIT, "pwd.audit", "Password Input");
            }
            UiTarget::PwdClearBtn | UiTarget::PwdWipeBtn => self.doc.clear_password(),
            UiTarget::PwdGenStrongBtn => self.doc.generate_strong_password(),
            UiTarget::PwdCheckRow(i) => {
                self.doc.select_pwd_check(i);
                self.doc.sem_log.log_human(ts, semantic::NID_PWD_CHECK_BASE + i as u32, "pwd.check", "policy", &format!("idx={i}"));
            }
            UiTarget::PwdSampleWeak => self.doc.load_password_preset(0),
            UiTarget::PwdSampleFair => self.doc.load_password_preset(1),
            UiTarget::PwdSampleStrong => self.doc.load_password_preset(2),
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Paste into focused field (Ctrl+V)
        if ctrl && matches!(vk_to_ascii(vk, mods), Some(b'v') | Some(b'V')) {
            if self.doc.focus != FocusField::None {
                if let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) {
                    if let Ok(s) = core::str::from_utf8(&bytes) {
                        let clean = s.trim();
                        match self.doc.focus {
                            FocusField::CertPath => {
                                self.doc.cert_path = String::from(clean);
                                self.doc.status = format!("Pasted path: {}", self.doc.cert_path);
                            }
                            FocusField::JwtToken => self.doc.set_jwt_token(clean),
                            FocusField::JwtSecret => self.doc.set_jwt_secret(clean),
                            FocusField::SshKey => self.doc.set_ssh_key(clean),
                            FocusField::PwdInput => self.doc.set_password_input(clean),
                            FocusField::None => {}
                        }
                        return true;
                    }
                }
            }
        }

        // Focused text/password input editing
        if self.doc.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    match self.doc.focus {
                        FocusField::CertPath => {
                            if let Err(e) = self.doc.load_cert_from_fs(&self.fs) {
                                self.doc.status = format!("Load failed: {e}");
                            }
                        }
                        FocusField::JwtToken | FocusField::JwtSecret => self.doc.decode_jwt(),
                        FocusField::SshKey => self.doc.parse_ssh(),
                        FocusField::PwdInput => {
                            self.doc.status = format!(
                                "Password audited (redacted): {} chars [{}]",
                                self.doc.pwd_audit.length,
                                self.doc.pwd_audit.tier.label()
                            );
                        }
                        FocusField::None => {}
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::CertPath => {
                            self.doc.cert_path.pop();
                        }
                        FocusField::JwtToken => {
                            self.doc.jwt_token.pop();
                        }
                        FocusField::JwtSecret => self.doc.pop_jwt_secret_char(),
                        FocusField::SshKey => {
                            self.doc.ssh_input.pop();
                        }
                        FocusField::PwdInput => self.doc.pop_password_char(),
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let maybe_ch = if let Some(b) = vk_to_ascii(vk, mods) {
                        if (0x20..=0x7E).contains(&b) {
                            Some(b as char)
                        } else {
                            None
                        }
                    } else if input >= 0x20 && input != 0x7F {
                        char::from_u32(input)
                    } else {
                        None
                    };
                    if let Some(ch) = maybe_ch {
                        match self.doc.focus {
                            FocusField::CertPath => {
                                if self.doc.cert_path.len() < 128 {
                                    self.doc.cert_path.push(ch);
                                }
                            }
                            FocusField::JwtToken => {
                                if self.doc.jwt_token.len() < 2048 {
                                    self.doc.jwt_token.push(ch);
                                }
                            }
                            FocusField::JwtSecret => self.doc.push_jwt_secret_char(ch),
                            FocusField::SshKey => {
                                if self.doc.ssh_input.len() < 1024 {
                                    self.doc.ssh_input.push(ch);
                                }
                            }
                            FocusField::PwdInput => self.doc.push_password_char(ch),
                            FocusField::None => {}
                        }
                        return true;
                    }
                }
            }
            return false;
        }

        // Global shortcuts when not editing a text field
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, mods) {
                match b.to_ascii_lowercase() {
                    b's' => {
                        let _ = self.doc.export_markdown_to_fs(&mut self.fs);
                        return true;
                    }
                    b'p' => {
                        let _ = self.doc.export_pdf_to_fs(&mut self.fs);
                        return true;
                    }
                    b'j' => {
                        let _ = self.doc.export_json_to_fs(&mut self.fs);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_UP => {
                match self.doc.tab {
                    Tab::X509 => self.doc.scroll_cert(-2),
                    Tab::Jwt => self.doc.scroll_jwt(-2),
                    Tab::SshPwd => {
                        let prev = self.doc.ssh_selected_row.saturating_sub(1);
                        self.doc.select_ssh_row(prev);
                    }
                }
                return true;
            }
            VK_DOWN => {
                match self.doc.tab {
                    Tab::X509 => self.doc.scroll_cert(2),
                    Tab::Jwt => self.doc.scroll_jwt(2),
                    Tab::SshPwd => {
                        let next = (self.doc.ssh_selected_row + 1).min(4);
                        self.doc.select_ssh_row(next);
                    }
                }
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, mods) {
            let ts = now_ms();
            match b.to_ascii_lowercase() {
                b'1' => {
                    self.doc.select_tab(Tab::X509);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_X509, "key.1", "X.509", "switch");
                    return true;
                }
                b'2' => {
                    self.doc.select_tab(Tab::Jwt);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_JWT, "key.2", "JWT", "switch");
                    return true;
                }
                b'3' => {
                    self.doc.select_tab(Tab::SshPwd);
                    self.doc.sem_log.log_human(ts, semantic::NID_TAB_SSH_PWD, "key.3", "SSH & Pwd", "switch");
                    return true;
                }
                b'[' => {
                    self.doc.prev_cert_preset();
                    self.doc.sem_log.log_human(ts, semantic::NID_CERT_PREV, "key.[", "x509", "prev preset");
                    return true;
                }
                b']' => {
                    self.doc.next_cert_preset();
                    self.doc.sem_log.log_human(ts, semantic::NID_CERT_NEXT, "key.]", "x509", "next preset");
                    return true;
                }
                b'r' => {
                    self.doc.reset_all_demos();
                    self.doc.sem_log.log_human(ts, semantic::NID_RESET_DEMO, "key.r", "certlab", "reset");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.tab) {
            Some(
                UiTarget::CertPathInput
                | UiTarget::JwtTokenInput
                | UiTarget::JwtSecretInput
                | UiTarget::SshKeyInput
                | UiTarget::PwdInput,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering Helpers (STRICT `text_width` fitting — ZERO overflow/clipping)
    // ========================================================================

    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        let fitted = fit_text(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let pad = 6;
        let max_w = (rect.width() - pad * 2).max(4);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        let fitted = fit_text(weight, 12, label, max_w);
        let tw = fonts::text_width(weight, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(pad);
        let ty = rect.top + (rect.height() - FONT_H) / 2 + 1;
        fonts::draw_text(surf, &self.font, weight, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_badge(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg: Color,
        fg: Color,
    ) {
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, fg);
        let fitted = fit_text(Weight::Bold, 12, label, (rect.width() - 6).max(4));
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2 + 1;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fitted, fg, rect);
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        display_text: &str,
        placeholder: &str,
        focused: bool,
        is_secret: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = c(p.inset);
        let border = if focused {
            c(p.accent)
        } else if is_secret {
            Color::rgb(64, 130, 110)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let inner = Rect::new(rect.left + 6, rect.top, rect.right - 6, rect.bottom);
        let ty = rect.top + (rect.height() - FONT_H) / 2 + 1;
        if display_text.is_empty() {
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                inner.left,
                ty,
                inner.width(),
                placeholder,
                c(p.muted),
                inner,
            );
        } else {
            let shown = if focused {
                format!("{display_text}_")
            } else {
                String::from(display_text)
            };
            let color = if is_secret { COL_OK_FG } else { c(p.text) };
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                inner.left,
                ty,
                inner.width(),
                &shown,
                color,
                inner,
            );
        }
    }

    // ========================================================================
    // Full Window Paint
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            "CertLab - X.509 / JWT HS256 / SSH & Password Security Workbench",
            win.active,
            true,
            appearance,
        );

        // Background canvas
        surf.fill_rect(
            Rect::new(0, layout::TITLEBAR_H, WIN_W, WIN_H),
            c(p.surface),
        );

        self.draw_topbar(&mut surf, p);
        self.draw_sidebar(&mut surf, p);
        match self.doc.tab {
            Tab::X509 => self.draw_x509_workspace(&mut surf, p),
            Tab::Jwt => self.draw_jwt_workspace(&mut surf, p),
            Tab::SshPwd => self.draw_ssh_pwd_workspace(&mut surf, p),
        }
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_topbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOPBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOPBAR_RECT.bottom - 1, WIN_W, TOPBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::tab_x509_rect(),
            "X.509 / PEM",
            self.doc.tab == Tab::X509,
            true,
            self.hover == Some(UiTarget::TabX509),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_jwt_rect(),
            "JWT / HS256",
            self.doc.tab == Tab::Jwt,
            true,
            self.hover == Some(UiTarget::TabJwt),
            p,
        );
        self.draw_pill(
            surf,
            layout::tab_ssh_pwd_rect(),
            "SSH & Password",
            self.doc.tab == Tab::SshPwd,
            true,
            self.hover == Some(UiTarget::TabSshPwd),
            p,
        );

        self.draw_badge(surf, layout::shield_pill_rect(), "0-LEAK", COL_OK_BG, COL_OK_FG);

        self.draw_pill(
            surf,
            layout::reset_demo_rect(),
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::ResetDemo),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_md_rect(),
            "Export MD",
            false,
            true,
            self.hover == Some(UiTarget::ExportMd),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_pdf_rect(),
            "Export PDF",
            false,
            true,
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
        self.draw_pill(
            surf,
            layout::export_json_rect(),
            "Export JSON",
            false,
            true,
            self.hover == Some(UiTarget::ExportJson),
            p,
        );
    }

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(SIDEBAR_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(SIDEBAR_RECT.right - 1, SIDEBAR_RECT.top, SIDEBAR_RECT.right, SIDEBAR_RECT.bottom),
            c(p.line),
        );

        // Section 1: X.509 Certificates
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            12,
            74,
            212,
            "X.509 CERTIFICATES",
            c(p.accent),
            SIDEBAR_RECT,
        );
        for (i, preset) in self.doc.cert_presets.iter().enumerate().take(3) {
            let r = layout::cert_preset_rect(i);
            let sel = self.doc.tab == Tab::X509 && self.doc.cert_preset_idx == Some(i);
            let hov = self.hover == Some(UiTarget::CertPreset(i));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let fg = if sel { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if sel || hov { c(p.accent) } else { c(p.line) });
            self.draw_text_fit(
                surf,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 6,
                r.top + 6,
                r.width() - 48,
                preset.short_name,
                fg,
                r,
            );
            let (bbg, bfg) = match preset.badge {
                "EXP" => (COL_ERR_BG, COL_ERR_FG),
                "CA" => (COL_INFO_BG, COL_INFO_FG),
                _ => (COL_OK_BG, COL_OK_FG),
            };
            self.draw_badge(
                surf,
                Rect::from_xywh(r.right - 38, r.top + 4, 34, 18),
                preset.badge,
                bbg,
                bfg,
            );
        }

        self.draw_input_box(
            surf,
            layout::cert_path_input_rect(),
            &self.doc.cert_path,
            "/home/cert.pem",
            self.doc.focus == FocusField::CertPath,
            false,
            p,
        );
        self.draw_pill(
            surf,
            layout::load_cert_btn_rect(),
            "Load Cert",
            false,
            true,
            self.hover == Some(UiTarget::LoadCertFile),
            p,
        );
        self.draw_pill(
            surf,
            layout::scan_home_btn_rect(),
            "Scan /home",
            false,
            true,
            self.hover == Some(UiTarget::ScanHomeCerts),
            p,
        );

        surf.fill_rect(Rect::new(10, 239, 226, 240), c(p.line));

        // Section 2: JWT Tokens
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            12,
            245,
            212,
            "JWT TOKENS",
            c(p.accent),
            SIDEBAR_RECT,
        );
        for (i, preset) in self.doc.jwt_presets.iter().enumerate().take(3) {
            let r = layout::jwt_preset_rect(i);
            let sel = self.doc.tab == Tab::Jwt && self.doc.jwt_preset_idx == Some(i);
            let hov = self.hover == Some(UiTarget::JwtPreset(i));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let fg = if sel { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if sel || hov { c(p.accent) } else { c(p.line) });
            self.draw_text_fit(
                surf,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 6,
                r.top + 6,
                r.width() - 52,
                preset.title,
                fg,
                r,
            );
            let (bbg, bfg) = match preset.badge {
                "NONE" => (COL_ERR_BG, COL_ERR_FG),
                "EXP" => (COL_WARN_BG, COL_WARN_FG),
                _ => (COL_OK_BG, COL_OK_FG),
            };
            self.draw_badge(
                surf,
                Rect::from_xywh(r.right - 44, r.top + 4, 40, 18),
                preset.badge,
                bbg,
                bfg,
            );
        }

        surf.fill_rect(Rect::new(10, 353, 226, 354), c(p.line));

        // Section 3: SSH Keys & Masked Passwords
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            12,
            359,
            212,
            "SSH KEYS & PASSWORDS",
            c(p.accent),
            SIDEBAR_RECT,
        );
        for (i, preset) in self.doc.ssh_presets.iter().enumerate().take(2) {
            let r = layout::ssh_preset_rect(i);
            let sel = self.doc.tab == Tab::SshPwd && self.doc.ssh_preset_idx == Some(i);
            let hov = self.hover == Some(UiTarget::SshPreset(i));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let fg = if sel { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, if sel || hov { c(p.accent) } else { c(p.line) });
            self.draw_text_fit(
                surf,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 6,
                r.top + 6,
                r.width() - 62,
                preset.label,
                fg,
                r,
            );
            let (bbg, bfg) = if preset.badge == "ED25519" {
                (COL_OK_BG, COL_OK_FG)
            } else {
                (COL_INFO_BG, COL_INFO_FG)
            };
            self.draw_badge(
                surf,
                Rect::from_xywh(r.right - 56, r.top + 4, 52, 18),
                preset.badge,
                bbg,
                bfg,
            );
        }
        self.draw_pill(
            surf,
            layout::gen_demo_ssh_rect(),
            "Gen Demo Ed25519 Key",
            false,
            true,
            self.hover == Some(UiTarget::GenDemoSsh),
            p,
        );

        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            12,
            465,
            212,
            "Password Samples (Masked):",
            c(p.muted),
            SIDEBAR_RECT,
        );
        let p_labels = ["Weak", "Fair", "Strong"];
        for (i, &lbl) in p_labels.iter().enumerate() {
            self.draw_pill(
                surf,
                layout::pwd_preset_rect(i),
                lbl,
                false,
                true,
                self.hover == Some(UiTarget::PwdPreset(i)),
                p,
            );
        }
        self.draw_pill(
            surf,
            layout::load_demo_secret_rect(),
            "Demo HMAC",
            false,
            true,
            self.hover == Some(UiTarget::LoadDemoSecret),
            p,
        );
        self.draw_pill(
            surf,
            layout::wipe_secrets_rect(),
            "Wipe Secrets",
            false,
            true,
            self.hover == Some(UiTarget::WipeSecrets),
            p,
        );
    }

    // ========================================================================
    // Tab 1: X.509 / PEM Certificate Inspector
    // ========================================================================

    fn draw_x509_workspace(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Banner Card
        let br = layout::cert_banner_rect();
        surf.fill_rounded_rect(br, 6, c(p.raised));
        surf.draw_rounded_outline(br, 6, c(p.line));

        match &self.doc.cert_parsed {
            Ok(cert) => {
                let title = if cert.subject.cn.is_empty() {
                    &cert.subject.formatted
                } else {
                    &cert.subject.cn
                };
                self.draw_text_fit(
                    surf,
                    Weight::Bold,
                    16,
                    br.left + 12,
                    br.top + 8,
                    br.width() - 210,
                    title,
                    c(p.text),
                    br,
                );
                let sub = format!(
                    "Issuer: {}  |  X.509 v{}  |  {}  |  {} DER bytes",
                    cert.issuer.cn, cert.version, cert.pubkey_alg_name, cert.der_len
                );
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    br.left + 12,
                    br.top + 36,
                    br.width() - 210,
                    &sub,
                    c(p.muted),
                    br,
                );
                let (vbg, vfg) = match cert.validity_status {
                    CertValidityStatus::Valid => (COL_OK_BG, COL_OK_FG),
                    CertValidityStatus::NotYetValid => (COL_WARN_BG, COL_WARN_FG),
                    CertValidityStatus::Expired => (COL_ERR_BG, COL_ERR_FG),
                };
                self.draw_badge(
                    surf,
                    Rect::from_xywh(br.right - 92, br.top + 10, 80, 22),
                    cert.validity_status.badge(),
                    vbg,
                    vfg,
                );
                let ca_lbl = if cert.is_ca { "ROOT CA" } else { "LEAF TLS" };
                let (cbg, cfg) = if cert.is_ca {
                    (COL_INFO_BG, COL_INFO_FG)
                } else {
                    (c(p.inset), c(p.accent))
                };
                self.draw_badge(
                    surf,
                    Rect::from_xywh(br.right - 182, br.top + 10, 84, 22),
                    ca_lbl,
                    cbg,
                    cfg,
                );
                let san_cnt = format!("SANs: {}", cert.san_dns.len());
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    br.right - 182,
                    br.top + 38,
                    170,
                    &san_cnt,
                    c(p.muted),
                    br,
                );
            }
            Err(err) => {
                self.draw_text_fit(
                    surf,
                    Weight::Bold,
                    14,
                    br.left + 12,
                    br.top + 12,
                    br.width() - 24,
                    "Certificate Parse Error",
                    COL_ERR_FG,
                    br,
                );
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    br.left + 12,
                    br.top + 36,
                    br.width() - 24,
                    err,
                    c(p.text),
                    br,
                );
            }
        }

        // View & Quick Action Strip
        self.draw_pill(
            surf,
            layout::cert_view_fields_rect(),
            "Fields",
            self.doc.cert_view == CertSubView::Fields,
            true,
            self.hover == Some(UiTarget::CertViewFields),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_view_der_rect(),
            "ASN.1 DER",
            self.doc.cert_view == CertSubView::Asn1Der,
            true,
            self.hover == Some(UiTarget::CertViewDer),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_view_pem_rect(),
            "PEM Armor",
            self.doc.cert_view == CertSubView::PemArmor,
            true,
            self.hover == Some(UiTarget::CertViewPem),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_verify_chain_rect(),
            "Verify Chain",
            false,
            true,
            self.hover == Some(UiTarget::CertVerifyChain),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_copy_sha256_rect(),
            "Copy SHA-256",
            false,
            self.doc.cert_parsed.is_ok(),
            self.hover == Some(UiTarget::CertCopySha256),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_save_pem_rect(),
            "Save .pem",
            false,
            true,
            self.hover == Some(UiTarget::CertSavePem),
            p,
        );

        // Main 10-row Table Card
        let tc = layout::cert_table_card_rect();
        surf.fill_rounded_rect(tc, 6, c(p.inset));
        surf.draw_rounded_outline(tc, 6, c(p.line));

        match self.doc.cert_view {
            CertSubView::Fields => {
                let rows = self.doc.cert_field_rows();
                for i in 0..CERT_VISIBLE_ROWS {
                    let r = layout::cert_row_rect(i);
                    let sel = self.doc.cert_selected_row == i;
                    let hov = self.hover == Some(UiTarget::CertRow(i));
                    if sel {
                        surf.fill_rounded_rect(r, 3, c(p.selection));
                    } else if hov {
                        surf.fill_rounded_rect(r, 3, c(p.raised));
                    } else if i % 2 == 1 {
                        surf.fill_rounded_rect(r, 3, c(p.surface));
                    }
                    let (k, v) = rows
                        .get(i)
                        .map(|(a, b)| (a.as_str(), b.as_str()))
                        .unwrap_or(("-", ""));
                    let k_col = if sel { c(p.on_selection) } else { c(p.accent) };
                    let v_col = if sel { c(p.on_selection) } else { c(p.text) };
                    self.draw_text_fit(surf, Weight::Bold, 12, r.left + 6, r.top + 3, 136, k, k_col, r);
                    self.draw_text_fit(
                        surf,
                        Weight::Regular,
                        12,
                        r.left + 148,
                        r.top + 3,
                        r.width() - 154,
                        v,
                        v_col,
                        r,
                    );
                }
            }
            CertSubView::Asn1Der => {
                let tree_rows = self
                    .doc
                    .cert_parsed
                    .as_ref()
                    .map(|c| c.der_tree.as_slice())
                    .unwrap_or(&[]);
                for i in 0..CERT_VISIBLE_ROWS {
                    let r = layout::cert_row_rect(i);
                    let sel = self.doc.cert_selected_row == i;
                    let hov = self.hover == Some(UiTarget::CertRow(i));
                    if sel {
                        surf.fill_rounded_rect(r, 3, c(p.selection));
                    } else if hov {
                        surf.fill_rounded_rect(r, 3, c(p.raised));
                    } else if i % 2 == 1 {
                        surf.fill_rounded_rect(r, 3, c(p.surface));
                    }
                    if let Some(node) = tree_rows.get(self.doc.cert_scroll + i) {
                        let indent = (node.depth.min(6) as i32) * 10;
                        let left_lbl = format!("0x{:03X} {}", node.offset, node.tag_name);
                        let right_lbl = format!("[{}B] {}", node.length, node.preview);
                        let k_col = if sel { c(p.on_selection) } else { c(p.accent) };
                        let v_col = if sel { c(p.on_selection) } else { c(p.text) };
                        self.draw_text_fit(
                            surf,
                            Weight::Bold,
                            12,
                            r.left + 6 + indent,
                            r.top + 3,
                            (230 - indent).max(80),
                            &left_lbl,
                            k_col,
                            r,
                        );
                        self.draw_text_fit(
                            surf,
                            Weight::Regular,
                            12,
                            r.left + 244,
                            r.top + 3,
                            r.width() - 250,
                            &right_lbl,
                            v_col,
                            r,
                        );
                    }
                }
            }
            CertSubView::PemArmor => {
                let lines: Vec<&str> = self.doc.cert_raw_pem.lines().collect();
                for i in 0..CERT_VISIBLE_ROWS {
                    let r = layout::cert_row_rect(i);
                    let sel = self.doc.cert_selected_row == i;
                    let hov = self.hover == Some(UiTarget::CertRow(i));
                    if sel {
                        surf.fill_rounded_rect(r, 3, c(p.selection));
                    } else if hov {
                        surf.fill_rounded_rect(r, 3, c(p.raised));
                    }
                    let abs_i = self.doc.cert_scroll + i;
                    if let Some(line) = lines.get(abs_i) {
                        let ln = format!("{:02}", abs_i + 1);
                        let k_col = if sel { c(p.on_selection) } else { c(p.muted) };
                        let v_col = if sel { c(p.on_selection) } else { c(p.text) };
                        self.draw_text_fit(surf, Weight::Regular, 12, r.left + 6, r.top + 3, 28, &ln, k_col, r);
                        self.draw_text_fit(
                            surf,
                            Weight::Regular,
                            12,
                            r.left + 38,
                            r.top + 3,
                            r.width() - 44,
                            line,
                            v_col,
                            r,
                        );
                    }
                }
            }
        }

        // Bottom X.509 Action Bar
        self.draw_pill(
            surf,
            layout::cert_scroll_up_rect(),
            "Scroll Up",
            false,
            self.doc.cert_scroll > 0,
            self.hover == Some(UiTarget::CertScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_scroll_down_rect(),
            "Scroll Down",
            false,
            true,
            self.hover == Some(UiTarget::CertScrollDown),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_check_expiry_rect(),
            "Check Expiry",
            false,
            true,
            self.hover == Some(UiTarget::CertCheckExpiry),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_export_md_rect(),
            "Export Cert MD",
            false,
            true,
            self.hover == Some(UiTarget::CertExportMd),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_prev_rect(),
            "< Prev Cert",
            false,
            true,
            self.hover == Some(UiTarget::CertPrev),
            p,
        );
        self.draw_pill(
            surf,
            layout::cert_next_rect(),
            "Next Cert >",
            false,
            true,
            self.hover == Some(UiTarget::CertNext),
            p,
        );

        // Wrapped Selected Field Detail Card
        let db = layout::cert_detail_box_rect();
        surf.fill_rounded_rect(db, 6, c(p.raised));
        surf.draw_rounded_outline(db, 6, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            db.left + 10,
            db.top + 6,
            db.width() - 20,
            "INSPECTOR DETAIL (FULL UNTRUNCATED VALUE)",
            c(p.accent),
            db,
        );
        let wrapped = wrap_text(Weight::Regular, 12, &self.doc.cert_detail_note, db.width() - 20, 3);
        for (li, line) in wrapped.iter().enumerate() {
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                db.left + 10,
                db.top + 26 + (li as i32) * 18,
                db.width() - 20,
                line,
                c(p.text),
                db,
            );
        }
    }

    // ========================================================================
    // Tab 2: JWT Decoder & HS256 Verifier
    // ========================================================================

    fn draw_jwt_workspace(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = &self.doc.jwt_report;
        let br = layout::jwt_banner_rect();
        surf.fill_rounded_rect(br, 6, c(p.raised));
        surf.draw_rounded_outline(br, 6, if r.alg_none_vuln { COL_ERR_FG } else { c(p.line) });

        let heading = format!("JWT Inspector — alg: {}  |  sub: {}", r.alg, r.sub);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            14,
            br.left + 12,
            br.top + 8,
            br.width() - 230,
            &heading,
            c(p.text),
            br,
        );
        let subline = format!(
            "Issuer: {}  |  Aud: {}  |  H:{}B P:{}B S:{}B",
            r.iss, r.aud, r.header_bytes, r.payload_bytes, r.sig_bytes
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            br.left + 12,
            br.top + 32,
            br.width() - 230,
            &subline,
            c(p.muted),
            br,
        );

        let (sbg, sfg) = match r.sig_status {
            JwtSigStatus::ValidHs256 => (COL_OK_BG, COL_OK_FG),
            JwtSigStatus::MissingSecret | JwtSigStatus::UnsupportedAlg => (COL_WARN_BG, COL_WARN_FG),
            JwtSigStatus::InvalidSignature
            | JwtSigStatus::InsecureAlgNone
            | JwtSigStatus::Malformed => (COL_ERR_BG, COL_ERR_FG),
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(br.right - 134, br.top + 8, 124, 22),
            r.sig_status.badge(),
            sbg,
            sfg,
        );
        let exp_lbl = if r.is_expired { "EXPIRED" } else { "ACTIVE" };
        let (ebg, efg) = if r.is_expired {
            (COL_WARN_BG, COL_WARN_FG)
        } else {
            (COL_OK_BG, COL_OK_FG)
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(br.right - 210, br.top + 8, 70, 22),
            exp_lbl,
            ebg,
            efg,
        );

        // Token & Masked Secret Inputs
        self.draw_text_fit(surf, Weight::Bold, 12, 246, 148, 44, "Token:", c(p.accent), WORKSPACE_RECT);
        self.draw_input_box(
            surf,
            layout::jwt_token_input_rect(),
            &self.doc.jwt_token,
            "eyJhbGciOiJIUzI1NiIs...",
            self.doc.focus == FocusField::JwtToken,
            false,
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_decode_btn_rect(),
            "Decode",
            false,
            true,
            self.hover == Some(UiTarget::JwtDecodeBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_tamper_btn_rect(),
            "Tamper",
            false,
            true,
            self.hover == Some(UiTarget::JwtTamperBtn),
            p,
        );

        self.draw_text_fit(surf, Weight::Bold, 12, 246, 180, 56, "Secret:", COL_OK_FG, WORKSPACE_RECT);
        // STRICT ZERO-LEAK: render ONLY masked stars!
        let masked_secret = self.doc.jwt_secret_masked();
        self.draw_input_box(
            surf,
            layout::jwt_secret_input_rect(),
            &masked_secret,
            "(masked HS256 secret — zero-leak)",
            self.doc.focus == FocusField::JwtSecret,
            true,
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_verify_btn_rect(),
            "Verify HS256",
            false,
            true,
            self.hover == Some(UiTarget::JwtVerifyBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_demo_key_btn_rect(),
            "Demo Key",
            false,
            true,
            self.hover == Some(UiTarget::JwtDemoKeyBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_clear_key_btn_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::JwtClearKeyBtn),
            p,
        );

        // Sub-view Bar
        self.draw_pill(
            surf,
            layout::jwt_view_decoded_rect(),
            "Decoded JSON",
            self.doc.jwt_view == JwtSubView::Decoded,
            true,
            self.hover == Some(UiTarget::JwtViewDecoded),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_view_audit_rect(),
            "Security Audit",
            self.doc.jwt_view == JwtSubView::SecurityAudit,
            true,
            self.hover == Some(UiTarget::JwtViewAudit),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_sign_btn_rect(),
            "Sign HS256",
            false,
            self.doc.jwt_secret_len() > 0,
            self.hover == Some(UiTarget::JwtSignBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_scroll_up_rect(),
            "Scroll Up",
            false,
            self.doc.jwt_scroll > 0,
            self.hover == Some(UiTarget::JwtScrollUp),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_scroll_down_rect(),
            "Scroll Dn",
            false,
            true,
            self.hover == Some(UiTarget::JwtScrollDown),
            p,
        );
        self.draw_pill(
            surf,
            layout::jwt_copy_claims_rect(),
            "Copy Claims",
            false,
            true,
            self.hover == Some(UiTarget::JwtCopyClaims),
            p,
        );

        // Left Card: Header + Pretty JSON / Findings
        let lc = layout::jwt_left_card_rect();
        surf.fill_rounded_rect(lc, 6, c(p.inset));
        surf.draw_rounded_outline(lc, 6, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            lc.left + 8,
            lc.top + 6,
            lc.width() - 16,
            "HEADER & SECURITY CHECKS",
            c(p.accent),
            lc,
        );
        let h_rows = self.doc.jwt_header_rows();
        for (i, (k, v)) in h_rows.iter().enumerate() {
            let rr = layout::jwt_header_row_rect(i);
            let sel = self.doc.jwt_selected_row == i;
            let hov = self.hover == Some(UiTarget::JwtHeaderRow(i));
            if sel {
                surf.fill_rounded_rect(rr, 3, c(p.selection));
            } else if hov {
                surf.fill_rounded_rect(rr, 3, c(p.raised));
            }
            let k_col = if sel { c(p.on_selection) } else { c(p.accent) };
            let v_col = if sel {
                c(p.on_selection)
            } else if i == 3 && r.alg_none_vuln {
                COL_ERR_FG
            } else {
                c(p.text)
            };
            self.draw_text_fit(surf, Weight::Bold, 12, rr.left + 5, rr.top + 3, 52, k, k_col, rr);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rr.left + 60,
                rr.top + 3,
                rr.width() - 66,
                v,
                v_col,
                rr,
            );
        }

        // Lower half of Left Card: Pretty Header JSON or Security Findings
        let hj = layout::jwt_header_json_rect();
        surf.fill_rounded_rect(hj, 4, c(p.surface));
        surf.draw_rounded_outline(hj, 4, c(p.line));
        if self.doc.jwt_view == JwtSubView::Decoded {
            let lines: Vec<&str> = r.header_json_pretty.lines().collect();
            for (li, line) in lines.iter().skip(self.doc.jwt_scroll).take(5).enumerate() {
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    hj.left + 6,
                    hj.top + 5 + (li as i32) * 17,
                    hj.width() - 12,
                    line,
                    c(p.text),
                    hj,
                );
            }
        } else {
            for (li, warn) in r.warnings.iter().take(5).enumerate() {
                let col = if warn.starts_with("CRITICAL") {
                    COL_ERR_FG
                } else if warn.starts_with("WARN") {
                    COL_WARN_FG
                } else if warn.starts_with("PASS") {
                    COL_OK_FG
                } else {
                    c(p.text)
                };
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    12,
                    hj.left + 6,
                    hj.top + 5 + (li as i32) * 17,
                    hj.width() - 12,
                    warn,
                    col,
                    hj,
                );
            }
        }

        // Right Card: Decoded Claims
        let rc = layout::jwt_right_card_rect();
        surf.fill_rounded_rect(rc, 6, c(p.inset));
        surf.draw_rounded_outline(rc, 6, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            rc.left + 8,
            rc.top + 6,
            rc.width() - 16,
            "DECODED PAYLOAD CLAIMS",
            c(p.accent),
            rc,
        );
        let c_rows = self.doc.jwt_claim_rows();
        for (i, (k, v)) in c_rows.iter().enumerate() {
            let rr = layout::jwt_claim_row_rect(i);
            let sel = self.doc.jwt_selected_row == 4 + i;
            let hov = self.hover == Some(UiTarget::JwtClaimRow(i));
            if sel {
                surf.fill_rounded_rect(rr, 3, c(p.selection));
            } else if hov {
                surf.fill_rounded_rect(rr, 3, c(p.raised));
            } else if i % 2 == 1 {
                surf.fill_rounded_rect(rr, 3, c(p.surface));
            }
            let k_col = if sel { c(p.on_selection) } else { c(p.accent) };
            let v_col = if sel {
                c(p.on_selection)
            } else if i == 6 && r.is_expired {
                COL_WARN_FG
            } else {
                c(p.text)
            };
            self.draw_text_fit(surf, Weight::Bold, 12, rr.left + 5, rr.top + 3, 52, k, k_col, rr);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rr.left + 60,
                rr.top + 3,
                rr.width() - 66,
                v,
                v_col,
                rr,
            );
        }

        // Bottom JWT Detail / Security Warning Box
        let db = layout::jwt_detail_box_rect();
        surf.fill_rounded_rect(db, 6, c(p.raised));
        surf.draw_rounded_outline(db, 6, if r.alg_none_vuln { COL_ERR_FG } else { c(p.line) });
        let header_line = if r.alg_none_vuln {
            "CRITICAL SECURITY ALERT: alg:none UNSIGNED TOKEN DETECTED"
        } else {
            "JWT DETAIL & VERIFICATION STATUS (HMAC SECRET STRICTLY REDACTED)"
        };
        let hdr_col = if r.alg_none_vuln { COL_ERR_FG } else { c(p.accent) };
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            db.left + 10,
            db.top + 6,
            db.width() - 20,
            header_line,
            hdr_col,
            db,
        );
        let note = if r.alg_none_vuln {
            "This token declares alg=none with no cryptographic signature. Any attacker can forge arbitrary role/sub claims. Always reject alg=none on the server!"
        } else {
            &self.doc.jwt_detail_note
        };
        let wrapped = wrap_text(Weight::Regular, 12, note, db.width() - 20, 2);
        for (li, line) in wrapped.iter().enumerate() {
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                db.left + 10,
                db.top + 26 + (li as i32) * 18,
                db.width() - 20,
                line,
                c(p.text),
                db,
            );
        }
    }

    // ========================================================================
    // Tab 3: OpenSSH Key Fingerprint & Masked Password Entropy Auditor
    // ========================================================================

    fn draw_ssh_pwd_workspace(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Top Card: OpenSSH Public Key Fingerprint Inspector
        let sc = layout::ssh_card_rect();
        surf.fill_rounded_rect(sc, 6, c(p.raised));
        surf.draw_rounded_outline(sc, 6, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            sc.left + 10,
            sc.top + 6,
            sc.width() - 120,
            "OPENSSH PUBLIC KEY FINGERPRINT INSPECTOR (SHA256 + MD5)",
            c(p.accent),
            sc,
        );
        if let Ok(ssh) = &self.doc.ssh_parsed {
            let (gbg, gfg) = match ssh.grade {
                "STRONG" => (COL_OK_BG, COL_OK_FG),
                "MODERATE" => (COL_WARN_BG, COL_WARN_FG),
                _ => (COL_ERR_BG, COL_ERR_FG),
            };
            self.draw_badge(
                surf,
                Rect::from_xywh(sc.right - 92, sc.top + 4, 82, 18),
                ssh.grade,
                gbg,
                gfg,
            );
        }

        self.draw_input_box(
            surf,
            layout::ssh_key_input_rect(),
            &self.doc.ssh_input,
            "ssh-ed25519 AAAA... user@host",
            self.doc.focus == FocusField::SshKey,
            false,
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_parse_btn_rect(),
            "Parse Key",
            false,
            true,
            self.hover == Some(UiTarget::SshParseBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_gen_btn_rect(),
            "Gen Ed25519",
            false,
            true,
            self.hover == Some(UiTarget::SshGenBtn),
            p,
        );

        let ssh_rows = self.doc.ssh_result_rows();
        for (i, (k, v)) in ssh_rows.iter().enumerate() {
            let rr = layout::ssh_row_rect(i);
            let sel = self.doc.ssh_selected_row == i;
            let hov = self.hover == Some(UiTarget::SshRow(i));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.surface)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(rr, 3, bg);
            let k_col = if sel { c(p.on_selection) } else { c(p.accent) };
            let v_col = if sel { c(p.on_selection) } else { c(p.text) };
            self.draw_text_fit(surf, Weight::Bold, 12, rr.left + 8, rr.top + 4, 90, k, k_col, rr);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rr.left + 104,
                rr.top + 4,
                rr.width() - 112,
                v,
                v_col,
                rr,
            );
        }

        self.draw_pill(
            surf,
            layout::ssh_load_ed25519_rect(),
            "Load Ed25519",
            self.doc.ssh_preset_idx == Some(0),
            true,
            self.hover == Some(UiTarget::SshLoadEd25519),
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_load_rsa2048_rect(),
            "Load RSA-2048",
            self.doc.ssh_preset_idx == Some(1),
            true,
            self.hover == Some(UiTarget::SshLoadRsa2048),
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_copy_sha256_rect(),
            "Copy SHA256",
            false,
            self.doc.ssh_parsed.is_ok(),
            self.hover == Some(UiTarget::SshCopySha256),
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_copy_md5_rect(),
            "Copy MD5",
            false,
            self.doc.ssh_parsed.is_ok(),
            self.hover == Some(UiTarget::SshCopyMd5),
            p,
        );
        self.draw_pill(
            surf,
            layout::ssh_save_pub_rect(),
            "Save .pub to /home",
            false,
            true,
            self.hover == Some(UiTarget::SshSavePub),
            p,
        );

        // Bottom Card: Pure-Integer Password Entropy & Strength Auditor (STRICTLY MASKED)
        let pc = layout::pwd_card_rect();
        surf.fill_rounded_rect(pc, 6, c(p.raised));
        surf.draw_rounded_outline(pc, 6, c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            pc.left + 10,
            pc.top + 6,
            pc.width() - 140,
            "PASSWORD ENTROPY & STRENGTH AUDITOR (STRICTLY MASKED)",
            c(p.accent),
            pc,
        );
        let pa = &self.doc.pwd_audit;
        let (tbg, tfg) = match pa.tier {
            PasswordTier::Excellent | PasswordTier::Strong => (COL_OK_BG, COL_OK_FG),
            PasswordTier::Fair => (COL_WARN_BG, COL_WARN_FG),
            PasswordTier::Weak | PasswordTier::Critical => (COL_ERR_BG, COL_ERR_FG),
            PasswordTier::Empty => (c(p.inset), c(p.muted)),
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(pc.right - 102, pc.top + 4, 92, 18),
            pa.tier.label(),
            tbg,
            tfg,
        );

        self.draw_text_fit(surf, Weight::Bold, 12, 254, 342, 72, "Password:", COL_OK_FG, pc);
        // STRICT ZERO-LEAK: render ONLY masked stars!
        let masked_pwd = self.doc.pwd_input_masked();
        self.draw_input_box(
            surf,
            layout::pwd_input_rect(),
            &masked_pwd,
            "(type password — masked & zero-leak)",
            self.doc.focus == FocusField::PwdInput,
            true,
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_audit_btn_rect(),
            "Audit",
            false,
            true,
            self.hover == Some(UiTarget::PwdAuditBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_clear_btn_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::PwdClearBtn),
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_gen_strong_btn_rect(),
            "Gen Strong",
            false,
            true,
            self.hover == Some(UiTarget::PwdGenStrongBtn),
            p,
        );

        // Strength Meter Bar + Pure-Integer Entropy Metrics
        let mr = layout::pwd_meter_rect();
        surf.fill_rounded_rect(mr, 4, c(p.inset));
        surf.draw_rounded_outline(mr, 4, c(p.line));
        let bar_area = Rect::from_xywh(mr.left + 6, mr.top + 6, 150, 14);
        surf.fill_rounded_rect(bar_area, 3, c(p.surface));
        let pct = pa.tier.score_pct() as i32;
        let fill_w = (bar_area.width() * pct) / 100;
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(bar_area.left, bar_area.top, fill_w.max(4), bar_area.height()),
                3,
                tfg,
            );
        }
        let metrics = format!(
            "Len: {}  |  Pool: {}  |  Entropy: {}.{} bits  |  Crack: {}",
            pa.length,
            pa.pool_size,
            pa.effective_entropy_tenths / 10,
            pa.effective_entropy_tenths % 10,
            pa.tier.crack_resistance()
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            bar_area.right + 10,
            mr.top + 6,
            mr.right - (bar_area.right + 16),
            &metrics,
            c(p.text),
            mr,
        );

        // 6 Checklist Items (2 columns x 3 rows)
        for (i, chk) in pa.checks.iter().enumerate().take(6) {
            let cr = layout::pwd_check_row_rect(i);
            let sel = self.doc.pwd_selected_check == i;
            let hov = self.hover == Some(UiTarget::PwdCheckRow(i));
            let bg = if sel {
                c(p.selection)
            } else if hov {
                c(p.surface)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(cr, 3, bg);
            let (mbg, mfg, mark) = if chk.passed {
                (COL_OK_BG, COL_OK_FG, "PASS")
            } else {
                (COL_ERR_BG, COL_ERR_FG, "FAIL")
            };
            self.draw_badge(
                surf,
                Rect::from_xywh(cr.left + 4, cr.top + 3, 42, 17),
                mark,
                mbg,
                mfg,
            );
            let ink = if sel { c(p.on_selection) } else { c(p.text) };
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                cr.left + 52,
                cr.top + 4,
                cr.width() - 58,
                chk.label,
                ink,
                cr,
            );
        }

        // Sample Buttons
        self.draw_pill(
            surf,
            layout::pwd_sample_weak_rect(),
            "Sample: Weak",
            false,
            true,
            self.hover == Some(UiTarget::PwdSampleWeak),
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_sample_fair_rect(),
            "Sample: Moderate",
            false,
            true,
            self.hover == Some(UiTarget::PwdSampleFair),
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_sample_strong_rect(),
            "Sample: Strong",
            false,
            true,
            self.hover == Some(UiTarget::PwdSampleStrong),
            p,
        );
        self.draw_pill(
            surf,
            layout::pwd_wipe_btn_rect(),
            "Wipe Buffer",
            false,
            true,
            self.hover == Some(UiTarget::PwdWipeBtn),
            p,
        );

        // Zero-Leak Shield Banner
        let sb = layout::pwd_shield_banner_rect();
        surf.fill_rounded_rect(sb, 4, COL_OK_BG);
        surf.draw_rounded_outline(sb, 4, COL_OK_FG);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            sb.left + 10,
            sb.top + 5,
            sb.width() - 20,
            "ZERO-LEAK SHIELD: Password & HMAC keys masked in UI and redacted in ui-tree, status & reports",
            COL_OK_FG,
            sb,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let msg = format!("CertLab [{}]  |  {}", self.doc.tab.label(), self.doc.status);
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 6,
            WIN_W - 150,
            &msg,
            c(p.text),
            STATUS_RECT,
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            WIN_W - 134,
            STATUS_RECT.top + 6,
            124,
            "1-3 Tabs | Alt+F4",
            c(p.muted),
            STATUS_RECT,
        );
    }
}

pub fn run_main(_args: &[u8]) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "CertLab",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees minimal bare-metal 64 KiB user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut user_interaction = false;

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
                        app.win_drag = None;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let arg_len = (act.arg_len as usize).min(act.arg.len());
                    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                    let tree_snap = semantic::build_semantic_tree_for_dispatch(
                        &app.doc,
                        act.node_id,
                        arg_str,
                    );
                    let act_id = act.act_id;
                    let ts = now_ms();
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("certlab"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&tree_snap),
                        |nid, action| {
                            let app_ref = &mut *app;
                            semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            )
                        },
                    );
                    let inner_logs = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    for e in inner_logs.entries() {
                        app.doc.sem_log.record(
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
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            if let Some(target) = layout::hit_ui(p.x, p.y, app.doc.tab) {
                                app.handle_click(target);
                            } else {
                                app.doc.focus = FocusField::None;
                            }
                            redraw = true;
                            user_interaction = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y, app.doc.tab);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if WORKSPACE_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            let delta = if p.wheel > 0 { -2 } else { 2 };
                            let dir = if p.wheel > 0 { "up" } else { "down" };
                            match app.doc.tab {
                                Tab::X509 => {
                                    app.doc.scroll_cert(delta);
                                    app.doc.sem_log.log_human(
                                        ts,
                                        semantic::NID_CERT_BANNER,
                                        "wheel.scroll",
                                        "X.509 View",
                                        dir,
                                    );
                                }
                                Tab::Jwt => {
                                    app.doc.scroll_jwt(delta);
                                    app.doc.sem_log.log_human(
                                        ts,
                                        semantic::NID_JWT_JSON_SCROLL,
                                        "wheel.scroll",
                                        "JWT JSON",
                                        dir,
                                    );
                                }
                                Tab::SshPwd => {}
                            }
                            redraw = true;
                            user_interaction = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            return 0;
        }
    }
}
