//! QRStudio — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! stack safety, zero text overflow via `uitk::fonts::text_width`, dark-glass studio UI,
//! live scannable QR / Code 128B / EAN-13 stage, WCAG contrast badge, and full Semantic UI.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    clipboard, desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL,
    POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_ESCAPE, VK_RETURN, VK_TAB,
    WS_VISIBLE,
};

use crate::barcode::{LinearBarcode, LinearKind};
use crate::engine::{now_ms, QrDocument, RenderedCode};
use crate::export::format_ean13_human;
use crate::layout::{
    self, UiTarget, CENTER_STAGE_RECT, CONTRAST_BADGE_RECT, LEFT_PANEL_RECT, PAYLOAD_PREVIEW_RECT,
    PREVIEW_CARD_RECT, RIGHT_PANEL_RECT, SPEC_BADGE_RECT, STATUS_RECT, TOOLBAR_RECT,
    VERIFY_BAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    CodeMode, ColorTheme, FocusField, ModuleStyle, PayloadTemplate, WifiSecurity,
};
use crate::qr::{QrEcc, QrMatrix};
use crate::semantic::{self, SemanticEffect};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Truncate UTF-8 text cleanly with `"..."` so `fonts::text_width` NEVER exceeds `max_w`.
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
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if fonts::text_width(weight, px, &candidate) + ell_w > max_w {
            break;
        }
        out.push(ch);
    }
    out.push_str(ell);
    out
}

