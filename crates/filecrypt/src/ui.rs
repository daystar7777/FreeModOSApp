//! FileCrypt — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass security aesthetic, zero-overflow text measurement,
//! and strict masked password/key rendering.

use alloc::{boxed::Box, format, string::String};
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
    VK_ESCAPE, VK_RETURN, VK_TAB, WS_VISIBLE,
};

use crate::crypto::to_hex;
use crate::engine::{now_ms, FileCryptDoc};
use crate::layout::{
    self, UiTarget, AUDIT_CARD, ENC_INSPECTOR_CARD, ENC_PASS_CARD, ENC_TARGET_CARD,
    HASH_COMPARE_CARD, HASH_DIGEST_CARD, HASH_HMAC_CARD, MAIN_RECT, SHRED_CARD, SIDEBAR_RECT,
    STATUS_RECT, TOPBAR_RECT, VISIBLE_AUDIT_ROWS, VISIBLE_FILE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    safe_preview_snippet, AeadVerifyState, AuditFilter, CompareStatus, FileScope, FocusField,
    HashAlgo, KdfPreset, MacStatus, Tab,
};
use crate::semantic;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

const COL_EMERALD: Color = Color::rgb(46, 204, 140);
const COL_CYAN: Color = Color::rgb(56, 210, 235);
const COL_AMBER: Color = Color::rgb(242, 179, 64);
const COL_CRIMSON: Color = Color::rgb(235, 84, 98);
const COL_DARK_BADGE: Color = Color::rgb(20, 32, 44);
const COL_DARK_OK: Color = Color::rgb(18, 52, 38);
const COL_DARK_WARN: Color = Color::rgb(58, 42, 16);
const COL_DARK_ERR: Color = Color::rgb(64, 22, 28);

/// Measure UTF-8 text via `uitk::fonts::text_width` and truncate cleanly with `...`
/// on valid char boundaries so text NEVER overflows or clips its bounding box.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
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
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

pub struct App {
    doc: FileCryptDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let mut doc = FileCryptDoc::new();
        doc.sem_log.record(
            now_ms(),
            semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "filecrypt",
            &format!("items={} kdf={}", doc.items.len(), doc.kdf_preset.short_badge()),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.zeroize_all_secrets();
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
            "filecrypt",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn flush_clipboard(&mut self, client: &mut GuiClient) {
        if let Some(text) = self.doc.pending_clipboard.take() {
            let _ = client.clipboard_set_text(&text);
            let _ = clipboard::fs_set_text(&text);
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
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
        let fitted = fit_text_ellipsis(weight, px, text, max_w);
        if !fitted.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, color, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
        accent_bg: Option<Color>,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if let Some(ac) = accent_bg {
            if !enabled {
                c(p.inset)
            } else {
                ac
            }
        } else if active {
            c(p.selection)
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if accent_bg.is_some() && enabled {
            COL_CYAN
        } else if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active || accent_bg.is_some() {
            c(p.on_selection)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let fitted = fit_text_ellipsis(Weight::Regular, 12, label, rect.width() - 8);
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_checkbox_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        checked: bool,
        hovered: bool,
        danger: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if checked && danger {
            COL_DARK_ERR
        } else if checked {
            COL_DARK_OK
        } else if hovered {
            c(p.raised)
        } else {
            c(p.inset)
        };
        let border = if checked && danger {
            COL_CRIMSON
        } else if checked {
            COL_EMERALD
        } else if hovered {
            c(p.accent)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);

        let box_r = Rect::from_xywh(rect.left + 6, rect.top + (rect.height() - 14) / 2, 14, 14);
        surf.fill_rounded_rect(
            box_r,
            3,
            if checked {
                if danger { COL_CRIMSON } else { COL_EMERALD }
            } else {
                c(p.surface)
            },
        );
        surf.draw_rounded_outline(box_r, 3, border);
        if checked {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                box_r.left + 3,
                box_r.top - 1,
                "x",
                c(p.on_selection),
                box_r,
            );
        }

        let tx = box_r.right + 6;
        let max_w = rect.right - tx - 4;
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            tx,
            ty,
            max_w,
            label,
            c(p.text),
            rect,
        );
    }

    fn draw_input_field(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        display_text: &str,
        placeholder: &str,
        focused: bool,
        is_secret: bool,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        let border = if focused {
            if is_secret { COL_CYAN } else { c(p.accent) }
        } else {
            c(p.line)
        };
        surf.draw_rounded_outline(rect, 4, border);

        let inner_w = rect.width() - 14;
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        if display_text.is_empty() {
            let ph = if focused {
                format!("{placeholder}|")
            } else {
                String::from(placeholder)
            };
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rect.left + 7,
                ty,
                inner_w,
                &ph,
                c(p.muted),
                rect,
            );
        } else {
            let shown = if focused {
                format!("{display_text}|")
            } else {
                String::from(display_text)
            };
            let color = if is_secret { COL_CYAN } else { c(p.text) };
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                rect.left + 7,
                ty,
                inner_w,
                &shown,
                color,
                rect,
            );
        }
    }

    fn draw_badge(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        bg: Color,
        fg: Color,
        border: Color,
    ) {
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let fitted = fit_text_ellipsis(Weight::Bold, 11, text, rect.width() - 6);
        let tw = fonts::text_width(Weight::Bold, 11, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, tx, ty, &fitted, fg, rect);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        self.flush_clipboard(client);
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            "FileCrypt — AEAD Encryption, Checksums & Secure Shredder",
            win.active,
            true,
            appearance,
        );

