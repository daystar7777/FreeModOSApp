//! QRStudio stateful document engine: live encoding, undo/redo history, template presets,
//! live ISO self-verification, and filesystem save/load/export via `studio_io::FsBackend`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::barcode::{
    ean13_check_digit, encode_code128b, encode_ean13, verify_linear_barcode, LinearBarcode,
    LinearKind,
};
use crate::export::{
    deserialize_project_json, export_a4_label_pdf, export_png_bytes, export_svg,
    serialize_project_json,
};
use crate::model::{
    contrast_badge_text, contrast_ratio_x10, CodeMode, ColorTheme, FocusField, ModuleStyle,
    PayloadTemplate, ProjectSnapshot, WifiSecurity,
};
use crate::qr::{encode_qr, verify_qr_matrix, QrEcc, QrMatrix};

pub const MAX_UNDO: usize = 24;
pub const DEFAULT_PROJECT_PATH: &str = "/home/project.qr.json";
pub const DEFAULT_SVG_PATH: &str = "/home/qrcode.svg";
pub const DEFAULT_PNG_PATH: &str = "/home/qrcode.png";
pub const DEFAULT_PDF_PATH: &str = "/home/qr_labels.pdf";

/// Cross-target timestamp in milliseconds (pure integer, zero float).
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedCode {
    Qr(QrMatrix),
    Linear(LinearBarcode),
    Error(String),
}

pub struct QrDocument {
    pub state: ProjectSnapshot,
    pub payload: String,
    pub rendered: RenderedCode,
    pub focus: FocusField,
    pub project_path: String,
    pub status: String,
    pub verify_badge: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<ProjectSnapshot>,
    redo_stack: Vec<ProjectSnapshot>,
}

impl QrDocument {
    pub fn new() -> Self {
        let state = ProjectSnapshot::default_showcase();
        let mut sem_log = SemanticLogger::new("qrstudio");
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
            "qrstudio",
            "mode=qr tpl=url ecc=M",
        );
        let mut doc = Self {
            state,
            payload: String::new(),
            rendered: RenderedCode::Error(String::new()),
            focus: FocusField::Slot(0),
            project_path: String::from(DEFAULT_PROJECT_PATH),
            status: String::from("Ready — ISO/IEC 18004 QR Code live"),
            verify_badge: String::from("ISO/IEC 18004 Verified"),
            dirty: false,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.rebuild();
        doc
    }

    pub fn is_slot_secret(&self, slot: usize) -> bool {
        self.state.template == PayloadTemplate::Wifi && slot == 1
    }