/// Keep the visible tail of an active text input so typing at the end stays visible.
fn fit_input_text(weight: Weight, px: u16, text: &str, max_w: i32, focused: bool) -> String {
    if !focused {
        return fit_text(weight, px, text, max_w);
    }
    let with_caret = format!("{text}|");
    if fonts::text_width(weight, px, &with_caret) <= max_w {
        return with_caret;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;
    while start < chars.len() {
        let mut s = String::from("...");
        for &ch in &chars[start..] {
            s.push(ch);
        }
        s.push('|');
        if fonts::text_width(weight, px, &s) <= max_w {
            return s;
        }
        start += 1;
    }
    String::from("|")
}

/// Wrap text into at most `max_lines` lines, honoring `\n` and measuring via `text_width`.
fn wrap_lines(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_lines == 0 || max_w <= 8 {
        return lines;
    }
    for raw_line in text.split('\n') {
        if lines.len() >= max_lines {
            break;
        }
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for ch in raw_line.chars() {
            let mut next = cur.clone();
            next.push(ch);
            if fonts::text_width(weight, px, &next) > max_w && !cur.is_empty() {
                if lines.len() + 1 == max_lines {
                    let ell = fit_text(weight, px, &format!("{cur}{ch}"), max_w);
                    lines.push(ell);
                    return lines;
                }
                lines.push(cur);
                cur = String::new();
                cur.push(ch);
            } else {
                cur.push(ch);
            }
        }
        if !cur.is_empty() && lines.len() < max_lines {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(String::from("(empty payload)"));
    }
    lines
}

pub struct App {
    doc: QrDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: QrDocument::new(),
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
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "qrstudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn copy_payload_to_clipboard(&mut self) {
        let _ = clipboard::fs_set_text(&self.doc.payload);
        self.doc.status = format!("Copied payload to clipboard ({} B)", self.doc.payload.len());
        self.doc.sem_log.log_human(
            now_ms(),
            semantic::NID_TB_COPY,
            "copy",
            "Payload",
            &format!("{}B", self.doc.payload.len()),
        );
    }

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::Mode(i) => {
                let mode = CodeMode::ALL[i.min(2)];
                self.doc.set_mode(mode);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_MODE_BASE + i.min(2) as u32,
                    "mode",
                    mode.label(),
                    mode.id_str(),
                );
            }
            UiTarget::Undo => {
                let ok = self.doc.undo();
                self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "undo", "Document", if ok { "ok" } else { "empty" });
            }
            UiTarget::Redo => {
                let ok = self.doc.redo();
                self.doc.sem_log.log_human(ts, semantic::NID_REDO, "redo", "Document", if ok { "ok" } else { "empty" });
            }
            UiTarget::Save => {
                self.doc.sem_log.log_human(ts, semantic::NID_SAVE, "save", "Project", &self.doc.project_path.clone());
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::Load => {
                self.doc.sem_log.log_human(ts, semantic::NID_LOAD, "load", "Project", &self.doc.project_path.clone());
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::Reset => {
                self.doc.reset_showcase();
                self.doc.sem_log.log_human(ts, semantic::NID_RESET, "reset", "Showcase", "ok");
            }
            UiTarget::ExportSvg | UiTarget::PanelSvg => {
                self.doc.sem_log.log_human(ts, semantic::NID_TB_SVG, "export", "SVG", "/home/qrcode.svg");
                if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                    self.doc.status = format!("SVG export failed: {e}");
                }
            }
            UiTarget::ExportPng | UiTarget::PanelPng => {
                self.doc.sem_log.log_human(ts, semantic::NID_TB_PNG, "export", "PNG", "/home/qrcode.png");
                if let Err(e) = self.doc.export_png_to_fs(&mut self.fs) {
                    self.doc.status = format!("PNG export failed: {e}");
                }
            }
            UiTarget::ExportPdf | UiTarget::PanelPdf => {
                self.doc.sem_log.log_human(ts, semantic::NID_TB_PDF, "export", "PDF", "/home/qr_labels.pdf");
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::CopyPayload => self.copy_payload_to_clipboard(),
            UiTarget::Template(i) => {
                let tpl = PayloadTemplate::ALL[i.min(4)];
                self.doc.set_template(tpl);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TEMPLATE_BASE + i.min(4) as u32,
                    "template",
                    tpl.label(),
                    tpl.id_str(),
                );
            }
            UiTarget::SlotInput(s) => {
                self.doc.focus = FocusField::Slot(s);
                let nid = semantic::NID_SLOT_BASE + s as u32;
                if self.doc.is_slot_secret(s) {
                    self.doc.sem_log.log_secret(ts, LogActor::Human, nid, "focus", "Wi-Fi Passphrase");
                } else {
                    self.doc.sem_log.log_human(ts, nid, "focus", "Field", &format!("slot={s}"));
                }
            }
            UiTarget::UrlPreset(i) => {
                self.doc.apply_url_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_URL_PRESET_BASE + i as u32, "preset", "URL Preset", &format!("idx={i}"));
            }
            UiTarget::WifiSec(i) => {
                let sec = WifiSecurity::ALL[i.min(2)];
                self.doc.set_wifi_security(sec);
                self.doc.sem_log.log_human(ts, semantic::NID_WIFI_SEC_BASE + i.min(2) as u32, "wifi.sec", "Wi-Fi Security", sec.label());
            }
            UiTarget::WifiHidden => {
                self.doc.toggle_wifi_hidden();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_WIFI_HIDDEN,
                    "toggle",
                    "Hidden Wi-Fi",
                    if self.doc.state.wifi_hidden { "on" } else { "off" },
                );
            }
            UiTarget::PlainTextToggle => {
                self.doc.toggle_plain_text();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_PLAIN_TEXT,
                    "toggle",
                    "Plain Text",
                    if self.doc.state.plain_text_mode { "on" } else { "off" },
                );
            }
            UiTarget::EanPreset(i) => {
                self.doc.apply_ean_preset(i);
                self.doc.sem_log.log_human(ts, semantic::NID_EAN_PRESET_BASE + i as u32, "preset", "EAN Preset", &format!("idx={i}"));
            }
            UiTarget::ClearFields => {
                self.doc.clear_active_template_fields();
                self.doc.sem_log.log_human(ts, semantic::NID_CLEAR_FIELDS, "clear", "Fields", self.doc.state.template.id_str());
            }
            UiTarget::LoadSample => {
                self.doc.load_template_sample();
                self.doc.sem_log.log_human(ts, semantic::NID_LOAD_SAMPLE, "sample", "Template", self.doc.state.template.id_str());
            }
            UiTarget::VerifyIso => {
                let ok = self.doc.run_live_verify();
                self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_ISO, "verify", "ISO", if ok { "pass" } else { "fail" });
            }
            UiTarget::Ecc(i) => {
                let ecc = QrEcc::from_index(i);
                self.doc.set_ecc(ecc);
                self.doc.sem_log.log_human(ts, semantic::NID_ECC_BASE + i as u32, "ecc", "QR ECC", ecc.short_code());
            }
            UiTarget::Theme(i) => {
                let th = ColorTheme::ALL[i.min(4)];
                self.doc.set_theme(th);
                self.doc.sem_log.log_human(ts, semantic::NID_THEME_BASE + i.min(4) as u32, "theme", th.name(), th.id_str());
            }
            UiTarget::ModuleStyle(i) => {
                let style = if i == 0 { ModuleStyle::Square } else { ModuleStyle::Rounded };
                self.doc.set_module_style(style);
                let nid = if i == 0 { semantic::NID_STYLE_SQUARE } else { semantic::NID_STYLE_ROUNDED };
                self.doc.sem_log.log_human(ts, nid, "style", "Module Style", style.id_str());
            }
            UiTarget::QuietZone(i) => {
                let q = if i == 0 { 2 } else { 4 };
                self.doc.set_quiet_modules(q);
                let nid = if i == 0 { semantic::NID_QUIET_2 } else { semantic::NID_QUIET_4 };
                self.doc.sem_log.log_human(ts, nid, "quiet", "Quiet Zone", &format!("{q}"));
            }
            UiTarget::CaptionInput => {
                self.doc.focus = FocusField::Caption;
                self.doc.sem_log.log_human(ts, semantic::NID_CAPTION_INPUT, "focus", "Caption", "ok");
            }
            UiTarget::CaptionToggle => {
                self.doc.toggle_caption();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_CAPTION_TOGGLE,
                    "toggle",
                    "Caption",
                    if self.doc.state.show_caption { "on" } else { "off" },
                );
            }
            UiTarget::ProjectPath => {
                self.doc.focus = FocusField::ProjectPath;
                self.doc.sem_log.log_human(ts, semantic::NID_PROJECT_PATH, "focus", "Project Path", "ok");
            }
            UiTarget::PreviewCard => {
                self.doc.focus = FocusField::None;
                let ok = self.doc.run_live_verify();
                self.doc.sem_log.log_human(ts, semantic::NID_PREVIEW_STAGE, "verify", "Canvas", if ok { "pass" } else { "fail" });
            }
        }
    }

    fn log_focused_edit(&mut self, verb: &str) {
        let ts = now_ms();
        match self.doc.focus {
            FocusField::Slot(s) => {
                let nid = semantic::NID_SLOT_BASE + s as u32;
                if self.doc.is_slot_secret(s) {
                    self.doc.sem_log.log_secret(ts, LogActor::Human, nid, verb, "Wi-Fi Passphrase");
                } else {
                    self.doc.sem_log.log_human(ts, nid, verb, "Field", &format!("slot={s}"));
                }
            }
            FocusField::Caption => {
                self.doc.sem_log.log_human(ts, semantic::NID_CAPTION_INPUT, verb, "Caption", "ok");
            }
            FocusField::ProjectPath => {
                self.doc.sem_log.log_human(ts, semantic::NID_PROJECT_PATH, verb, "Project Path", "ok");
            }
            FocusField::None => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b's' => {
                        self.doc.sem_log.log_human(ts, semantic::NID_SAVE, "shortcut", "Ctrl+S", "save");
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        self.doc.sem_log.log_human(ts, semantic::NID_TB_SVG, "shortcut", "Ctrl+E", "export_svg");
                        if let Err(e) = self.doc.export_svg_to_fs(&mut self.fs) {
                            self.doc.status = format!("SVG export failed: {e}");
                        }
                        return true;
                    }
                    b'p' => {
                        self.doc.sem_log.log_human(ts, semantic::NID_TB_PDF, "shortcut", "Ctrl+P", "export_pdf");
                        if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                        return true;
                    }
                    b'c' => {
                        self.copy_payload_to_clipboard();
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_TAB => {
                self.doc.cycle_focus();
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "focus.next", "Tab", "ok");
                return true;
            }
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_PREVIEW_STAGE, "focus", "Canvas", "esc");
                return true;
            }
            VK_RETURN => {
                if self.doc.focus == FocusField::ProjectPath {
                    self.doc.sem_log.log_human(ts, semantic::NID_SAVE, "key.enter", "Project Path", "save");
                    if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                        self.doc.status = format!("Save failed: {e}");
                    }
                } else {
                    let ok = self.doc.run_live_verify();
                    self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_ISO, "verify", "Enter", if ok { "pass" } else { "fail" });
                }
                return true;
            }
            VK_BACK => {
                if self.doc.focus != FocusField::None {
                    if self.doc.backspace_focused() {
                        self.log_focused_edit("backspace");
                        return true;
                    }
                }
                return false;
            }
            _ => {}
        }

        if self.doc.focus != FocusField::None {
            let ch = uitk::key_char(vk, mods, input).or_else(|| {
                vk_to_ascii(vk, mods).and_then(|b| {
                    if (0x20..=0x7E).contains(&b) {
                        Some(b as char)
                    } else {
                        None
                    }
                })
            });
            if let Some(ch) = ch {
                if self.doc.type_char(ch) {
                    self.log_focused_edit("type");
                    return true;
                }
            }
            return false;
        }

        // Unfocused quick shortcuts
        if let Some(b) = vk_to_ascii(vk, 0) {
            match b {
                b'1' => {
                    self.doc.set_mode(CodeMode::QrCode);
                    self.doc.sem_log.log_human(ts, semantic::NID_MODE_BASE, "shortcut", "Key 1", "qr");
                    return true;
                }
                b'2' => {
                    self.doc.set_mode(CodeMode::Code128);
                    self.doc.sem_log.log_human(ts, semantic::NID_MODE_BASE + 1, "shortcut", "Key 2", "code128");
                    return true;
                }
                b'3' => {
                    self.doc.set_mode(CodeMode::Ean13);
                    self.doc.sem_log.log_human(ts, semantic::NID_MODE_BASE + 2, "shortcut", "Key 3", "ean13");
                    return true;
                }
                b'v' | b'V' => {
                    let ok = self.doc.run_live_verify();
                    self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_ISO, "shortcut", "Key V", if ok { "pass" } else { "fail" });
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.state.template) {
            Some(UiTarget::SlotInput(_) | UiTarget::CaptionInput | UiTarget::ProjectPath) => {
                CURSOR_IBEAM
            }
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "QRStudio - Standards QR & Barcode Generator Studio *"
        } else {
            "QRStudio - Standards QR & Barcode Generator Studio"
        };
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            title,
            win.active,
            true,
            appearance,
        );

        // Main studio backdrop
        surf.fill_rect(Rect::new(0, 70, WIN_W, 554), c(p.inset));

        self.draw_toolbar(&mut surf, p);
        self.draw_left_panel(&mut surf, p);
        self.draw_center_stage(&mut surf, p);
        self.draw_right_panel(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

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

    fn draw_centered_text(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        weight: Weight,
        px: u16,
        text: &str,
        color: Color,
    ) {
        let fitted = fit_text(weight, px, text, (rect.width() - 8).max(4));
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, color, rect);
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
        let w = if active { Weight::Bold } else { Weight::Regular };
        self.draw_centered_text(surf, rect, w, 12, label, ink);
    }

    fn draw_accent_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        base_col: Color,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { theme::ACCENT } else { base_col };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, c(p.accent));
        self.draw_centered_text(surf, rect, Weight::Bold, 12, label, Color::rgb(255, 255, 255));
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        focused: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        let border = if focused {
            c(p.accent)
        } else if hovered {
            c(p.muted)
        } else {
            c(p.line)
        };
        surf.draw_rounded_outline(rect, 4, border);
        let inner_w = (rect.width() - 12).max(8);
        let shown = fit_input_text(Weight::Regular, 12, value, inner_w, focused);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 6,
            ty,
            &shown,
            c(p.text),
            rect,
        );
    }

    fn draw_checkbox_row(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        checked: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if hovered { c(p.raised) } else { c(p.inset) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, if checked { c(p.accent) } else { c(p.line) });

        let box_r = Rect::from_xywh(rect.left + 7, rect.top + (rect.height() - 14) / 2, 14, 14);
        surf.fill_rounded_rect(box_r, 3, if checked { c(p.accent) } else { c(p.surface) });
        surf.draw_rounded_outline(box_r, 3, if checked { c(p.accent) } else { c(p.muted) });
        if checked {
            let inner = Rect::from_xywh(box_r.left + 3, box_r.top + 3, 8, 8);
            surf.fill_rounded_rect(inner, 2, Color::rgb(255, 255, 255));
        }

        let ty = rect.top + (rect.height() - FONT_H) / 2;
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            rect.left + 28,
            ty,
            rect.width() - 34,
            label,
            c(p.text),
            rect,
        );
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        for (i, mode) in CodeMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::mode_rect(i),
                mode.label(),
                self.doc.state.mode == mode,
                true,
                self.hover == Some(UiTarget::Mode(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(270, 40, 1, 22), c(p.line));

        self.draw_pill(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            p,
        );
        self.draw_pill(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.doc.can_redo(),
            self.hover == Some(UiTarget::Redo),
            p,
        );
        self.draw_pill(
            surf,
            layout::save_rect(),
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::Save),
            p,
        );
        self.draw_pill(
            surf,
            layout::load_rect(),
            "Load",
            false,
            true,
            self.hover == Some(UiTarget::Load),
            p,
        );
        self.draw_pill(
            surf,
            layout::reset_rect(),
            "Reset",
            false,
            true,
            self.hover == Some(UiTarget::Reset),
            p,
        );

        surf.fill_rect(Rect::from_xywh(574, 40, 1, 22), c(p.line));

        self.draw_accent_pill(
            surf,
            layout::toolbar_svg_rect(),
            "SVG",
            Color::rgb(79, 70, 229),
            self.hover == Some(UiTarget::ExportSvg),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::toolbar_png_rect(),
            "PNG",
            Color::rgb(13, 148, 136),
            self.hover == Some(UiTarget::ExportPng),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::toolbar_pdf_rect(),
            "PDF A4",
            Color::rgb(190, 24, 93),
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
        self.draw_pill(
            surf,
            layout::toolbar_copy_rect(),
            "Copy",
            false,
            true,
            self.hover == Some(UiTarget::CopyPayload),
            p,
        );
    }

    fn draw_left_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(LEFT_PANEL_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(LEFT_PANEL_RECT, 8, c(p.line));

        // Templates Section
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            18,
            84,
            268,
            "PAYLOAD TEMPLATES",
            c(p.muted),
            LEFT_PANEL_RECT,
        );

        for (i, tpl) in PayloadTemplate::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::template_rect(i),
                tpl.short_label(),
                self.doc.state.template == tpl,
                true,
                self.hover == Some(UiTarget::Template(i)),
                p,
            );
        }

        surf.fill_rect(Rect::from_xywh(18, 168, 268, 1), c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            18,
            174,
            268,
            "PAYLOAD FIELDS",
            c(p.muted),
            LEFT_PANEL_RECT,
        );

        // Editable textboxes for active template
        let sc = self.doc.slot_count();
        for s in 0..sc {
            if let Some((lbl, val)) = self.doc.slot_info(s) {
                let r = layout::slot_input_rect(s);
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    11,
                    r.left,
                    r.top - 16,
                    r.width(),
                    lbl,
                    c(p.muted),
                    LEFT_PANEL_RECT,
                );
                self.draw_input_box(
                    surf,
                    r,
                    val,
                    self.doc.focus == FocusField::Slot(s),
                    self.hover == Some(UiTarget::SlotInput(s)),
                    p,
                );
            }
        }

        // Template-specific controls in lower slots
        match self.doc.state.template {
            PayloadTemplate::Url => {
                self.draw_text_fit(
                    surf,
                    Weight::Bold,
                    11,
                    18,
                    277,
                    268,
                    "QUICK SAMPLES",
                    c(p.muted),
                    LEFT_PANEL_RECT,
                );
                const NAMES: [&str; 5] = [
                    "App Store",
                    "Short V2",
                    "Docs URL",
                    "Code 128 Sample",
                    "EAN-13 Sample",
                ];
                for (i, name) in NAMES.iter().enumerate() {
                    self.draw_pill(
                        surf,
                        layout::url_preset_rect(i),
                        name,
                        false,
                        true,
                        self.hover == Some(UiTarget::UrlPreset(i)),
                        p,
                    );
                }
            }
            PayloadTemplate::Wifi => {
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    11,
                    18,
                    278,
                    268,
                    "Security Protocol",
                    c(p.muted),
                    LEFT_PANEL_RECT,
                );
                for (i, sec) in WifiSecurity::ALL.iter().copied().enumerate() {
                    self.draw_pill(
                        surf,
                        layout::wifi_sec_rect(i),
                        sec.label(),
                        self.doc.state.wifi_security == sec,
                        true,
                        self.hover == Some(UiTarget::WifiSec(i)),
                        p,
                    );
                }
                self.draw_checkbox_row(
                    surf,
                    layout::wifi_hidden_rect(),
                    "Hidden SSID Network",
                    self.doc.state.wifi_hidden,
                    self.hover == Some(UiTarget::WifiHidden),
                    p,
                );
            }
            PayloadTemplate::VCard => {}
            PayloadTemplate::EmailText => {
                self.draw_checkbox_row(
                    surf,
                    layout::plain_text_rect(),
                    "Plain Text Mode (omit mailto:)",
                    self.doc.state.plain_text_mode,
                    self.hover == Some(UiTarget::PlainTextToggle),
                    p,
                );
            }
            PayloadTemplate::Ean13Product => {
                let info_r = layout::ean_info_rect();
                surf.fill_rounded_rect(info_r, 4, c(p.raised));
                surf.draw_rounded_outline(info_r, 4, c(p.line));
                let info = self.doc.ean13_preview_info();
                self.draw_centered_text(surf, info_r, Weight::Bold, 12, &info, c(p.accent));
                self.draw_pill(
                    surf,
                    layout::ean_preset_rect(0),
                    "Korea 880 GTIN",
                    false,
                    true,
                    self.hover == Some(UiTarget::EanPreset(0)),
                    p,
                );
                self.draw_pill(
                    surf,
                    layout::ean_preset_rect(1),
                    "ISBN-13 978",
                    false,
                    true,
                    self.hover == Some(UiTarget::EanPreset(1)),
                    p,
                );
            }
        }

        // Live Raw Payload Preview Card
        surf.fill_rect(Rect::from_xywh(18, 382, 268, 1), c(p.line));
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            18,
            388,
            180,
            "LIVE PAYLOAD PREVIEW",
            c(p.muted),
            LEFT_PANEL_RECT,
        );
        let bytes_lbl = format!("{} B", self.doc.payload.len());
        let bw = fonts::text_width(Weight::Bold, 11, &bytes_lbl);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            286 - bw,
            388,
            &bytes_lbl,
            c(p.accent),
            LEFT_PANEL_RECT,
        );

        surf.fill_rounded_rect(PAYLOAD_PREVIEW_RECT, 5, c(p.inset));
        surf.draw_rounded_outline(PAYLOAD_PREVIEW_RECT, 5, c(p.line));
        let lines = wrap_lines(
            Weight::Regular,
            11,
            &self.doc.payload,
            PAYLOAD_PREVIEW_RECT.width() - 14,
            5,
        );
        for (li, line) in lines.iter().enumerate() {
            let ly = PAYLOAD_PREVIEW_RECT.top + 6 + (li as i32) * 17;
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                PAYLOAD_PREVIEW_RECT.left + 7,
                ly,
                line,
                c(p.text),
                PAYLOAD_PREVIEW_RECT,
            );
        }

        // Bottom Payload Action Buttons
        self.draw_pill(
            surf,
            layout::clear_fields_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::ClearFields),
            p,
        );
        self.draw_pill(
            surf,
            layout::load_sample_rect(),
            "Sample",
            false,
            true,
            self.hover == Some(UiTarget::LoadSample),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::verify_iso_rect(),
            "Verify",
            Color::rgb(5, 150, 105),
            self.hover == Some(UiTarget::VerifyIso),
            p,
        );
    }

    fn draw_center_stage(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(CENTER_STAGE_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(CENTER_STAGE_RECT, 8, c(p.line));

        // 1. Spec Badge (Top-left of stage)
        surf.fill_rounded_rect(SPEC_BADGE_RECT, 5, c(p.raised));
        surf.draw_rounded_outline(SPEC_BADGE_RECT, 5, c(p.line));
        let spec = self.doc.spec_badge();
        self.draw_centered_text(surf, SPEC_BADGE_RECT, Weight::Bold, 12, &spec, c(p.text));

        // 2. WCAG Contrast Check Badge (Top-right of stage)
        let r10 = self.doc.contrast_x10();
        let (badge_bg, badge_border) = if r10 >= 45 {
            (Color::rgb(6, 95, 70), Color::rgb(52, 211, 153))
        } else if r10 >= 30 {
            (Color::rgb(146, 64, 14), Color::rgb(251, 191, 36))
        } else {
            (Color::rgb(153, 27, 27), Color::rgb(248, 113, 113))
        };
        surf.fill_rounded_rect(CONTRAST_BADGE_RECT, 5, badge_bg);
        surf.draw_rounded_outline(CONTRAST_BADGE_RECT, 5, badge_border);
        let contrast = self.doc.contrast_badge();
        self.draw_centered_text(
            surf,
            CONTRAST_BADGE_RECT,
            Weight::Bold,
            12,
            &contrast,
            Color::rgb(255, 255, 255),
        );

        // 3. Preview Stage Frame
        surf.fill_rounded_rect(PREVIEW_CARD_RECT, 8, c(p.inset));
        surf.draw_rounded_outline(PREVIEW_CARD_RECT, 8, c(p.line));

        match &self.doc.rendered {
            RenderedCode::Qr(qr) => self.draw_qr_stage(surf, qr, p),
            RenderedCode::Linear(bc) => self.draw_linear_stage(surf, bc, p),
            RenderedCode::Error(err) => {
                let err_box = Rect::from_xywh(
                    PREVIEW_CARD_RECT.left + 20,
                    PREVIEW_CARD_RECT.top + 130,
                    PREVIEW_CARD_RECT.width() - 40,
                    76,
                );
                surf.fill_rounded_rect(err_box, 6, Color::rgb(69, 10, 10));
                surf.draw_rounded_outline(err_box, 6, Color::rgb(248, 113, 113));
                self.draw_centered_text(
                    surf,
                    Rect::from_xywh(err_box.left, err_box.top + 8, err_box.width(), 24),
                    Weight::Bold,
                    12,
                    "Encoding Notice",
                    Color::rgb(254, 202, 202),
                );
                self.draw_centered_text(
                    surf,
                    Rect::from_xywh(err_box.left, err_box.top + 36, err_box.width(), 28),
                    Weight::Regular,
                    11,
                    err,
                    Color::rgb(255, 255, 255),
                );
            }
        }

        // 4. Bottom 3 Telemetry Mini-Cards
        let (k1, v1, k2, v2, k3, v3) = match &self.doc.rendered {
            RenderedCode::Qr(qr) => (
                "MODULES",
                format!("{}x{} (V{})", qr.size, qr.size, qr.version),
                "CAPACITY",
                format!("{} / {} B", qr.data_bytes, qr.capacity_bytes),
                "MASK / QZ",
                format!("Mask {} · {}m", qr.mask, self.doc.state.quiet_modules),
            ),
            RenderedCode::Linear(bc) => match bc.kind {
                LinearKind::Code128B => (
                    "WIDTH",
                    format!("{} mod", bc.modules.len()),
                    "MOD-103",
                    format!("Check {}", bc.checksum),
                    "CHARS / QZ",
                    format!(
                        "{}ch · {}m",
                        bc.human_text.len(),
                        if self.doc.state.quiet_modules <= 2 { 7 } else { 10 }
                    ),
                ),
                LinearKind::Ean13 => (
                    "STRUCTURE",
                    String::from("95 modules"),
                    "MOD-10",
                    format!("Check {}", bc.checksum),
                    "GUARDS",
                    String::from("101 / 01010"),
                ),
            },
            RenderedCode::Error(_) => (
                "MODE",
                String::from(self.doc.state.mode.label()),
                "STATUS",
                String::from("Check Input"),
                "QUIET ZONE",
                format!("{} mod", self.doc.state.quiet_modules),
            ),
        };

        let cards = [(k1, v1), (k2, v2), (k3, v3)];
        for (i, (k, v)) in cards.iter().enumerate() {
            let r = layout::telemetry_card_rect(i);
            surf.fill_rounded_rect(r, 5, c(p.raised));
            surf.draw_rounded_outline(r, 5, c(p.line));
            self.draw_centered_text(
                surf,
                Rect::from_xywh(r.left, r.top + 3, r.width(), 14),
                Weight::Bold,
                10,
                k,
                c(p.muted),
            );
            self.draw_centered_text(
                surf,
                Rect::from_xywh(r.left, r.top + 19, r.width(), 18),
                Weight::Bold,
                12,
                v,
                c(p.text),
            );
        }

        // 5. ISO Verification Banner
        surf.fill_rounded_rect(VERIFY_BAR_RECT, 4, c(p.inset));
        surf.draw_rounded_outline(VERIFY_BAR_RECT, 4, c(p.line));
        self.draw_centered_text(
            surf,
            VERIFY_BAR_RECT,
            Weight::Regular,
            11,
            &self.doc.verify_badge,
            Color::rgb(52, 211, 153),
        );
    }

    fn draw_qr_stage(
        &self,
        surf: &mut SurfaceMut<'_>,
        qr: &QrMatrix,
        p: &gui_core::appearance::Palette,
    ) {
        let (fg_rgb, bg_rgb) = self.doc.state.theme.colors();
        let fg = c(fg_rgb);
        let bg = c(bg_rgb);
        let q = self.doc.state.quiet_modules.max(2) as i32;
        let total_mod = qr.size as i32 + q * 2;
        let show_cap = self.doc.state.show_caption && !self.doc.state.caption.trim().is_empty();
        let max_sq = if show_cap { 296 } else { 312 };
        let cell = (max_sq / total_mod).max(2);
        let qr_px = total_mod * cell;
        let cap_h = if show_cap { 26 } else { 0 };
        let card_w = (qr_px + 8).min(PREVIEW_CARD_RECT.width() - 8);
        let card_h = (qr_px + cap_h + 8).min(PREVIEW_CARD_RECT.height() - 8);

        let card_x = PREVIEW_CARD_RECT.left + (PREVIEW_CARD_RECT.width() - card_w) / 2;
        let card_y = PREVIEW_CARD_RECT.top + (PREVIEW_CARD_RECT.height() - card_h) / 2;
        let card = Rect::from_xywh(card_x, card_y, card_w, card_h);

        surf.fill_rounded_rect(card, 6, bg);
        surf.draw_rounded_outline(card, 6, c(p.line));

        let origin_x = card.left + (card.width() - qr_px) / 2 + q * cell;
        let origin_y = card.top + 4 + q * cell;
        let rounded = self.doc.state.module_style == ModuleStyle::Rounded;
        let rad = (cell / 3).max(1);

        for r in 0..qr.size {
            for col in 0..qr.size {
                if qr.get(r, col) {
                    let mr = Rect::from_xywh(
                        origin_x + (col as i32) * cell,
                        origin_y + (r as i32) * cell,
                        cell,
                        cell,
                    );
                    if rounded && !qr.is_finder_module(r, col) && cell >= 4 {
                        surf.fill_rounded_rect(mr, rad, fg);
                    } else {
                        surf.fill_rect(mr, fg);
                    }
                }
            }
        }

        if show_cap {
            let cap_rect = Rect::from_xywh(card.left + 6, card.top + qr_px + 5, card.width() - 12, 22);
            self.draw_centered_text(
                surf,
                cap_rect,
                Weight::Bold,
                12,
                self.doc.state.caption.trim(),
                fg,
            );
        }
    }

    fn draw_linear_stage(
        &self,
        surf: &mut SurfaceMut<'_>,
        bc: &LinearBarcode,
        p: &gui_core::appearance::Palette,
    ) {
        let (fg_rgb, bg_rgb) = self.doc.state.theme.colors();
        let fg = c(fg_rgb);
        let bg = c(bg_rgb);
        let show_cap = self.doc.state.show_caption && !self.doc.state.caption.trim().is_empty();

        let card_w = PREVIEW_CARD_RECT.width() - 16;
        let card_h = if show_cap { 216 } else { 190 };
        let card_x = PREVIEW_CARD_RECT.left + 8;
        let card_y = PREVIEW_CARD_RECT.top + (PREVIEW_CARD_RECT.height() - card_h) / 2;
        let card = Rect::from_xywh(card_x, card_y, card_w, card_h);

        surf.fill_rounded_rect(card, 6, bg);
        surf.draw_rounded_outline(card, 6, c(p.line));

        let q: usize = if self.doc.state.quiet_modules <= 2 { 7 } else { 10 };
        let total_mod = bc.modules.len() + q * 2;
        let usable_w = (card.width() - 16) as usize;
        let bar_top = card.top + 22;
        let bar_h = 112;
        let guard_extra = if bc.kind == LinearKind::Ean13 { 14 } else { 0 };

        if total_mod <= usable_w {
            let bar_w = (usable_w / total_mod).max(1) as i32;
            let drawn_w = (total_mod as i32) * bar_w;
            let x0 = card.left + (card.width() - drawn_w) / 2 + (q as i32) * bar_w;
            for (i, &dark) in bc.modules.iter().enumerate() {
                if dark {
                    let h = if bc.is_guard[i] { bar_h + guard_extra } else { bar_h };
                    surf.fill_rect(Rect::from_xywh(x0 + (i as i32) * bar_w, bar_top, bar_w, h), fg);
                }
            }
        } else {
            // Pure-integer proportional preview fit for very long Code 128 payloads
            let avail_px = usable_w as i32;
            let x0 = card.left + (card.width() - avail_px) / 2;
            let mlen = bc.modules.len() as i32;
            for px in 0..avail_px {
                let mi = ((px * mlen) / avail_px) as usize;
                if mi < bc.modules.len() && bc.modules[mi] {
                    surf.fill_rect(Rect::from_xywh(x0 + px, bar_top, 1, bar_h), fg);
                }
            }
            let note_r = Rect::from_xywh(card.left + 8, card.top + 4, card.width() - 16, 16);
            self.draw_centered_text(
                surf,
                note_r,
                Weight::Regular,
                10,
                "Scaled preview — export SVG/PNG for 1:1 modules",
                fg,
            );
        }

        let human = if bc.kind == LinearKind::Ean13 {
            format_ean13_human(&bc.human_text)
        } else {
            bc.human_text.clone()
        };
        let human_r = Rect::from_xywh(
            card.left + 8,
            bar_top + bar_h + guard_extra + 6,
            card.width() - 16,
            20,
        );
        self.draw_centered_text(surf, human_r, Weight::Bold, 13, &human, fg);

        if show_cap {
            let cap_r = Rect::from_xywh(card.left + 8, human_r.bottom + 4, card.width() - 16, 20);
            self.draw_centered_text(
                surf,
                cap_r,
                Weight::Regular,
                11,
                self.doc.state.caption.trim(),
                fg,
            );
        }
    }

    fn draw_right_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(RIGHT_PANEL_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(RIGHT_PANEL_RECT, 8, c(p.line));

        // 1. Error Correction (QR)
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            84,
            196,
            "ERROR CORRECTION (QR)",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        let is_qr = self.doc.state.mode == CodeMode::QrCode;
        for (i, ecc) in QrEcc::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::ecc_rect(i),
                ecc.pill_label(),
                self.doc.state.ecc == ecc,
                is_qr,
                self.hover == Some(UiTarget::Ecc(i)),
                p,
            );
        }

        // 2. Color Theme (5 Presets)
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            132,
            196,
            "COLOR THEME",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        for (i, theme) in ColorTheme::ALL.iter().copied().enumerate() {
            let r = layout::theme_rect(i);
            let active = self.doc.state.theme == theme;
            let hovered = self.hover == Some(UiTarget::Theme(i));
            let bg = if active {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if active || hovered { c(p.accent) } else { c(p.line) };
            let ink = if active { c(p.on_selection) } else { c(p.text) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            let (fg_rgb, bg_rgb) = theme.colors();
            let sw = Rect::from_xywh(r.left + 6, r.top + 6, 12, 12);
            surf.fill_rect(sw, c(bg_rgb));
            surf.fill_rect(Rect::from_xywh(sw.left + 2, sw.top + 2, 8, 8), c(fg_rgb));
            surf.draw_rect_outline(sw, c(p.line), 1);

            let ty = r.top + (r.height() - FONT_H) / 2;
            self.draw_text_fit(
                surf,
                if active { Weight::Bold } else { Weight::Regular },
                11,
                r.left + 22,
                ty,
                r.width() - 26,
                theme.short_name(),
                ink,
                r,
            );
        }

        // 3. Module Style
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            236,
            196,
            "MODULE STYLE",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        self.draw_pill(
            surf,
            layout::style_rect(0),
            "Square",
            self.doc.state.module_style == ModuleStyle::Square,
            true,
            self.hover == Some(UiTarget::ModuleStyle(0)),
            p,
        );
        self.draw_pill(
            surf,
            layout::style_rect(1),
            "Rounded",
            self.doc.state.module_style == ModuleStyle::Rounded,
            true,
            self.hover == Some(UiTarget::ModuleStyle(1)),
            p,
        );

        // 4. Quiet Zone
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            284,
            196,
            "QUIET ZONE",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        self.draw_pill(
            surf,
            layout::quiet_rect(0),
            "2 Modules",
            self.doc.state.quiet_modules == 2,
            true,
            self.hover == Some(UiTarget::QuietZone(0)),
            p,
        );
        self.draw_pill(
            surf,
            layout::quiet_rect(1),
            "4 Modules",
            self.doc.state.quiet_modules == 4,
            true,
            self.hover == Some(UiTarget::QuietZone(1)),
            p,
        );

        // 5. Caption Label
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            332,
            196,
            "CAPTION BELOW CODE",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        self.draw_input_box(
            surf,
            layout::caption_input_rect(),
            &self.doc.state.caption,
            self.doc.focus == FocusField::Caption,
            self.hover == Some(UiTarget::CaptionInput),
            p,
        );
        self.draw_pill(
            surf,
            layout::caption_toggle_rect(),
            if self.doc.state.show_caption { "ON" } else { "OFF" },
            self.doc.state.show_caption,
            true,
            self.hover == Some(UiTarget::CaptionToggle),
            p,
        );

        // 6. Project Path (.qr.json)
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            380,
            196,
            "PROJECT PATH (.qr.json)",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        self.draw_input_box(
            surf,
            layout::project_path_rect(),
            &self.doc.project_path,
            self.doc.focus == FocusField::ProjectPath,
            self.hover == Some(UiTarget::ProjectPath),
            p,
        );

        // 7. Quick Industry Exports
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            666,
            428,
            196,
            "INDUSTRY EXPORTS",
            c(p.muted),
            RIGHT_PANEL_RECT,
        );
        self.draw_accent_pill(
            surf,
            layout::panel_svg_rect(),
            "SVG  /home/qrcode.svg",
            Color::rgb(67, 56, 202),
            self.hover == Some(UiTarget::PanelSvg),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::panel_png_rect(),
            "PNG  /home/qrcode.png",
            Color::rgb(15, 118, 110),
            self.hover == Some(UiTarget::PanelPng),
            p,
        );
        self.draw_accent_pill(
            surf,
            layout::panel_pdf_rect(),
            "A4 2x4  /home/qr_labels.pdf",
            Color::rgb(157, 23, 77),
            self.hover == Some(UiTarget::PanelPdf),
            p,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "{}  |  {}  |  {}  |  {}",
            self.doc.state.mode.label(),
            self.doc.spec_badge(),
            self.doc.contrast_badge(),
            self.doc.status
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 5,
            WIN_W - 20,
            &line,
            c(p.text),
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
        "QRStudio",
    ) else {
        return 2;
    };

    // Heap-box App for 64 KiB bare-metal user stack safety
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
                    let ts = now_ms();
                    let act_id = act.act_id;
                    let arg_len = (act.arg_len as usize).min(act.arg.len());
                    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                    let pre_tree =
                        semantic::build_tree_for_dispatch(&app.doc, act.node_id, arg_str);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("qrstudio"),
                    );
                    let mut effect = SemanticEffect::None;
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            );
                            effect = eff;
                            outcome
                        },
                    );
                    let domain_log =
                        core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log, act_id);
                    if mutated {
                        if effect == SemanticEffect::CopyPayload {
                            let _ = clipboard::fs_set_text(&app.doc.payload);
                        }
                        redraw = true;
                        user_interaction = true;
                    }
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                        if win.close_btn_rect().contains_point(p.x, p.y) {
                            app.log_exit(&mut client, win.wid, "close_button");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if win.is_in_titlebar(p.x, p.y) {
                            app.win_drag = Some((p.x, p.y));
                            continue;
                        }
                        if let Some(target) = layout::hit_ui(p.x, p.y, app.doc.state.template) {
                            app.handle_click(target);
                        } else {
                            app.doc.focus = FocusField::None;
                        }
                        redraw = true;
                        user_interaction = true;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y, app.doc.state.template);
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