        // Main backdrop
        surf.fill_rect(MAIN_RECT, c(p.surface));
        surf.fill_rect(SIDEBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(SIDEBAR_RECT.right - 1, SIDEBAR_RECT.top, SIDEBAR_RECT.right, SIDEBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_topbar(&mut surf, p);
        self.draw_sidebar(&mut surf, p);
        match self.doc.active_tab {
            Tab::EncryptDecrypt => self.draw_tab_encrypt(&mut surf, p),
            Tab::HashSign => self.draw_tab_hash(&mut surf, p),
            Tab::ShredAudit => self.draw_tab_shred(&mut surf, p),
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

        for (i, tab) in Tab::ALL.iter().copied().enumerate() {
            let active = self.doc.active_tab == tab;
            let hovered = self.hover == Some(UiTarget::Tab(i));
            self.draw_button_box(
                surf,
                layout::tab_rect(i),
                tab.label(),
                active,
                true,
                hovered,
                if active { Some(c(p.selection)) } else { None },
                p,
            );
        }

        self.draw_button_box(
            surf,
            layout::kdf_fast_rect(),
            KdfPreset::Fast1024.label(),
            self.doc.kdf_preset == KdfPreset::Fast1024,
            true,
            self.hover == Some(UiTarget::KdfFast),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::kdf_high_rect(),
            KdfPreset::High4096.label(),
            self.doc.kdf_preset == KdfPreset::High4096,
            true,
            self.hover == Some(UiTarget::KdfHigh),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::refresh_home_rect(),
            "Refresh /home",
            false,
            true,
            self.hover == Some(UiTarget::RefreshHome),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::clear_keys_rect(),
            "Clear Keys",
            false,
            true,
            self.hover == Some(UiTarget::ClearKeys),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::reset_demo_rect(),
            "Reset Demo",
            false,
            true,
            self.hover == Some(UiTarget::ResetDemo),
            None,
            p,
        );
    }

    fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let hdr_r = layout::sidebar_heading_rect();
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            hdr_r.left + 2,
            hdr_r.top + 1,
            hdr_r.width() - 4,
            "WORKSPACE & /home FILES",
            COL_CYAN,
            hdr_r,
        );

        for (i, scope) in FileScope::ALL.iter().copied().enumerate() {
            self.draw_button_box(
                surf,
                layout::scope_rect(i),
                scope.label(),
                self.doc.scope == scope,
                true,
                self.hover == Some(UiTarget::Scope(i)),
                None,
                p,
            );
        }

        self.draw_input_field(
            surf,
            layout::filter_input_rect(),
            &self.doc.file_filter,
            "Filter files...",
            self.doc.focus == FocusField::FileFilter,
            false,
            p,
        );
        self.draw_button_box(
            surf,
            layout::filter_clear_rect(),
            "Clr",
            false,
            !self.doc.file_filter.is_empty(),
            self.hover == Some(UiTarget::FilterClear),
            None,
            p,
        );

        let filtered = self.doc.filtered_item_indices();
        let vis = filtered
            .len()
            .saturating_sub(self.doc.file_scroll)
            .min(VISIBLE_FILE_ROWS);

        for row in 0..VISIBLE_FILE_ROWS {
            let rr = layout::file_row_rect(row);
            if row >= vis {
                surf.fill_rounded_rect(rr, 4, c(p.inset));
                continue;
            }
            let item = &self.doc.items[filtered[self.doc.file_scroll + row]];
            let selected = item.id == self.doc.selected_id;
            let hovered = self.hover == Some(UiTarget::FileRow(row));
            let bg = if selected {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if selected {
                COL_CYAN
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(rr, 4, bg);
            surf.draw_rounded_outline(rr, 4, border);

            let (b_bg, b_fg, b_bd) = if item.shredded {
                (COL_DARK_ERR, COL_CRIMSON, COL_CRIMSON)
            } else if item.is_encrypted() {
                (COL_DARK_OK, COL_EMERALD, COL_EMERALD)
            } else if item.name.ends_with(".mac") {
                (COL_DARK_WARN, COL_AMBER, COL_AMBER)
            } else {
                (COL_DARK_BADGE, COL_CYAN, c(p.line))
            };
            let badge_r = Rect::from_xywh(rr.left + 4, rr.top + 6, 36, 19);
            self.draw_badge(surf, badge_r, item.badge_tag(), b_bg, b_fg, b_bd);

            let name_ink = if selected { c(p.on_selection) } else { c(p.text) };
            let sub_ink = if selected { c(p.on_selection) } else { c(p.muted) };
            let text_x = badge_r.right + 6;
            let text_w = rr.right - text_x - 6;

            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                text_x,
                rr.top + 1,
                text_w,
                &item.name,
                name_ink,
                rr,
            );
            let sub = format!(
                "{} B  sha256:{}",
                item.data.len(),
                &item.sha256_hex[..item.sha256_hex.len().min(10)]
            );
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                text_x,
                rr.top + 15,
                text_w,
                &sub,
                sub_ink,
                rr,
            );
        }

        // Pagination
        self.draw_button_box(
            surf,
            layout::file_prev_rect(),
            "Prev",
            false,
            self.doc.file_scroll > 0,
            self.hover == Some(UiTarget::FilePrev),
            None,
            p,
        );
        let page_r = layout::file_page_label_rect();
        let page_str = format!(
            "{}-{} of {} files",
            if filtered.is_empty() { 0 } else { self.doc.file_scroll + 1 },
            self.doc.file_scroll + vis,
            filtered.len()
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            page_r.left + 8,
            page_r.top + 4,
            page_r.width() - 12,
            &page_str,
            c(p.muted),
            page_r,
        );
        self.draw_button_box(
            surf,
            layout::file_next_rect(),
            "Next",
            false,
            self.doc.file_scroll + VISIBLE_FILE_ROWS < filtered.len(),
            self.hover == Some(UiTarget::FileNext),
            None,
            p,
        );

        // Target path controls
        let path_lbl_r = Rect::from_xywh(8, 458, 252, 16);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            11,
            10,
            458,
            248,
            "TARGET /home PATH",
            c(p.muted),
            path_lbl_r,
        );
        self.draw_input_field(
            surf,
            layout::target_path_rect(),
            &self.doc.target_path_input,
            "/home/filename",
            self.doc.focus == FocusField::TargetPath,
            false,
            p,
        );
        self.draw_button_box(
            surf,
            layout::open_path_rect(),
            "Open Path",
            false,
            true,
            self.hover == Some(UiTarget::OpenPath),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::sync_home_rect(),
            "Sync /home",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::SyncHome),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::new_note_rect(),
            "New Note",
            false,
            true,
            self.hover == Some(UiTarget::NewNote),
            None,
            p,
        );
    }

    fn draw_card_frame(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        title: &str,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 6, c(p.raised));
        surf.draw_rounded_outline(rect, 6, c(p.line));
        let title_r = Rect::from_xywh(rect.left + 10, rect.top + 5, rect.width() - 180, 18);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            title_r.left,
            title_r.top,
            title_r.width(),
            title,
            COL_CYAN,
            title_r,
        );
    }

    fn draw_tab_encrypt(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Card 1: Target Summary
        surf.fill_rounded_rect(ENC_TARGET_CARD, 6, c(p.raised));
        surf.draw_rounded_outline(ENC_TARGET_CARD, 6, c(p.line));
        let info_r = layout::enc_target_info_rect();
        if let Some(it) = self.doc.selected_item() {
            let (bg, fg, bd) = match it.aead_state {
                AeadVerifyState::AuthenticatedOk => (COL_DARK_OK, COL_EMERALD, COL_EMERALD),
                AeadVerifyState::SealedUnchecked => (COL_DARK_BADGE, COL_CYAN, COL_CYAN),
                AeadVerifyState::TamperOrWrongKey => (COL_DARK_ERR, COL_CRIMSON, COL_CRIMSON),
                AeadVerifyState::Plaintext => (COL_DARK_WARN, COL_AMBER, COL_AMBER),
            };
            let badge_r = Rect::from_xywh(info_r.left, info_r.top + 2, 106, 20);
            self.draw_badge(surf, badge_r, it.aead_state.badge(), bg, fg, bd);

            let title_line = format!("{}  ({} bytes)", it.name, it.data.len());
            self.draw_text_fit(
                surf,
                Weight::Bold,
                13,
                badge_r.right + 8,
                info_r.top + 3,
                info_r.right - (badge_r.right + 8),
                &title_line,
                c(p.text),
                info_r,
            );
            let sha_line = format!("SHA-256: {}", it.sha256_hex);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                info_r.left,
                info_r.top + 26,
                info_r.width(),
                &sha_line,
                c(p.muted),
                info_r,
            );
            let path_line = format!(
                "Path: {}  |  Disk: {}  |  KDF: {}",
                it.path,
                if it.on_disk { "Synced" } else { "In-Memory Demo" },
                self.doc.kdf_preset.short_badge()
            );
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                info_r.left,
                info_r.top + 42,
                info_r.width(),
                &path_line,
                c(p.text),
                info_r,
            );
        }
        self.draw_button_box(
            surf,
            layout::enc_verify_tag_rect(),
            "Verify Tag",
            false,
            true,
            self.hover == Some(UiTarget::EncVerifyTag),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::enc_tamper_test_rect(),
            "Tamper Test",
            false,
            true,
            self.hover == Some(UiTarget::EncTamperTest),
            None,
            p,
        );

        // Card 2: Passphrase & KDF
        self.draw_card_frame(
            surf,
            ENC_PASS_CARD,
            "PASSPHRASE & PBKDF2-HMAC-SHA256 KEY DERIVATION",
            p,
        );
        self.draw_badge(
            surf,
            Rect::from_xywh(ENC_PASS_CARD.right - 144, ENC_PASS_CARD.top + 5, 134, 18),
            "ZERO-LEAK MASKED",
            COL_DARK_OK,
            COL_EMERALD,
            COL_EMERALD,
        );

        let p_lbl_r = Rect::from_xywh(288, 184, 80, 18);
        self.draw_text_fit(surf, Weight::Regular, 12, 288, 184, 80, "Passphrase", c(p.text), p_lbl_r);
        self.draw_input_field(
            surf,
            layout::passphrase_input_rect(),
            &self.doc.masked_passphrase(),
            "Enter secret passphrase (masked)",
            self.doc.focus == FocusField::Passphrase,
            true,
            p,
        );
        self.draw_button_box(
            surf,
            layout::gen_pass_rect(),
            "Gen Strong",
            false,
            true,
            self.hover == Some(UiTarget::GenPass),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::clear_pass_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::ClearPass),
            None,
            p,
        );

        let c_lbl_r = Rect::from_xywh(288, 216, 80, 18);
        self.draw_text_fit(surf, Weight::Regular, 12, 288, 216, 80, "Confirm", c(p.text), c_lbl_r);
        self.draw_input_field(
            surf,
            layout::confirm_input_rect(),
            &self.doc.masked_confirm(),
            "Confirm secret passphrase",
            self.doc.focus == FocusField::ConfirmPassphrase,
            true,
            p,
        );
        self.draw_button_box(
            surf,
            layout::demo_key_rect(),
            "Demo Key",
            false,
            true,
            self.hover == Some(UiTarget::DemoKey),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::zeroize_all_rect(),
            "Zeroize",
            false,
            true,
            self.hover == Some(UiTarget::ZeroizeAll),
            None,
            p,
        );

        // Passphrase strength bar (pure integer!)
        let sr = layout::strength_label_rect();
        let st = self.doc.passphrase_strength();
        let bar_bg = Rect::from_xywh(sr.left, sr.top + 5, 240, 12);
        surf.fill_rounded_rect(bar_bg, 4, c(p.inset));
        surf.draw_rounded_outline(bar_bg, 4, c(p.line));
        let fill_w = ((bar_bg.width() - 2) * (st.score as i32)) / 100;
        let bar_col = match st.score {
            0 => c(p.muted),
            1..=34 => COL_CRIMSON,
            35..=64 => COL_AMBER,
            65..=84 => COL_EMERALD,
            _ => COL_CYAN,
        };
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(bar_bg.left + 1, bar_bg.top + 1, fill_w, bar_bg.height() - 2),
                3,
                bar_col,
            );
        }
        let st_txt = format!(
            "Strength: {} (~{} bits) | Match: {}",
            st.label,
            st.entropy_bits,
            if self.doc.passphrases_match() { "YES" } else { "NO" }
        );
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            bar_bg.right + 10,
            sr.top + 3,
            sr.right - (bar_bg.right + 10),
            &st_txt,
            bar_col,
            sr,
        );

        // Option checkboxes
        self.draw_checkbox_box(
            surf,
            layout::opt_require_confirm_rect(),
            "Require Confirm",
            self.doc.require_confirm,
            self.hover == Some(UiTarget::OptRequireConfirm),
            false,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::opt_bind_aad_rect(),
            "Header AAD",
            self.doc.bind_header_aad,
            self.hover == Some(UiTarget::OptBindAad),
            false,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::opt_save_home_rect(),
            "Save to /home",
            self.doc.save_output_to_home,
            self.hover == Some(UiTarget::OptSaveHome),
            false,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::opt_auto_verify_rect(),
            "Auto-Verify",
            self.doc.auto_verify_roundtrip,
            self.hover == Some(UiTarget::OptAutoVerify),
            false,
            p,
        );

        // Primary Crypto Action Row
        self.draw_button_box(
            surf,
            layout::encrypt_btn_rect(),
            "Encrypt -> .fmcrypt",
            true,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::EncryptBtn),
            Some(c(p.selection)),
            p,
        );
        self.draw_button_box(
            surf,
            layout::decrypt_btn_rect(),
            "Decrypt -> .dec",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::DecryptBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::roundtrip_btn_rect(),
            "Round-Trip Test",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::RoundTripBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::enc_export_audit_rect(),
            "Export Audit (.md)",
            false,
            true,
            self.hover == Some(UiTarget::EncExportAudit),
            None,
            p,
        );

        // Card 3: AEAD Container Inspector
        self.draw_card_frame(
            surf,
            ENC_INSPECTOR_CARD,
            "AEAD CONTAINER INSPECTOR (FMCR1 HEADER, NONCE & POLY1305 TAG)",
            p,
        );
        let ir = layout::aead_inspector_label_rect();
        surf.fill_rounded_rect(ir, 5, c(p.inset));
        surf.draw_rounded_outline(ir, 5, c(p.line));

        if let Some(hdr) = &self.doc.last_inspected_header {
            let l1 = format!(
                "Container: {}  |  Magic: FMCR1  |  Cipher: ChaCha20-Poly1305 (RFC 8439)",
                self.doc.last_inspected_name
            );
            let l2 = format!(
                "KDF: PBKDF2-HMAC-SHA256 ({} iter)  |  AAD Header: {}  |  Ciphertext: {} B",
                hdr.iterations,
                if hdr.bind_aad() { "BOUND (40 B)" } else { "OFF" },
                hdr.ciphertext_len
            );
            let l3 = format!("Salt  (16B): {}", to_hex(&hdr.salt));
            let l4 = format!("Nonce (12B): {}", to_hex(&hdr.nonce));
            let l5 = format!("Poly1305 Tag (16B): {}", to_hex(&hdr.tag));
            let l6 = format!("Note: {}", self.doc.last_aead_note);

            let lines = [
                (l1, c(p.text)),
                (l2, COL_CYAN),
                (l3, c(p.muted)),
                (l4, c(p.muted)),
                (l5, COL_EMERALD),
                (l6, COL_AMBER),
            ];
            for (idx, (txt, col)) in lines.iter().enumerate() {
                self.draw_text_fit(
                    surf,
                    Weight::Regular,
                    11,
                    ir.left + 8,
                    ir.top + 6 + (idx as i32) * 18,
                    ir.width() - 16,
                    txt,
                    *col,
                    ir,
                );
            }
        } else if let Some(it) = self.doc.selected_item() {
            let snippet = safe_preview_snippet(&it.data, 76);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                ir.left + 8,
                ir.top + 12,
                ir.width() - 16,
                &snippet,
                c(p.text),
                ir,
            );
        }

        self.draw_button_box(
            surf,
            layout::inspect_btn_rect(),
            "Inspect Header",
            false,
            true,
            self.hover == Some(UiTarget::InspectBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::select_output_rect(),
            "Select Output",
            false,
            self.doc.last_output_item_id.is_some(),
            self.hover == Some(UiTarget::SelectOutputBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::goto_hash_rect(),
            "Hash & Sign",
            false,
            true,
            self.hover == Some(UiTarget::GotoHashBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::goto_shred_rect(),
            "Secure Shred",
            false,
            true,
            self.hover == Some(UiTarget::GotoShredBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::copy_tag_rect(),
            "Copy Tag",
            false,
            self.doc.last_inspected_header.is_some(),
            self.hover == Some(UiTarget::CopyTagBtn),
            None,
            p,
        );
    }

    fn draw_tab_hash(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Card 1: Multi-Algorithm Digests
        self.draw_card_frame(
            surf,
            HASH_DIGEST_CARD,
            "MULTI-ALGORITHM CRYPTOGRAPHIC DIGESTS",
            p,
        );
        if let Some(it) = self.doc.selected_item() {
            let badge_r = Rect::from_xywh(HASH_DIGEST_CARD.right - 178, HASH_DIGEST_CARD.top + 5, 168, 18);
            self.draw_badge(surf, badge_r, &it.name, COL_DARK_BADGE, COL_CYAN, c(p.line));
        }

        for (i, algo) in HashAlgo::ALL.iter().copied().enumerate() {
            self.draw_button_box(
                surf,
                layout::hash_algo_rect(i),
                algo.label(),
                self.doc.hash_algo == algo,
                true,
                self.hover == Some(UiTarget::HashAlgo(i)),
                None,
                p,
            );
        }
        self.draw_button_box(
            surf,
            layout::recompute_hash_rect(),
            "Recompute All",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::RecomputeHash),
            None,
            p,
        );

        let (s256, s512, c32, bytes_len) = match self.doc.selected_item() {
            Some(it) => (
                it.sha256_hex.as_str(),
                it.sha512_256_hex.as_str(),
                it.crc32_hex.as_str(),
                it.data.len(),
            ),
            None => ("-", "-", "-", 0),
        };
        let rows = [
            (
                layout::digest_sha256_label_rect(),
                layout::copy_sha256_rect(),
                format!("SHA-256:     {s256}"),
                UiTarget::CopySha256,
                self.doc.hash_algo == HashAlgo::Sha256,
            ),
            (
                layout::digest_sha512_label_rect(),
                layout::copy_sha512_rect(),
                format!("SHA-512/256: {s512}"),
                UiTarget::CopySha512,
                self.doc.hash_algo == HashAlgo::Sha512_256,
            ),
            (
                layout::digest_crc32_label_rect(),
                layout::copy_crc32_rect(),
                format!("CRC-32:      {c32}   ({bytes_len} bytes hashed)"),
                UiTarget::CopyCrc32,
                self.doc.hash_algo == HashAlgo::Crc32,
            ),
        ];
        for (lr, cr, txt, tgt, active) in rows {
            surf.fill_rounded_rect(lr, 4, c(p.inset));
            surf.draw_rounded_outline(lr, 4, if active { COL_CYAN } else { c(p.line) });
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                lr.left + 6,
                lr.top + 3,
                lr.width() - 12,
                &txt,
                if active { COL_EMERALD } else { c(p.text) },
                lr,
            );
            self.draw_button_box(
                surf,
                cr,
                "Copy",
                false,
                self.doc.selected_item().is_some(),
                self.hover == Some(tgt),
                None,
                p,
            );
        }

        // Card 2: Expected Digest Comparison
        self.draw_card_frame(
            surf,
            HASH_COMPARE_CARD,
            "EXPECTED HASH COMPARISON & .sha256 MANIFEST",
            p,
        );
        let (cmp_bg, cmp_fg, cmp_bd) = match self.doc.compare_status {
            CompareStatus::Match => (COL_DARK_OK, COL_EMERALD, COL_EMERALD),
            CompareStatus::Mismatch => (COL_DARK_ERR, COL_CRIMSON, COL_CRIMSON),
            CompareStatus::Idle => (COL_DARK_BADGE, c(p.muted), c(p.line)),
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(HASH_COMPARE_CARD.right - 108, HASH_COMPARE_CARD.top + 5, 98, 18),
            self.doc.compare_status.badge(),
            cmp_bg,
            cmp_fg,
            cmp_bd,
        );

        self.draw_input_field(
            surf,
            layout::expected_hash_input_rect(),
            &self.doc.expected_hash_input,
            "Paste expected hex digest to verify MATCH / MISMATCH...",
            self.doc.focus == FocusField::ExpectedHash,
            false,
            p,
        );
        self.draw_button_box(
            surf,
            layout::fill_expected_rect(),
            "Fill Current",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::FillExpected),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::clear_expected_rect(),
            "Clear",
            false,
            !self.doc.expected_hash_input.is_empty(),
            self.hover == Some(UiTarget::ClearExpected),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::compare_hash_rect(),
            "Compare Hash",
            true,
            true,
            self.hover == Some(UiTarget::CompareHash),
            Some(c(p.selection)),
            p,
        );
        self.draw_button_box(
            surf,
            layout::export_manifest_rect(),
            "Export .sha256 Manifest",
            false,
            true,
            self.hover == Some(UiTarget::ExportManifest),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::verify_manifest_rect(),
            "Verify Manifest",
            false,
            true,
            self.hover == Some(UiTarget::VerifyManifest),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::mutate_expected_rect(),
            "Flip Bit Test",
            false,
            true,
            self.hover == Some(UiTarget::MutateExpected),
            None,
            p,
        );

        // Card 3: HMAC-SHA256 Detached Signature
        self.draw_card_frame(
            surf,
            HASH_HMAC_CARD,
            "HMAC-SHA256 DETACHED SIGNATURE (.mac)",
            p,
        );
        let (m_bg, m_fg, m_bd) = match self.doc.mac_status {
            MacStatus::VerifiedOk => (COL_DARK_OK, COL_EMERALD, COL_EMERALD),
            MacStatus::Signed => (COL_DARK_BADGE, COL_CYAN, COL_CYAN),
            MacStatus::InvalidMac => (COL_DARK_ERR, COL_CRIMSON, COL_CRIMSON),
            MacStatus::Unsigned => (COL_DARK_BADGE, c(p.muted), c(p.line)),
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(HASH_HMAC_CARD.right - 120, HASH_HMAC_CARD.top + 5, 110, 18),
            self.doc.mac_status.badge(),
            m_bg,
            m_fg,
            m_bd,
        );

        let hk_lbl = Rect::from_xywh(288, 368, 74, 18);
        self.draw_text_fit(surf, Weight::Regular, 12, 288, 368, 74, "HMAC Key", c(p.text), hk_lbl);
        self.draw_input_field(
            surf,
            layout::hmac_key_input_rect(),
            &self.doc.masked_hmac_key(),
            "Enter secret HMAC signing key (masked)",
            self.doc.focus == FocusField::HmacKey,
            true,
            p,
        );
        self.draw_button_box(
            surf,
            layout::hmac_demo_key_rect(),
            "Demo HMAC",
            false,
            true,
            self.hover == Some(UiTarget::HmacDemoKey),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::hmac_clear_key_rect(),
            "Clear",
            false,
            true,
            self.hover == Some(UiTarget::HmacClearKey),
            None,
            p,
        );

        self.draw_button_box(
            surf,
            layout::sign_mac_rect(),
            "Sign -> .mac",
            true,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::SignMac),
            Some(c(p.selection)),
            p,
        );
        self.draw_button_box(
            surf,
            layout::verify_mac_rect(),
            "Verify .mac",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::VerifyMac),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::load_mac_rect(),
            "Load .mac",
            false,
            self.doc.selected_item().is_some(),
            self.hover == Some(UiTarget::LoadMac),
            None,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::opt_hmac_fallback_rect(),
            "Use Passphrase if Empty",
            self.doc.hmac_fallback_passphrase,
            self.hover == Some(UiTarget::OptHmacFallback),
            false,
            p,
        );

        let mr = layout::mac_inspector_label_rect();
        surf.fill_rounded_rect(mr, 5, c(p.inset));
        surf.draw_rounded_outline(mr, 5, c(p.line));
        let m1 = format!(
            "Detached File: {}  |  Target: {}",
            if self.doc.last_mac_path.is_empty() {
                "<none>"
            } else {
                &self.doc.last_mac_path
            },
            if self.doc.last_mac_target.is_empty() {
                "<none>"
            } else {
                &self.doc.last_mac_target
            }
        );
        let m2 = format!(
            "HMAC-SHA256: {}",
            if self.doc.last_mac_hex.is_empty() {
                "<click Sign -> .mac to generate detached signature>"
            } else {
                &self.doc.last_mac_hex
            }
        );
        let m3 = format!(
            "Verification: {}  |  Secret key masked via Role::Password + ST_SECRET",
            self.doc.mac_status.badge()
        );
        self.draw_text_fit(surf, Weight::Regular, 11, mr.left + 8, mr.top + 8, mr.width() - 16, &m1, c(p.text), mr);
        self.draw_text_fit(surf, Weight::Bold, 11, mr.left + 8, mr.top + 28, mr.width() - 16, &m2, COL_EMERALD, mr);
        self.draw_text_fit(surf, Weight::Regular, 11, mr.left + 8, mr.top + 48, mr.width() - 16, &m3, c(p.muted), mr);

        self.draw_button_box(
            surf,
            layout::copy_mac_rect(),
            "Copy MAC Hex",
            false,
            !self.doc.last_mac_hex.is_empty(),
            self.hover == Some(UiTarget::CopyMac),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::hash_goto_enc_rect(),
            "Encrypt / Decrypt",
            false,
            true,
            self.hover == Some(UiTarget::HashGotoEnc),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::hash_goto_shred_rect(),
            "Secure Shred & Audit",
            false,
            true,
            self.hover == Some(UiTarget::HashGotoShred),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::hash_export_audit_rect(),
            "Export Audit (.md)",
            false,
            true,
            self.hover == Some(UiTarget::HashExportAudit),
            None,
            p,
        );
    }

    fn draw_tab_shred(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Card 1: 3-Pass Secure Overwrite Shredder
        self.draw_card_frame(
            surf,
            SHRED_CARD,
            "3-PASS SECURE OVERWRITE SHREDDER (/home TARGETS)",
            p,
        );
        let (g_txt, g_bg, g_fg, g_bd) = if self.doc.shred_confirmed {
            ("ARMED", COL_DARK_ERR, COL_CRIMSON, COL_CRIMSON)
        } else {
            ("SAFETY LOCKED", COL_DARK_OK, COL_EMERALD, COL_EMERALD)
        };
        self.draw_badge(
            surf,
            Rect::from_xywh(SHRED_CARD.right - 122, SHRED_CARD.top + 5, 112, 18),
            g_txt,
            g_bg,
            g_fg,
            g_bd,
        );

        let tr = layout::shred_target_label_rect();
        surf.fill_rounded_rect(tr, 5, c(p.inset));
        surf.draw_rounded_outline(tr, 5, c(p.line));
        if let Some(it) = self.doc.selected_item() {
            let line = format!(
                "Target: {}  ({} bytes)  |  Status: {}",
                it.path,
                it.data.len(),
                if it.shredded {
                    "SHREDDED (3-PASS WIPED)"
                } else if it.on_disk {
                    "Present on /home Disk"
                } else {
                    "Demo Only (click Sync /home or Stage Test File)"
                }
            );
            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                tr.left + 8,
                tr.top + 6,
                tr.width() - 16,
                &line,
                c(p.text),
                tr,
            );
        }

        // Visual 3-pass pipeline pills inside `tr`
        let p_done = self.doc.last_shred_receipt.as_ref();
        let steps = [
            ("Pass 1: 0x00 Zero Fill", p_done.map(|r| r.pass1_zeros_ok).unwrap_or(false)),
            ("Pass 2: 0xFF Ones Fill", p_done.map(|r| r.pass2_ones_ok).unwrap_or(false)),
            ("Pass 3: ChaCha20 PRNG", p_done.map(|r| r.pass3_prng_ok).unwrap_or(false)),
        ];
        for (i, (label, ok)) in steps.iter().enumerate() {
            let sr = Rect::from_xywh(tr.left + 8 + (i as i32) * 188, tr.top + 30, 180, 26);
            let (bg, fg, bd) = if *ok {
                (COL_DARK_OK, COL_EMERALD, COL_EMERALD)
            } else if self.doc.shred_confirmed {
                (COL_DARK_WARN, COL_AMBER, COL_AMBER)
            } else {
                (COL_DARK_BADGE, c(p.muted), c(p.line))
            };
            self.draw_badge(surf, sr, label, bg, fg, bd);
        }

        self.draw_checkbox_box(
            surf,
            layout::shred_confirm_cb_rect(),
            "Confirm 3-Pass Destructive Shred",
            self.doc.shred_confirmed,
            self.hover == Some(UiTarget::ShredConfirmCb),
            true,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::shred_unlink_cb_rect(),
            "Unlink After Wipe (-u)",
            self.doc.shred_unlink_after,
            self.hover == Some(UiTarget::ShredUnlinkCb),
            true,
            p,
        );
        self.draw_checkbox_box(
            surf,
            layout::shred_verify_cb_rect(),
            "Verify Pass-3",
            self.doc.shred_verify_pass3,
            self.hover == Some(UiTarget::ShredVerifyCb),
            false,
            p,
        );

        self.draw_button_box(
            surf,
            layout::stage_shred_rect(),
            "Stage /home Test File",
            false,
            true,
            self.hover == Some(UiTarget::StageShredBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::exec_shred_rect(),
            "Execute 3-Pass Shred",
            self.doc.shred_confirmed,
            true,
            self.hover == Some(UiTarget::ExecShredBtn),
            if self.doc.shred_confirmed {
                Some(COL_CRIMSON)
            } else {
                None
            },
            p,
        );
        self.draw_button_box(
            surf,
            layout::verify_shred_rect(),
            "Verify Wiped",
            false,
            self.doc.last_shred_receipt.is_some(),
            self.hover == Some(UiTarget::VerifyShredBtn),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::disarm_shred_rect(),
            "Disarm Guard",
            false,
            self.doc.shred_confirmed,
            self.hover == Some(UiTarget::DisarmShredBtn),
            None,
            p,
        );

        let rr = layout::shred_receipt_label_rect();
        let receipt_txt = if let Some(rec) = &self.doc.last_shred_receipt {
            format!(
                "Last Receipt: {} ({} B) | Pass3 sha256:{}... | {}",
                rec.target_path,
                rec.bytes_wiped,
                rec.pass3_sha256_prefix,
                if rec.unlinked { "UNLINKED" } else { "WIPED IN PLACE" }
            )
        } else {
            String::from("Safety guard active: check Confirm box before executing 3-pass overwrite.")
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            11,
            rr.left + 4,
            rr.top + 4,
            rr.width() - 8,
            &receipt_txt,
            if self.doc.last_shred_receipt.is_some() {
                COL_EMERALD
            } else {
                c(p.muted)
            },
            rr,
        );

        // Card 2: Cryptographic Activity Log & Audit Trail
        self.draw_card_frame(
            surf,
            AUDIT_CARD,
            "CRYPTOGRAPHIC ACTIVITY LOG & AUDIT EXPORT",
            p,
        );
        let cnt_txt = format!("{} EVENTS", self.doc.audit_log.len());
        self.draw_badge(
            surf,
            Rect::from_xywh(AUDIT_CARD.right - 98, AUDIT_CARD.top + 5, 88, 18),
            &cnt_txt,
            COL_DARK_BADGE,
            COL_CYAN,
            c(p.line),
        );

        for (i, flt) in AuditFilter::ALL.iter().copied().enumerate() {
            self.draw_button_box(
                surf,
                layout::audit_filter_rect(i),
                flt.label(),
                self.doc.audit_filter == flt,
                true,
                self.hover == Some(UiTarget::AuditFilter(i)),
                None,
                p,
            );
        }
        let filtered_audit = self.doc.filtered_audit_indices();
        self.draw_button_box(
            surf,
            layout::audit_prev_rect(),
            "Newer",
            false,
            self.doc.audit_scroll > 0,
            self.hover == Some(UiTarget::AuditPrev),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::audit_next_rect(),
            "Older",
            false,
            self.doc.audit_scroll + VISIBLE_AUDIT_ROWS < filtered_audit.len(),
            self.hover == Some(UiTarget::AuditNext),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::audit_clear_rect(),
            "Clear Log",
            false,
            true,
            self.hover == Some(UiTarget::AuditClear),
            None,
            p,
        );
        self.draw_button_box(
            surf,
            layout::audit_export_top_rect(),
            "Export .md",
            false,
            true,
            self.hover == Some(UiTarget::AuditExportTop),
            None,
            p,
        );

        let vis_a = filtered_audit
            .len()
            .saturating_sub(self.doc.audit_scroll)
            .min(VISIBLE_AUDIT_ROWS);
        for row in 0..VISIBLE_AUDIT_ROWS {
            let ar = layout::audit_row_rect(row);
            if row >= vis_a {
                surf.fill_rounded_rect(ar, 4, c(p.inset));
                continue;
            }
            let e = &self.doc.audit_log[filtered_audit[self.doc.audit_scroll + row]];
            let selected = e.seq == self.doc.selected_audit_seq;
            let hovered = self.hover == Some(UiTarget::AuditRow(row));
            let bg = if selected {
                c(p.selection)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(ar, 4, bg);
            surf.draw_rounded_outline(ar, 4, if selected { COL_CYAN } else { c(p.line) });

            let badge_r = Rect::from_xywh(ar.left + 4, ar.top + 4, 48, 18);
            let (bbg, bfg) = if e.ok {
                (COL_DARK_OK, COL_EMERALD)
            } else {
                (COL_DARK_ERR, COL_CRIMSON)
            };
            self.draw_badge(surf, badge_r, e.category.tag(), bbg, bfg, bfg);

            let line = format!("#{:02}  {} — {}", e.seq, e.target, e.detail);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                11,
                badge_r.right + 8,
                ar.top + 5,
                ar.right - (badge_r.right + 14),
                &line,
                if selected { c(p.on_selection) } else { c(p.text) },
                ar,
            );
        }

        self.draw_input_field(
            surf,
            layout::audit_path_input_rect(),
            &self.doc.audit_path_input,
            "/home/filecrypt_audit.md",
            self.doc.focus == FocusField::AuditPath,
            false,
            p,
        );
        self.draw_button_box(
            surf,
            layout::write_audit_btn_rect(),
            "Write Audit Report",
            true,
            true,
            self.hover == Some(UiTarget::WriteAuditBtn),
            Some(c(p.selection)),
            p,
        );
        self.draw_button_box(
            surf,
            layout::audit_goto_enc_rect(),
            "Encrypt / Decrypt",
            false,
            true,
            self.hover == Some(UiTarget::AuditGotoEnc),
            None,
            p,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let active_name = self
            .doc
            .selected_item()
            .map(|it| it.name.as_str())
            .unwrap_or("None");
        let line = format!(
            "{}  |  {}  |  {}  |  KEYS MASKED  |  {}",
            self.doc.active_tab.short_name(),
            active_name,
            self.doc.kdf_preset.short_badge(),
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

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::Tab(i) => {
                self.doc.active_tab = Tab::from_index(i);
                self.doc.focus = FocusField::None;
                self.doc.status = format!("Switched to {}", self.doc.active_tab.label());
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TAB_ENC + i as u32,
                    "tab",
                    self.doc.active_tab.short_name(),
                    "select",
                );
            }
            UiTarget::KdfFast => {
                self.doc.kdf_preset = KdfPreset::Fast1024;
                self.doc.status = String::from("KDF set to PBKDF2-HMAC-SHA256 (1024 iter)");
                self.doc.sem_log.log_human(ts, semantic::NID_KDF_FAST, "kdf", "PBKDF2-1024", "select");
            }
            UiTarget::KdfHigh => {
                self.doc.kdf_preset = KdfPreset::High4096;
                self.doc.status = String::from("KDF set to PBKDF2-HMAC-SHA256 (4096 iter)");
                self.doc.sem_log.log_human(ts, semantic::NID_KDF_HIGH, "kdf", "PBKDF2-4096", "select");
            }
            UiTarget::RefreshHome => {
                self.doc.refresh_home_dir(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_REFRESH_HOME, "refresh", "/home", "click");
            }
            UiTarget::ClearKeys | UiTarget::ZeroizeAll => {
                self.doc.zeroize_all_secrets();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_CLEAR_KEYS, "zeroize", "All Keys");
            }
            UiTarget::ResetDemo => {
                self.doc.reset_showcase();
                self.doc.sem_log.log_human(ts, semantic::NID_RESET_DEMO, "reset_demo", "workspace", "click");
            }
            UiTarget::Scope(i) => {
                self.doc.scope = FileScope::from_index(i);
                self.doc.file_scroll = 0;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SCOPE_BASE + i as u32,
                    "scope",
                    self.doc.scope.label(),
                    "select",
                );
            }
            UiTarget::FilterInput => {
                self.doc.focus = FocusField::FileFilter;
                self.doc.sem_log.log_human(ts, semantic::NID_FILTER_INPUT, "focus", "Filter Workspace", "edit");
            }
            UiTarget::FilterClear => {
                self.doc.file_filter.clear();
                self.doc.file_scroll = 0;
                self.doc.sem_log.log_human(ts, semantic::NID_FILTER_CLEAR, "filter.clear", "Filter", "ok");
            }
            UiTarget::FileRow(r) => {
                self.doc.focus = FocusField::None;
                self.doc.select_visible_row(r);
                let name = self
                    .doc
                    .selected_item()
                    .map(|it| it.name.clone())
                    .unwrap_or_default();
                self.doc.sem_log.log_human(ts, semantic::NID_FILE_ROW_BASE + r as u32, "file.select", &name, "click");
            }
            UiTarget::FilePrev => {
                self.doc.file_scroll = self.doc.file_scroll.saturating_sub(VISIBLE_FILE_ROWS);
                self.doc.sem_log.log_human(ts, semantic::NID_FILE_PREV, "file.scroll", "prev", "ok");
            }
            UiTarget::FileNext => {
                let total = self.doc.filtered_item_indices().len();
                if self.doc.file_scroll + VISIBLE_FILE_ROWS < total {
                    self.doc.file_scroll += VISIBLE_FILE_ROWS;
                }
                self.doc.sem_log.log_human(ts, semantic::NID_FILE_NEXT, "file.scroll", "next", "ok");
            }
            UiTarget::TargetPathInput => {
                self.doc.focus = FocusField::TargetPath;
                self.doc.sem_log.log_human(ts, semantic::NID_TARGET_PATH, "focus", "Target Path", "edit");
            }
            UiTarget::OpenPath => {
                let _ = self.doc.open_target_path(&self.fs);
                let p = self.doc.target_path_input.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_OPEN_PATH, "open", &p, "click");
            }
            UiTarget::SyncHome => {
                let _ = self.doc.sync_selected_to_home(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_SYNC_HOME, "sync", "/home", "click");
            }
            UiTarget::NewNote => {
                let _ = self.doc.create_sample_home_note(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_NEW_NOTE, "new.note", "/home/secret_note.txt", "click");
            }

            // Tab 0
            UiTarget::EncVerifyTag => {
                let _ = self.doc.verify_selected_aead_tag();
                self.doc.sem_log.log_human(ts, semantic::NID_ENC_VERIFY_TAG, "verify_tag", "AEAD", "click");
            }
            UiTarget::EncTamperTest => {
                self.doc.run_tamper_test();
                self.doc.sem_log.log_human(ts, semantic::NID_ENC_TAMPER_TEST, "tamper_test", "AEAD", "click");
            }
            UiTarget::PassphraseInput => {
                self.doc.focus = FocusField::Passphrase;
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_PASSPHRASE, "focus", "Passphrase");
            }
            UiTarget::GenPass => {
                self.doc.generate_strong_passphrase();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_GEN_PASS, "pass.generate", "Passphrase");
            }
            UiTarget::ClearPass => {
                self.doc.clear_passphrases();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_CLEAR_PASS, "pass.clear", "Passphrase");
            }
            UiTarget::ConfirmInput => {
                self.doc.focus = FocusField::ConfirmPassphrase;
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_CONFIRM_PASS, "focus", "Confirm Passphrase");
            }
            UiTarget::DemoKey => {
                self.doc.load_demo_passphrase();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_DEMO_KEY, "pass.demo", "Demo Key");
            }
            UiTarget::OptRequireConfirm => {
                self.doc.require_confirm = !self.doc.require_confirm;
                self.doc.sem_log.log_human(ts, semantic::NID_OPT_REQUIRE_CONFIRM, "opt.confirm", "toggle", if self.doc.require_confirm { "on" } else { "off" });
            }
            UiTarget::OptBindAad => {
                self.doc.bind_header_aad = !self.doc.bind_header_aad;
                self.doc.sem_log.log_human(ts, semantic::NID_OPT_BIND_AAD, "opt.aad", "toggle", if self.doc.bind_header_aad { "on" } else { "off" });
            }
            UiTarget::OptSaveHome => {
                self.doc.save_output_to_home = !self.doc.save_output_to_home;
                self.doc.sem_log.log_human(ts, semantic::NID_OPT_SAVE_HOME, "opt.save_home", "toggle", if self.doc.save_output_to_home { "on" } else { "off" });
            }
            UiTarget::OptAutoVerify => {
                self.doc.auto_verify_roundtrip = !self.doc.auto_verify_roundtrip;
                self.doc.sem_log.log_human(ts, semantic::NID_OPT_AUTO_VERIFY, "opt.auto_verify", "toggle", if self.doc.auto_verify_roundtrip { "on" } else { "off" });
            }
            UiTarget::EncryptBtn => {
                let _ = self.doc.encrypt_selected(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_ENCRYPT_BTN, "encrypt", "AEAD", "click");
            }
            UiTarget::DecryptBtn => {
                let _ = self.doc.decrypt_selected(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_DECRYPT_BTN, "decrypt", "AEAD", "click");
            }
            UiTarget::RoundTripBtn => {
                self.doc.run_roundtrip_selftest(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_ROUNDTRIP_BTN, "roundtrip", "AEAD", "click");
            }
            UiTarget::EncExportAudit | UiTarget::HashExportAudit | UiTarget::AuditExportTop | UiTarget::WriteAuditBtn => {
                let _ = self.doc.export_audit_report(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_WRITE_AUDIT, "audit.export", "Audit", "click");
            }
            UiTarget::InspectBtn => {
                self.doc.inspect_selected_container();
                self.doc.sem_log.log_human(ts, semantic::NID_INSPECT_BTN, "inspect", "Container", "click");
            }
            UiTarget::SelectOutputBtn => {
                self.doc.select_last_output();
                self.doc.sem_log.log_human(ts, semantic::NID_SELECT_OUTPUT, "select_output", "Workspace", "click");
            }
            UiTarget::GotoHashBtn => {
                self.doc.active_tab = Tab::HashSign;
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_GOTO_HASH, "tab", "Hash & Sign", "click");
            }
            UiTarget::GotoShredBtn | UiTarget::HashGotoShred => {
                self.doc.active_tab = Tab::ShredAudit;
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_GOTO_SHRED, "tab", "Shred & Audit", "click");
            }
            UiTarget::CopyTagBtn => {
                self.doc.copy_inspected_tag_hex();
                self.doc.sem_log.log_human(ts, semantic::NID_COPY_TAG, "copy_tag", "Poly1305", "click");
            }

            // Tab 1
            UiTarget::HashAlgo(i) => {
                self.doc.hash_algo = HashAlgo::from_index(i);
                if !self.doc.expected_hash_input.trim().is_empty() {
                    self.doc.compare_expected_hash();
                }
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HASH_ALGO_BASE + i as u32,
                    "hash.algo",
                    self.doc.hash_algo.label(),
                    "select",
                );
            }
            UiTarget::RecomputeHash => {
                self.doc.recompute_selected_hashes();
                self.doc.sem_log.log_human(ts, semantic::NID_RECOMPUTE_HASH, "hash.recompute", "Digests", "click");
            }
            UiTarget::CopySha256 => {
                self.doc.copy_digest(HashAlgo::Sha256);
                self.doc.sem_log.log_human(ts, semantic::NID_COPY_SHA256, "copy", "SHA-256", "click");
            }
            UiTarget::CopySha512 => {
                self.doc.copy_digest(HashAlgo::Sha512_256);
                self.doc.sem_log.log_human(ts, semantic::NID_COPY_SHA512, "copy", "SHA-512/256", "click");
            }
            UiTarget::CopyCrc32 => {
                self.doc.copy_digest(HashAlgo::Crc32);
                self.doc.sem_log.log_human(ts, semantic::NID_COPY_CRC32, "copy", "CRC-32", "click");
            }
            UiTarget::ExpectedHashInput => {
                self.doc.focus = FocusField::ExpectedHash;
                self.doc.sem_log.log_human(ts, semantic::NID_EXPECTED_HASH, "focus", "Expected Hash", "edit");
            }
            UiTarget::FillExpected => {
                self.doc.fill_expected_with_current();
                self.doc.sem_log.log_human(ts, semantic::NID_FILL_EXPECTED, "expected.fill", "Expected Hash", "click");
            }
            UiTarget::ClearExpected => {
                self.doc.clear_expected_hash();
                self.doc.sem_log.log_human(ts, semantic::NID_CLEAR_EXPECTED, "expected.clear", "Expected Hash", "click");
            }
            UiTarget::CompareHash => {
                self.doc.compare_expected_hash();
                self.doc.sem_log.log_human(ts, semantic::NID_COMPARE_HASH, "hash.compare", self.doc.compare_status.badge(), "click");
            }
            UiTarget::ExportManifest => {
                let _ = self.doc.export_sha256_manifest(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_MANIFEST, "manifest.export", "/home/checksums.sha256", "click");
            }
            UiTarget::VerifyManifest => {
                let _ = self.doc.verify_sha256_manifest(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_MANIFEST, "manifest.verify", "/home/checksums.sha256", "click");
            }
            UiTarget::MutateExpected => {
                self.doc.mutate_expected_hash();
                self.doc.sem_log.log_human(ts, semantic::NID_MUTATE_EXPECTED, "expected.flip", "Mismatch Test", "click");
            }
            UiTarget::HmacKeyInput => {
                self.doc.focus = FocusField::HmacKey;
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_HMAC_KEY, "focus", "HMAC Key");
            }
            UiTarget::HmacDemoKey => {
                self.doc.load_demo_hmac_key();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_HMAC_DEMO_KEY, "hmac.demo", "Demo HMAC Key");
            }
            UiTarget::HmacClearKey => {
                self.doc.clear_hmac_key();
                self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_HMAC_CLEAR_KEY, "hmac.clear", "HMAC Key");
            }
            UiTarget::SignMac => {
                let _ = self.doc.sign_selected_hmac(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_SIGN_MAC, "mac.sign", "HMAC-SHA256", "click");
            }
            UiTarget::VerifyMac => {
                let _ = self.doc.verify_selected_hmac(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_MAC, "mac.verify", self.doc.mac_status.badge(), "click");
            }
            UiTarget::LoadMac => {
                self.doc.load_mac_for_selected(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_LOAD_MAC, "mac.load", "Detached .mac", "click");
            }
            UiTarget::OptHmacFallback => {
                self.doc.hmac_fallback_passphrase = !self.doc.hmac_fallback_passphrase;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_OPT_HMAC_FALLBACK,
                    "opt.hmac_fallback",
                    "toggle",
                    if self.doc.hmac_fallback_passphrase { "on" } else { "off" },
                );
            }
            UiTarget::CopyMac => {
                self.doc.copy_digest(HashAlgo::HmacSha256);
                self.doc.sem_log.log_human(ts, semantic::NID_COPY_MAC, "copy", "HMAC-SHA256", "click");
            }
            UiTarget::HashGotoEnc | UiTarget::AuditGotoEnc => {
                self.doc.active_tab = Tab::EncryptDecrypt;
                self.doc.focus = FocusField::None;
                self.doc.sem_log.log_human(ts, semantic::NID_HASH_GOTO_ENC, "tab", "Encrypt/Decrypt", "click");
            }

            // Tab 2
            UiTarget::ShredConfirmCb => {
                self.doc.shred_confirmed = !self.doc.shred_confirmed;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SHRED_CONFIRM_CB,
                    "shred.arm",
                    "Safety Guard",
                    if self.doc.shred_confirmed { "armed" } else { "locked" },
                );
            }
            UiTarget::ShredUnlinkCb => {
                self.doc.shred_unlink_after = !self.doc.shred_unlink_after;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SHRED_UNLINK_CB,
                    "shred.unlink",
                    "toggle",
                    if self.doc.shred_unlink_after { "on" } else { "off" },
                );
            }
            UiTarget::ShredVerifyCb => {
                self.doc.shred_verify_pass3 = !self.doc.shred_verify_pass3;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SHRED_VERIFY_CB,
                    "shred.verify_p3",
                    "toggle",
                    if self.doc.shred_verify_pass3 { "on" } else { "off" },
                );
            }
            UiTarget::StageShredBtn => {
                let _ = self.doc.stage_shred_test_file(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_STAGE_SHRED, "shred.stage", "/home/shred_target.tmp", "click");
            }
            UiTarget::ExecShredBtn => {
                let _ = self.doc.execute_secure_shred(&mut self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_EXEC_SHRED, "shred.exec", "3-Pass Shred", "click");
            }
            UiTarget::VerifyShredBtn => {
                self.doc.verify_shredded_bytes(&self.fs);
                self.doc.sem_log.log_human(ts, semantic::NID_VERIFY_SHRED, "shred.verify", "Wiped Bytes", "click");
            }
            UiTarget::DisarmShredBtn => {
                self.doc.shred_confirmed = false;
                self.doc.status = String::from("Shredder safety guard disarmed");
                self.doc.sem_log.log_human(ts, semantic::NID_DISARM_SHRED, "shred.disarm", "Safety Guard", "locked");
            }
            UiTarget::AuditFilter(i) => {
                self.doc.audit_filter = AuditFilter::from_index(i);
                self.doc.audit_scroll = 0;
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_AUDIT_FILTER_BASE + i as u32,
                    "audit.filter",
                    self.doc.audit_filter.label(),
                    "select",
                );
            }
            UiTarget::AuditPrev => {
                self.doc.audit_scroll = self.doc.audit_scroll.saturating_sub(VISIBLE_AUDIT_ROWS);
                self.doc.sem_log.log_human(ts, semantic::NID_AUDIT_PREV, "audit.scroll", "prev", "ok");
            }
            UiTarget::AuditNext => {
                let total = self.doc.filtered_audit_indices().len();
                if self.doc.audit_scroll + VISIBLE_AUDIT_ROWS < total {
                    self.doc.audit_scroll += VISIBLE_AUDIT_ROWS;
                }
                self.doc.sem_log.log_human(ts, semantic::NID_AUDIT_NEXT, "audit.scroll", "next", "ok");
            }
            UiTarget::AuditClear => {
                self.doc.clear_audit_log();
                self.doc.sem_log.log_human(ts, semantic::NID_AUDIT_CLEAR, "audit.clear", "Activity Log", "click");
            }
            UiTarget::AuditRow(row) => {
                let list = self.doc.filtered_audit_indices();
                if let Some(&idx) = list.get(self.doc.audit_scroll + row) {
                    let e = &self.doc.audit_log[idx];
                    self.doc.selected_audit_seq = e.seq;
                    let target_s = e.target.clone();
                    let seq = e.seq;
                    self.doc.status =
                        format!("#{} [{}] {} — {}", e.seq, e.category.tag(), e.target, e.detail);
                    self.doc.sem_log.log_human(
                        ts,
                        semantic::NID_AUDIT_ROW_BASE + row as u32,
                        "audit.select",
                        &target_s,
                        &format!("#{seq}"),
                    );
                }
            }
            UiTarget::AuditPathInput => {
                self.doc.focus = FocusField::AuditPath;
                self.doc.sem_log.log_human(ts, semantic::NID_AUDIT_PATH, "focus", "Audit Path", "edit");
            }
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input_ch: u32) -> bool {
        let ts = now_ms();
        let ctrl = (modifiers & MOD_CTRL) != 0;

        if vk == VK_ESCAPE {
            self.doc.focus = FocusField::None;
            return true;
        }
        if vk == VK_TAB {
            self.doc.focus = match (self.doc.active_tab, self.doc.focus) {
                (Tab::EncryptDecrypt, FocusField::Passphrase) => FocusField::ConfirmPassphrase,
                (Tab::EncryptDecrypt, FocusField::ConfirmPassphrase) => FocusField::TargetPath,
                (Tab::EncryptDecrypt, _) => FocusField::Passphrase,
                (Tab::HashSign, FocusField::ExpectedHash) => FocusField::HmacKey,
                (Tab::HashSign, _) => FocusField::ExpectedHash,
                (Tab::ShredAudit, FocusField::AuditPath) => FocusField::TargetPath,
                (Tab::ShredAudit, _) => FocusField::AuditPath,
            };
            return true;
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, modifiers) {
                match b.to_ascii_lowercase() {
                    b'1' => {
                        self.doc.active_tab = Tab::EncryptDecrypt;
                        self.doc.focus = FocusField::None;
                        self.doc.sem_log.log_human(ts, semantic::NID_TAB_ENC, "shortcut", "Ctrl+1", "Encrypt/Decrypt");
                        return true;
                    }
                    b'2' => {
                        self.doc.active_tab = Tab::HashSign;
                        self.doc.focus = FocusField::None;
                        self.doc.sem_log.log_human(ts, semantic::NID_TAB_HASH, "shortcut", "Ctrl+2", "Hash & Sign");
                        return true;
                    }
                    b'3' => {
                        self.doc.active_tab = Tab::ShredAudit;
                        self.doc.focus = FocusField::None;
                        self.doc.sem_log.log_human(ts, semantic::NID_TAB_SHRED, "shortcut", "Ctrl+3", "Shred & Audit");
                        return true;
                    }
                    b'e' if self.doc.active_tab == Tab::EncryptDecrypt => {
                        let _ = self.doc.encrypt_selected(&mut self.fs);
                        self.doc.sem_log.log_human(ts, semantic::NID_ENCRYPT_BTN, "shortcut", "Ctrl+E", "encrypt");
                        return true;
                    }
                    b'd' if self.doc.active_tab == Tab::EncryptDecrypt => {
                        let _ = self.doc.decrypt_selected(&mut self.fs);
                        self.doc.sem_log.log_human(ts, semantic::NID_DECRYPT_BTN, "shortcut", "Ctrl+D", "decrypt");
                        return true;
                    }
                    b'l' => {
                        self.doc.zeroize_all_secrets();
                        self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_CLEAR_KEYS, "shortcut", "Ctrl+L zeroize");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_RETURN {
            match self.doc.focus {
                FocusField::TargetPath => {
                    let _ = self.doc.open_target_path(&self.fs);
                    self.doc.sem_log.log_human(ts, semantic::NID_TARGET_PATH, "path.open", "Enter", "ran");
                    return true;
                }
                FocusField::ExpectedHash => {
                    self.doc.compare_expected_hash();
                    self.doc.sem_log.log_human(ts, semantic::NID_EXPECTED_HASH, "hash.compare", "Enter", self.doc.compare_status.badge());
                    return true;
                }
                FocusField::AuditPath => {
                    let _ = self.doc.export_audit_report(&mut self.fs);
                    self.doc.sem_log.log_human(ts, semantic::NID_AUDIT_PATH, "audit.export", "Enter", "ran");
                    return true;
                }
                FocusField::Passphrase | FocusField::ConfirmPassphrase => {
                    if self.doc.selected_item().map(|i| i.is_encrypted()).unwrap_or(false) {
                        let _ = self.doc.decrypt_selected(&mut self.fs);
                    } else {
                        let _ = self.doc.encrypt_selected(&mut self.fs);
                    }
                    self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_PASSPHRASE, "pass.submit", "Enter");
                    return true;
                }
                FocusField::HmacKey => {
                    let _ = self.doc.sign_selected_hmac(&mut self.fs);
                    self.doc.sem_log.log_secret(ts, LogActor::Human, semantic::NID_HMAC_KEY, "hmac.submit", "Enter");
                    return true;
                }
                _ => return false,
            }
        }

        if vk == VK_BACK {
            match self.doc.focus {
                FocusField::Passphrase | FocusField::ConfirmPassphrase | FocusField::HmacKey => {
                    return self.doc.pop_secret_char(self.doc.focus);
                }
                FocusField::FileFilter => {
                    let changed = self.doc.file_filter.pop().is_some();
                    self.doc.file_scroll = 0;
                    return changed;
                }
                FocusField::TargetPath => return self.doc.target_path_input.pop().is_some(),
                FocusField::ExpectedHash => {
                    let changed = self.doc.expected_hash_input.pop().is_some();
                    if changed {
                        self.doc.compare_status = CompareStatus::Idle;
                    }
                    return changed;
                }
                FocusField::AuditPath => return self.doc.audit_path_input.pop().is_some(),
                FocusField::None => return false,
            }
        }

        // Character input
        let ch_opt = char::from_u32(input_ch)
            .filter(|ch| !ch.is_control())
            .or_else(|| vk_to_ascii(vk, modifiers).map(|b| b as char).filter(|c| !c.is_control()));

        if let Some(ch) = ch_opt {
            match self.doc.focus {
                FocusField::Passphrase | FocusField::ConfirmPassphrase | FocusField::HmacKey => {
                    return self.doc.push_secret_char(self.doc.focus, ch);
                }
                FocusField::FileFilter => {
                    if self.doc.file_filter.len() < 48 {
                        self.doc.file_filter.push(ch);
                        self.doc.file_scroll = 0;
                        return true;
                    }
                }
                FocusField::TargetPath => {
                    if self.doc.target_path_input.len() < 96 {
                        self.doc.target_path_input.push(ch);
                        return true;
                    }
                }
                FocusField::ExpectedHash => {
                    if self.doc.expected_hash_input.len() < 96 {
                        self.doc.expected_hash_input.push(ch);
                        self.doc.compare_status = CompareStatus::Idle;
                        return true;
                    }
                }
                FocusField::AuditPath => {
                    if self.doc.audit_path_input.len() < 96 {
                        self.doc.audit_path_input.push(ch);
                        return true;
                    }
                }
                FocusField::None => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let hit = layout::hit_ui(
            x,
            y,
            self.doc.active_tab,
            self.doc.visible_file_count(),
            self.doc.visible_audit_count(),
        );
        match hit {
            Some(
                UiTarget::FilterInput
                | UiTarget::TargetPathInput
                | UiTarget::PassphraseInput
                | UiTarget::ConfirmInput
                | UiTarget::ExpectedHashInput
                | UiTarget::HmacKeyInput
                | UiTarget::AuditPathInput,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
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
        "FileCrypt",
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
        let mut publish_sem = false;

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
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("filecrypt"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        now_ms(),
                        Some(&pre_tree),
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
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
                            let hit = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.active_tab,
                                app.doc.visible_file_count(),
                                app.doc.visible_audit_count(),
                            );
                            if let Some(target) = hit {
                                app.handle_click(target);
                            } else {
                                app.doc.focus = FocusField::None;
                            }
                            redraw = true;
                            publish_sem = true;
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
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                app.doc.active_tab,
                                app.doc.visible_file_count(),
                                app.doc.visible_audit_count(),
                            );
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
                        let ts = now_ms();
                        if SIDEBAR_RECT.contains_point(p.x, p.y) {
                            let total = app.doc.filtered_item_indices().len();
                            if p.wheel > 0 {
                                app.doc.file_scroll = app.doc.file_scroll.saturating_sub(1);
                            } else if p.wheel < 0 && app.doc.file_scroll + VISIBLE_FILE_ROWS < total {
                                app.doc.file_scroll += 1;
                            }
                            app.doc.sem_log.log_human(
                                ts,
                                semantic::NID_FILE_LIST,
                                "scroll",
                                "Workspace File List",
                                &format!("offset={}", app.doc.file_scroll),
                            );
                            redraw = true;
                            publish_sem = true;
                        } else if app.doc.active_tab == Tab::ShredAudit
                            && AUDIT_CARD.contains_point(p.x, p.y)
                        {
                            let total = app.doc.filtered_audit_indices().len();
                            if p.wheel > 0 {
                                app.doc.audit_scroll = app.doc.audit_scroll.saturating_sub(1);
                            } else if p.wheel < 0 && app.doc.audit_scroll + VISIBLE_AUDIT_ROWS < total
                            {
                                app.doc.audit_scroll += 1;
                            }
                            app.doc.sem_log.log_human(
                                ts,
                                semantic::NID_AUDIT_LIST,
                                "scroll",
                                "Cryptographic Audit Log",
                                &format!("offset={}", app.doc.audit_scroll),
                            );
                            redraw = true;
                            publish_sem = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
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