    pub fn redacted_payload(&self) -> String {
        self.state.build_redacted_payload()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.state.clone());
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.state.clone());
            self.state = prev;
            self.rebuild();
            self.status = String::from("Undid last change");
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.state.clone());
            self.state = next;
            self.rebuild();
            self.status = String::from("Redid change");
            true
        } else {
            false
        }
    }

    pub fn rebuild(&mut self) {
        self.payload = self.state.build_payload();
        self.rendered = match self.state.mode {
            CodeMode::QrCode => match encode_qr(self.payload.as_bytes(), self.state.ecc) {
                Ok(m) => RenderedCode::Qr(m),
                Err(e) => RenderedCode::Error(String::from(e)),
            },
            CodeMode::Code128 => match encode_code128b(&self.payload) {
                Ok(b) => RenderedCode::Linear(b),
                Err(e) => RenderedCode::Error(String::from(e)),
            },
            CodeMode::Ean13 => match encode_ean13(&self.payload) {
                Ok(b) => RenderedCode::Linear(b),
                Err(e) => RenderedCode::Error(String::from(e)),
            },
        };
        self.verify_badge = match &self.rendered {
            RenderedCode::Qr(qr) => format!(
                "ISO/IEC 18004 · Auto Mask {} · {} B",
                qr.mask, qr.data_bytes
            ),
            RenderedCode::Linear(bc) => match bc.kind {
                LinearKind::Code128B => {
                    format!("ISO/IEC 15417 · {} mod · Chk {}", bc.modules.len(), bc.checksum)
                }
                LinearKind::Ean13 => {
                    format!("ISO/IEC 15420 · 95 mod · Chk {}", bc.checksum)
                }
            },
            RenderedCode::Error(_) => String::from("Encoding Error — Check Input"),
        };
    }

    /// Run full live ISO verification (re-decoding QR matrix & RS syndromes or 1D checksums).
    pub fn run_live_verify(&mut self) -> bool {
        match &self.rendered {
            RenderedCode::Qr(qr) => match verify_qr_matrix(qr) {
                Ok(decoded) if decoded == self.payload.as_bytes() => {
                    self.verify_badge = format!(
                        "VERIFIED OK · V{} ECC {} · 0 RS err",
                        qr.version,
                        qr.ecc.short_code()
                    );
                    self.status = format!(
                        "ISO/IEC 18004 Verified: {} bytes decoded cleanly, 0 RS syndrome errors (Mask {})",
                        decoded.len(),
                        qr.mask
                    );
                    true
                }
                Ok(_) => {
                    self.status = String::from("Verify failed: decoded payload mismatch");
                    false
                }
                Err(e) => {
                    self.status = format!("Verify failed: {e}");
                    false
                }
            },
            RenderedCode::Linear(bc) => match verify_linear_barcode(bc) {
                Ok(msg) => {
                    self.verify_badge = format!("VERIFIED OK · {}", self.state.mode.iso_name());
                    self.status = format!("{msg} ({} modules, chk {})", bc.modules.len(), bc.checksum);
                    true
                }
                Err(e) => {
                    self.status = format!("Verify failed: {e}");
                    false
                }
            },
            RenderedCode::Error(e) => {
                self.status = format!("Cannot verify: {e}");
                false
            }
        }
    }

    pub fn contrast_badge(&self) -> String {
        let (fg, bg) = self.state.theme.colors();
        contrast_badge_text(fg, bg)
    }

    pub fn contrast_x10(&self) -> u32 {
        let (fg, bg) = self.state.theme.colors();
        contrast_ratio_x10(fg, bg)
    }

    pub fn spec_badge(&self) -> String {
        match &self.rendered {
            RenderedCode::Qr(qr) => format!(
                "Version {} · {}x{} · ECC {}",
                qr.version,
                qr.size,
                qr.size,
                qr.ecc.short_code()
            ),
            RenderedCode::Linear(bc) => match bc.kind {
                LinearKind::Code128B => format!("Code 128B · {} mod · Chk {}", bc.modules.len(), bc.checksum),
                LinearKind::Ean13 => format!("EAN-13 · 95 mod · {}", bc.human_text),
            },
            RenderedCode::Error(_) => format!("{} · Input Error", self.state.mode.label()),
        }
    }

    pub fn ean13_preview_info(&self) -> String {
        let digits: Vec<u8> = self
            .state
            .ean_digits
            .bytes()
            .filter(|b| b.is_ascii_digit())
            .map(|b| b - b'0')
            .collect();
        let mut d12 = [0u8; 12];
        let n = digits.len().min(12);
        d12[..n].copy_from_slice(&digits[..n]);
        let chk = ean13_check_digit(&d12);
        let mut full = String::with_capacity(13);
        for &d in &d12 {
            full.push((b'0' + d) as char);
        }
        full.push((b'0' + chk) as char);
        format!("Mod-10 Check: {chk} -> {full}")
    }

    pub fn set_mode(&mut self, mode: CodeMode) {
        if self.state.mode == mode {
            return;
        }
        self.push_undo();
        self.state.mode = mode;
        if mode == CodeMode::Ean13 && self.state.template != PayloadTemplate::Ean13Product {
            // Switch smoothly to EAN-13 Product template if current payload has no numeric digits
            let has_digit = self.payload.bytes().any(|b| b.is_ascii_digit());
            if !has_digit {
                self.state.template = PayloadTemplate::Ean13Product;
                self.state.caption = self.state.ean_product.clone();
            }
        }
        self.rebuild();
        self.status = format!("Mode: {} ({})", mode.label(), mode.iso_name());
    }

    pub fn set_template(&mut self, tpl: PayloadTemplate) {
        if self.state.template == tpl {
            return;
        }
        self.push_undo();
        self.state.template = tpl;
        match tpl {
            PayloadTemplate::Ean13Product => {
                self.state.mode = CodeMode::Ean13;
                self.state.caption = self.state.ean_product.clone();
            }
            PayloadTemplate::Url => {
                if self.state.mode == CodeMode::Ean13 {
                    self.state.mode = CodeMode::QrCode;
                }
                self.state.caption = self.state.url_value.clone();
            }
            PayloadTemplate::Wifi => {
                if self.state.mode == CodeMode::Ean13 {
                    self.state.mode = CodeMode::QrCode;
                }
                self.state.caption = format!("Wi-Fi: {}", self.state.wifi_ssid);
            }
            PayloadTemplate::VCard => {
                if self.state.mode == CodeMode::Ean13 {
                    self.state.mode = CodeMode::QrCode;
                }
                self.state.caption = self.state.vcard_name.clone();
            }
            PayloadTemplate::EmailText => {
                if self.state.mode == CodeMode::Ean13 {
                    self.state.mode = CodeMode::QrCode;
                }
                self.state.caption = if self.state.plain_text_mode {
                    String::from("Text Note")
                } else {
                    self.state.email_to.clone()
                };
            }
        }
        self.focus = FocusField::Slot(0);
        self.rebuild();
        self.status = format!("Template: {}", tpl.label());
    }

    pub fn set_ecc(&mut self, ecc: QrEcc) {
        if self.state.ecc == ecc {
            return;
        }
        self.push_undo();
        self.state.ecc = ecc;
        self.rebuild();
        self.status = format!("QR Error Correction: {}", ecc.pill_label());
    }

    pub fn set_theme(&mut self, theme: ColorTheme) {
        if self.state.theme == theme {
            return;
        }
        self.push_undo();
        self.state.theme = theme;
        self.status = format!("Theme: {} ({})", theme.name(), self.contrast_badge());
    }

    pub fn set_module_style(&mut self, style: ModuleStyle) {
        if self.state.module_style == style {
            return;
        }
        self.push_undo();
        self.state.module_style = style;
        self.status = format!("Module Style: {}", style.label());
    }

    pub fn set_quiet_modules(&mut self, q: u8) {
        let norm = if q <= 2 { 2 } else { 4 };
        if self.state.quiet_modules == norm {
            return;
        }
        self.push_undo();
        self.state.quiet_modules = norm;
        self.status = format!("Quiet Zone: {} modules", norm);
    }

    pub fn toggle_caption(&mut self) {
        self.push_undo();
        self.state.show_caption = !self.state.show_caption;
        self.status = if self.state.show_caption {
            String::from("Caption Label: ON")
        } else {
            String::from("Caption Label: OFF")
        };
    }

    pub fn set_wifi_security(&mut self, sec: WifiSecurity) {
        if self.state.wifi_security == sec {
            return;
        }
        self.push_undo();
        self.state.wifi_security = sec;
        self.rebuild();
        self.status = format!("Wi-Fi Security: {}", sec.label());
    }

    pub fn toggle_wifi_hidden(&mut self) {
        self.push_undo();
        self.state.wifi_hidden = !self.state.wifi_hidden;
        self.rebuild();
        self.status = format!(
            "Wi-Fi Hidden SSID: {}",
            if self.state.wifi_hidden { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_plain_text(&mut self) {
        self.push_undo();
        self.state.plain_text_mode = !self.state.plain_text_mode;
        self.rebuild();
        self.status = if self.state.plain_text_mode {
            String::from("Email / Text: Plain Text Mode")
        } else {
            String::from("Email / Text: mailto: Link Mode")
        };
    }

    pub fn apply_url_preset(&mut self, idx: usize) {
        self.push_undo();
        match idx {
            0 => {
                self.state.mode = CodeMode::QrCode;
                self.state.template = PayloadTemplate::Url;
                self.state.url_value = String::from("https://store.freemodos.com");
                self.state.url_ref.clear();
                self.state.caption = String::from("https://store.freemodos.com");
                self.status = String::from("Preset: FreeModOS App Store URL");
            }
            1 => {
                self.state.mode = CodeMode::QrCode;
                self.state.template = PayloadTemplate::Url;
                self.state.url_value = String::from("https://freemodos.com");
                self.state.url_ref.clear();
                self.state.caption = String::from("https://freemodos.com");
                self.status = String::from("Preset: Short URL (QR Version 2 · 25x25)");
            }
            2 => {
                self.state.mode = CodeMode::QrCode;
                self.state.template = PayloadTemplate::Url;
                self.state.url_value = String::from("https://docs.freemodos.com");
                self.state.url_ref.clear();
                self.state.caption = String::from("FreeModOS Docs");
                self.status = String::from("Preset: FreeModOS Docs URL");
            }
            3 => {
                self.state.mode = CodeMode::Code128;
                self.state.template = PayloadTemplate::Url;
                self.state.url_value = String::from("FMOS-2026-PRO");
                self.state.url_ref.clear();
                self.state.caption = String::from("Asset Tag FMOS-2026-PRO");
                self.status = String::from("Preset: Code 128B Asset Tag");
            }
            _ => {
                self.state.mode = CodeMode::Ean13;
                self.state.template = PayloadTemplate::Ean13Product;
                self.state.ean_digits = String::from("880123456789");
                self.state.ean_product = String::from("FreeModOS Studio Kit");
                self.state.caption = String::from("FreeModOS Studio Kit");
                self.status = String::from("Preset: EAN-13 Product Barcode");
            }
        }
        self.rebuild();
    }

    pub fn apply_ean_preset(&mut self, idx: usize) {
        self.push_undo();
        self.state.mode = CodeMode::Ean13;
        self.state.template = PayloadTemplate::Ean13Product;
        if idx == 0 {
            self.state.ean_digits = String::from("880123456789");
            self.state.ean_product = String::from("FreeModOS Studio Kit");
            self.state.caption = String::from("FreeModOS Studio Kit");
            self.status = String::from("Preset: Korea 880 GTIN-13");
        } else {
            self.state.ean_digits = String::from("978020137962");
            self.state.ean_product = String::from("FreeModOS Kernel Guide");
            self.state.caption = String::from("ISBN 978-0-201-37962-4");
            self.status = String::from("Preset: ISBN-13 (9780201379624)");
        }
        self.rebuild();
    }

    pub fn clear_active_template_fields(&mut self) {
        self.push_undo();
        match self.state.template {
            PayloadTemplate::Url => {
                self.state.url_value.clear();
                self.state.url_ref.clear();
            }
            PayloadTemplate::Wifi => {
                self.state.wifi_ssid.clear();
                self.state.wifi_password.clear();
            }
            PayloadTemplate::VCard => {
                self.state.vcard_name.clear();
                self.state.vcard_org.clear();
                self.state.vcard_phone.clear();
                self.state.vcard_email.clear();
            }
            PayloadTemplate::EmailText => {
                self.state.email_to.clear();
                self.state.email_subject.clear();
                self.state.email_body.clear();
            }
            PayloadTemplate::Ean13Product => {
                self.state.ean_digits.clear();
                self.state.ean_product.clear();
            }
        }
        self.rebuild();
        self.status = format!("Cleared {} fields", self.state.template.label());
    }

    pub fn load_template_sample(&mut self) {
        self.push_undo();
        let def = ProjectSnapshot::default_showcase();
        match self.state.template {
            PayloadTemplate::Url => {
                self.state.url_value = def.url_value;
                self.state.url_ref = def.url_ref;
                self.state.caption = def.caption;
            }
            PayloadTemplate::Wifi => {
                self.state.wifi_ssid = def.wifi_ssid;
                self.state.wifi_password = def.wifi_password;
                self.state.wifi_security = def.wifi_security;
                self.state.wifi_hidden = def.wifi_hidden;
                self.state.caption = format!("Wi-Fi: {}", self.state.wifi_ssid);
            }
            PayloadTemplate::VCard => {
                self.state.vcard_name = def.vcard_name;
                self.state.vcard_org = def.vcard_org;
                self.state.vcard_phone = def.vcard_phone;
                self.state.vcard_email = def.vcard_email;
                self.state.caption = self.state.vcard_name.clone();
            }
            PayloadTemplate::EmailText => {
                self.state.email_to = def.email_to;
                self.state.email_subject = def.email_subject;
                self.state.email_body = def.email_body;
                self.state.plain_text_mode = def.plain_text_mode;
                self.state.caption = self.state.email_to.clone();
            }
            PayloadTemplate::Ean13Product => {
                self.state.ean_digits = def.ean_digits;
                self.state.ean_product = def.ean_product;
                self.state.caption = self.state.ean_product.clone();
            }
        }
        self.rebuild();
        self.status = format!("Loaded sample for {}", self.state.template.label());
    }

    pub fn reset_showcase(&mut self) {
        self.push_undo();
        self.state = ProjectSnapshot::default_showcase();
        self.focus = FocusField::Slot(0);
        self.rebuild();
        self.status = String::from("Reset to FreeModOS Store QR showcase");
    }

    /// Return `(label, current_value)` for active template's editable textbox slot (`0..=3`), if slot is a textbox.
    pub fn slot_info(&self, slot: usize) -> Option<(&'static str, &str)> {
        match (self.state.template, slot) {
            (PayloadTemplate::Url, 0) => Some(("Target URL / Code Text", &self.state.url_value)),
            (PayloadTemplate::Url, 1) => Some(("Ref / Campaign Tag (opt)", &self.state.url_ref)),
            (PayloadTemplate::Wifi, 0) => Some(("Network SSID", &self.state.wifi_ssid)),
            (PayloadTemplate::Wifi, 1) => Some(("Wi-Fi Passphrase", &self.state.wifi_password)),
            (PayloadTemplate::VCard, 0) => Some(("Full Name", &self.state.vcard_name)),
            (PayloadTemplate::VCard, 1) => Some(("Organization", &self.state.vcard_org)),
            (PayloadTemplate::VCard, 2) => Some(("Phone Number", &self.state.vcard_phone)),
            (PayloadTemplate::VCard, 3) => Some(("Email Address", &self.state.vcard_email)),
            (PayloadTemplate::EmailText, 0) => Some(("Recipient Email", &self.state.email_to)),
            (PayloadTemplate::EmailText, 1) => Some(("Email Subject", &self.state.email_subject)),
            (PayloadTemplate::EmailText, 2) => Some(("Message / Plain Text", &self.state.email_body)),
            (PayloadTemplate::Ean13Product, 0) => Some(("12-Digit GTIN Base", &self.state.ean_digits)),
            (PayloadTemplate::Ean13Product, 1) => Some(("Product Label", &self.state.ean_product)),
            _ => None,
        }
    }

    pub fn slot_count(&self) -> usize {
        match self.state.template {
            PayloadTemplate::Url => 2,
            PayloadTemplate::Wifi => 2,
            PayloadTemplate::VCard => 4,
            PayloadTemplate::EmailText => 3,
            PayloadTemplate::Ean13Product => 2,
        }
    }

    fn slot_mut(&mut self, slot: usize) -> Option<&mut String> {
        match (self.state.template, slot) {
            (PayloadTemplate::Url, 0) => Some(&mut self.state.url_value),
            (PayloadTemplate::Url, 1) => Some(&mut self.state.url_ref),
            (PayloadTemplate::Wifi, 0) => Some(&mut self.state.wifi_ssid),
            (PayloadTemplate::Wifi, 1) => Some(&mut self.state.wifi_password),
            (PayloadTemplate::VCard, 0) => Some(&mut self.state.vcard_name),
            (PayloadTemplate::VCard, 1) => Some(&mut self.state.vcard_org),
            (PayloadTemplate::VCard, 2) => Some(&mut self.state.vcard_phone),
            (PayloadTemplate::VCard, 3) => Some(&mut self.state.vcard_email),
            (PayloadTemplate::EmailText, 0) => Some(&mut self.state.email_to),
            (PayloadTemplate::EmailText, 1) => Some(&mut self.state.email_subject),
            (PayloadTemplate::EmailText, 2) => Some(&mut self.state.email_body),
            (PayloadTemplate::Ean13Product, 0) => Some(&mut self.state.ean_digits),
            (PayloadTemplate::Ean13Product, 1) => Some(&mut self.state.ean_product),
            _ => None,
        }
    }

    pub fn set_slot_value(&mut self, slot: usize, val: &str) -> bool {
        if self.slot_info(slot).is_none() {
            return false;
        }
        self.push_undo();
        let max_len = if self.state.template == PayloadTemplate::Ean13Product && slot == 0 {
            13
        } else {
            160
        };
        let cleaned = sanitize_field(val, max_len);
        if let Some(target) = self.slot_mut(slot) {
            *target = cleaned;
        }
        if self.state.template == PayloadTemplate::Ean13Product && slot == 1 {
            self.state.caption = self.state.ean_product.clone();
        }
        self.rebuild();
        self.status = format!("Updated field ({})", self.spec_badge());
        true
    }

    pub fn set_caption_value(&mut self, val: &str) {
        self.push_undo();
        self.state.caption = sanitize_field(val, 64);
        self.status = String::from("Updated caption label");
    }

    pub fn set_project_path(&mut self, val: &str) {
        let cleaned = sanitize_field(val, 80);
        if !cleaned.is_empty() {
            self.project_path = cleaned;
            self.status = format!("Project path: {}", self.project_path);
        }
    }

    /// Handle single-character typing into the currently focused field.
    pub fn type_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusField::None => false,
            FocusField::Slot(slot) => {
                let is_ean = self.state.template == PayloadTemplate::Ean13Product && slot == 0;
                if is_ean && !ch.is_ascii_digit() {
                    return false;
                }
                let max_len = if is_ean { 13 } else { 160 };
                let Some(field) = self.slot_mut(slot) else {
                    return false;
                };
                if field.len() + ch.len_utf8() > max_len {
                    return false;
                }
                field.push(ch);
                if self.state.template == PayloadTemplate::Ean13Product && slot == 1 {
                    self.state.caption = self.state.ean_product.clone();
                }
                self.dirty = true;
                self.rebuild();
                true
            }
            FocusField::Caption => {
                if self.state.caption.len() + ch.len_utf8() <= 64 {
                    self.state.caption.push(ch);
                    self.dirty = true;
                    true
                } else {
                    false
                }
            }
            FocusField::ProjectPath => {
                if self.project_path.len() + ch.len_utf8() <= 80 {
                    self.project_path.push(ch);
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn backspace_focused(&mut self) -> bool {
        match self.focus {
            FocusField::None => false,
            FocusField::Slot(slot) => {
                let Some(field) = self.slot_mut(slot) else {
                    return false;
                };
                if field.pop().is_some() {
                    if self.state.template == PayloadTemplate::Ean13Product && slot == 1 {
                        self.state.caption = self.state.ean_product.clone();
                    }
                    self.dirty = true;
                    self.rebuild();
                    true
                } else {
                    false
                }
            }
            FocusField::Caption => {
                if self.state.caption.pop().is_some() {
                    self.dirty = true;
                    true
                } else {
                    false
                }
            }
            FocusField::ProjectPath => self.project_path.pop().is_some(),
        }
    }

    pub fn cycle_focus(&mut self) {
        let sc = self.slot_count();
        self.focus = match self.focus {
            FocusField::None => FocusField::Slot(0),
            FocusField::Slot(i) if i + 1 < sc => FocusField::Slot(i + 1),
            FocusField::Slot(_) => FocusField::Caption,
            FocusField::Caption => FocusField::ProjectPath,
            FocusField::ProjectPath => FocusField::Slot(0),
        };
    }

    // ========================================================================
    // Filesystem Save / Load / Export (`FsBackend`)
    // ========================================================================

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let json = serialize_project_json(&self.state);
        let bytes = json.as_bytes();
        if let Err(e) = fs.write_file(&self.project_path, bytes) {
            self.sem_log
                .log_error(ts, 16, "project.save", &self.project_path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!("Saved {} ({} B)", self.project_path, bytes.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.save",
            &self.project_path,
            &format!("{}B {}", bytes.len(), self.state.mode.id_str()),
        );
        Ok(bytes.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let ts = now_ms();
        let raw = match fs.read_file(&self.project_path, 64 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 17, "project.load", &self.project_path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                self.sem_log.log_error(
                    ts,
                    17,
                    "project.load",
                    &self.project_path,
                    "invalid utf-8",
                );
                return Err(String::from("Invalid UTF-8 in .qr.json"));
            }
        };
        let snap = match deserialize_project_json(text) {
            Ok(s) => s,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 17, "project.load", &self.project_path, e);
                return Err(String::from(e));
            }
        };
        self.push_undo();
        self.state = snap;
        self.dirty = false;
        self.rebuild();
        self.status = format!("Loaded {} ({})", self.project_path, self.spec_badge());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.load",
            &self.project_path,
            &format!("{}B {}", raw.len(), self.state.mode.id_str()),
        );
        Ok(())
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let svg = match export_svg(&self.rendered, &self.state) {
            Ok(s) => s,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 19, "export.svg", DEFAULT_SVG_PATH, e);
                return Err(String::from(e));
            }
        };
        if let Err(e) = fs.write_file(DEFAULT_SVG_PATH, svg.as_bytes()) {
            self.sem_log
                .log_error(ts, 19, "export.svg", DEFAULT_SVG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", DEFAULT_SVG_PATH, svg.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.svg",
            DEFAULT_SVG_PATH,
            &format!("{}B {}", svg.len(), self.state.mode.id_str()),
        );
        Ok(svg.len())
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let png = match export_png_bytes(&self.rendered, &self.state) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 20, "export.png", DEFAULT_PNG_PATH, e);
                return Err(String::from(e));
            }
        };
        if let Err(e) = fs.write_file(DEFAULT_PNG_PATH, &png) {
            self.sem_log
                .log_error(ts, 20, "export.png", DEFAULT_PNG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", DEFAULT_PNG_PATH, png.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.png",
            DEFAULT_PNG_PATH,
            &format!("{}B {}", png.len(), self.state.mode.id_str()),
        );
        Ok(png.len())
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let pdf = match export_a4_label_pdf(&self.rendered, &self.state, &self.payload) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 21, "export.pdf", DEFAULT_PDF_PATH, e);
                return Err(String::from(e));
            }
        };
        if let Err(e) = fs.write_file(DEFAULT_PDF_PATH, &pdf) {
            self.sem_log
                .log_error(ts, 21, "export.pdf", DEFAULT_PDF_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported A4 2x4 {} ({} B)", DEFAULT_PDF_PATH, pdf.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.pdf",
            DEFAULT_PDF_PATH,
            &format!("{}B {}", pdf.len(), self.state.mode.id_str()),
        );
        Ok(pdf.len())
    }
}

fn sanitize_field(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let c = match ch {
            '\n' | '\r' | '\t' => ' ',
            x if (x as u32) < 0x20 || (x as u32) == 0x7F => continue,
            x => x,
        };
        if out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    out
}
