//! TotpGuard — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//!
//! - Pure integer Rust (`#![deny(clippy::float_arithmetic)]`)
//! - Heap-boxed `App` for 64 KiB bare-metal user stack safety
//! - Dark-glass security vault aesthetic using `desktop_theme().palette()`
//! - Exact `uitk::fonts::text_width` truncation with `"..."` (ZERO overflow/clipping)
//! - Masked `********` rendering for Base32 Secret & Vault Master Passphrase fields
//! - Pure-integer anti-aliased circular countdown ring & crisp Reed-Solomon QR renderer

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::crypto::zeroize_string;
use crate::layout::{
    self, UiTarget, CENTER_COL_RECT, LEFT_COL_RECT, RIGHT_COL_RECT, RING_RADIUS, STATUS_RECT,
    TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{FilterCategory, FocusField, VaultDoc, VISIBLE_ACCOUNTS};
use crate::otp::{Category, HashAlgo, OtpType};
use crate::semantic::{
    self, NID_ACCOUNT_BASE, NID_ACCOUNT_LIST, NID_ADD_ACCOUNT, NID_ALGO_SHA1, NID_ALGO_SHA256,
    NID_CAT_ALL, NID_CAT_CLOUD, NID_CAT_PERSONAL, NID_CAT_WORK, NID_CLEAR_FORM, NID_CLEAR_SEARCH,
    NID_COPY_CODE, NID_COUNTER_OR_NEXT, NID_DEL_ACCOUNT, NID_DIGITS_6, NID_DIGITS_8,
    NID_DUP_ACCOUNT, NID_EDIT_ACCOUNT, NID_EDIT_ISSUER, NID_EDIT_SECRET, NID_EXPORT_JSON,
    NID_FORM_CAT_CLOUD, NID_FORM_CAT_PERSONAL, NID_FORM_CAT_WORK, NID_GEN_SEED, NID_IMPORT_URI,
    NID_LIST_NEXT, NID_LIST_PREV, NID_LIVE_CLOCK, NID_LOAD_VAULT, NID_LOCK_UNLOCK, NID_NEW_FORM,
    NID_PASS_INPUT, NID_PERIOD_30, NID_PERIOD_60, NID_REDO, NID_SAVE_VAULT, NID_SEARCH_INPUT,
    NID_SHOW_QR, NID_STEP_10S, NID_STEP_30S, NID_TYPE_HOTP, NID_TYPE_TOTP, NID_UNDO,
    NID_UNLOCK_MAIN, NID_UPDATE_ACCOUNT,
};

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Pure-integer lookup table for `round(atan(i/16) * 1800 / pi)` in tenths of a degree (`0..=450`).
const ATAN16_DEG10: [i32; 17] = [
    0, 36, 71, 106, 140, 174, 206, 236, 266, 294, 320, 345, 369, 391, 412, 432, 450,
];

/// Compute first-octant angle (`0 <= num <= den`, `den > 0`) in tenths of a degree (`0..=450`).
#[inline]
fn atan_octant_deg10(num: i32, den: i32) -> i32 {
    if den <= 0 || num <= 0 {
        return 0;
    }
    if num >= den {
        return 450;
    }
    let scaled = (num * 16 * 256) / den; // fixed 8.8 index in 0..=4096
    let idx = ((scaled >> 8) as usize).min(15);
    let frac = scaled & 255;
    let a = ATAN16_DEG10[idx];
    let b = ATAN16_DEG10[idx + 1];
    a + (((b - a) * frac) >> 8)
}

/// Compute clockwise angle from 12 o'clock (`(0, -1)`) in tenths of a degree `0..3600` (pure integer).
#[inline]
fn clockwise_deg10_from_top(dx: i32, dy: i32) -> i32 {
    let x = dx;
    let y = -dy; // +y points upward (12 o'clock)
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = x.abs();
    let ay = y.abs();
    if x >= 0 && y >= 0 {
        // Quadrant 0: 0..=900
        if ax <= ay {
            atan_octant_deg10(ax, ay)
        } else {
            900 - atan_octant_deg10(ay, ax)
        }
    } else if x >= 0 && y < 0 {
        // Quadrant 1: 900..=1800
        if ay <= ax {
            900 + atan_octant_deg10(ay, ax)
        } else {
            1800 - atan_octant_deg10(ax, ay)
        }
    } else if x < 0 && y <= 0 {
        // Quadrant 2: 1800..=2700
        if ax <= ay {
            1800 + atan_octant_deg10(ax, ay)
        } else {
            2700 - atan_octant_deg10(ay, ax)
        }
    } else {
        // Quadrant 3: 2700..=3600
        if ay <= ax {
            2700 + atan_octant_deg10(ay, ax)
        } else {
            3600 - atan_octant_deg10(ax, ay)
        }
    }
}

/// Measure `text` with `uitk::fonts::text_width` and truncate cleanly with `"..."` to fit `max_w`.
fn truncate_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::from(".");
    }
    let budget = max_w - ell_w;
    let mut best_end = 0usize;
    for (idx, ch) in text.char_indices() {
        let end = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &text[..end]) <= budget {
            best_end = end;
        } else {
            break;
        }
    }
    let mut out = String::from(&text[..best_end]);
    out.push_str(ell);
    out
}

/// Build masked `********` display text for secret/passphrase fields (NEVER returns raw characters).
fn masked_stars(byte_len: usize) -> String {
    let n = byte_len.min(20);
    let mut out = String::with_capacity(n);
    for _ in 0..n {
        out.push('*');
    }
    out
}

fn category_accent(cat: Category) -> Color {
    match cat {
        Category::Work => Color::rgb(56, 189, 248),     // Sky blue
        Category::Cloud => Color::rgb(52, 211, 153),    // Emerald
        Category::Personal => Color::rgb(192, 132, 252), // Violet
    }
}

pub struct App {
    doc: VaultDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_tick_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let now = syscall::clock_ns();
        let ts = now / 1_000_000;
        let mut doc = VaultDoc::new();
        let detail = format!("accounts={} locked={}", doc.accounts.len(), doc.locked);
        doc.log_lifecycle(ts, LogActor::App, "app.start", &detail);
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_tick_ns: now.saturating_add(1_000_000_000),
            semantic_hash: 0,
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc
            .log_lifecycle(now_ms(), LogActor::Human, "app.exit", reason);
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn reset_clock_timer(&mut self) {
        self.next_tick_ns = syscall::clock_ns().saturating_add(1_000_000_000);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_click(&mut self, target: UiTarget, client: &mut GuiClient) {
        let mix = syscall::clock_ns();
        let ts = mix / 1_000_000;
        self.doc.set_clock_ms(ts);
        match target {
            UiTarget::SaveVault => {
                if let Err(e) = self.doc.save_vault_to_fs(&mut self.fs, mix) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_SAVE_VAULT, "ui.save_vault", "Vault", "encrypted");
            }
            UiTarget::LoadVault => {
                if let Err(e) = self.doc.load_vault_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_LOAD_VAULT, "ui.load_vault", "Vault", "load");
            }
            UiTarget::ExportJson => {
                if let Err(e) = self.doc.export_redacted_inventory_to_fs(&mut self.fs) {
                    self.doc.status = format!("Export failed: {e}");
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_EXPORT_JSON,
                    "ui.export_redacted",
                    "Inventory",
                    "0 secrets",
                );
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_UNDO, "ui.undo", "Vault", &self.doc.status);
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_REDO, "ui.redo", "Vault", &self.doc.status);
            }
            UiTarget::LiveClock => {
                self.doc.toggle_live_clock();
                if self.doc.live_clock {
                    self.reset_clock_timer();
                }
                self.doc.sem_log.log_human(
                    ts,
                    NID_LIVE_CLOCK,
                    "ui.clock_live",
                    "TOTP Clock",
                    if self.doc.live_clock { "on" } else { "off" },
                );
            }
            UiTarget::Step10s => {
                self.doc.step_clock_secs(10);
                self.doc
                    .sem_log
                    .log_human(ts, NID_STEP_10S, "ui.clock_step", "TOTP Clock", "+10s");
            }
            UiTarget::Step30s => {
                self.doc.step_clock_secs(30);
                self.doc
                    .sem_log
                    .log_human(ts, NID_STEP_30S, "ui.clock_step", "TOTP Clock", "+30s");
            }
            UiTarget::PassInput => {
                self.doc.focus = FocusField::Passphrase;
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_PASS_INPUT,
                    "ui.focus_secret",
                    "Vault Master Passphrase",
                );
            }
            UiTarget::LockUnlock => {
                if self.doc.locked {
                    let _ = self.doc.unlock_vault();
                    self.doc.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        NID_LOCK_UNLOCK,
                        "ui.unlock",
                        "Vault",
                    );
                } else {
                    self.doc.lock_vault(mix);
                    self.doc.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        NID_LOCK_UNLOCK,
                        "ui.lock",
                        "Vault",
                    );
                }
            }
            UiTarget::UnlockMain => {
                let _ = self.doc.unlock_vault();
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_UNLOCK_MAIN,
                    "ui.unlock",
                    "Vault",
                );
            }
            UiTarget::SearchInput => {
                self.doc.focus = FocusField::Search;
                self.doc
                    .sem_log
                    .log_human(ts, NID_SEARCH_INPUT, "ui.focus", "Search", "active");
            }
            UiTarget::ClearSearch => {
                self.doc.clear_search();
                self.doc
                    .sem_log
                    .log_human(ts, NID_CLEAR_SEARCH, "ui.search_clear", "Search", "cleared");
            }
            UiTarget::CatAll => {
                self.doc.set_filter_cat(FilterCategory::All);
                self.doc
                    .sem_log
                    .log_human(ts, NID_CAT_ALL, "ui.filter", "Category", "All");
            }
            UiTarget::CatWork => {
                self.doc.set_filter_cat(FilterCategory::Work);
                self.doc
                    .sem_log
                    .log_human(ts, NID_CAT_WORK, "ui.filter", "Category", "Work");
            }
            UiTarget::CatCloud => {
                self.doc.set_filter_cat(FilterCategory::Cloud);
                self.doc
                    .sem_log
                    .log_human(ts, NID_CAT_CLOUD, "ui.filter", "Category", "Cloud");
            }
            UiTarget::CatPersonal => {
                self.doc.set_filter_cat(FilterCategory::Personal);
                self.doc
                    .sem_log
                    .log_human(ts, NID_CAT_PERSONAL, "ui.filter", "Category", "Personal");
            }
            UiTarget::AccountRow(r) => {
                self.doc.focus = FocusField::None;
                self.doc.select_visible_row(r);
                let iss = self
                    .doc
                    .selected_account()
                    .map(|a| a.issuer.clone())
                    .unwrap_or_default();
                self.doc.sem_log.log_human(
                    ts,
                    NID_ACCOUNT_BASE + r as u32,
                    "ui.select",
                    &iss,
                    "account",
                );
            }
            UiTarget::ListPrev => {
                self.doc.scroll_list(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LIST_PREV,
                    "ui.scroll",
                    "Accounts",
                    &format!("offset={}", self.doc.list_scroll),
                );
            }
            UiTarget::ListNext => {
                self.doc.scroll_list(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LIST_NEXT,
                    "ui.scroll",
                    "Accounts",
                    &format!("offset={}", self.doc.list_scroll),
                );
            }
            UiTarget::NewForm => {
                self.doc.prepare_new_form();
                self.doc
                    .sem_log
                    .log_human(ts, NID_NEW_FORM, "ui.form_new", "Account Form", "cleared");
            }
            UiTarget::ClearForm => {
                self.doc.prepare_new_form();
                self.doc
                    .sem_log
                    .log_human(ts, NID_CLEAR_FORM, "ui.form_clear", "Account Form", "cleared");
            }
            UiTarget::DupAccount => {
                self.doc.duplicate_selected();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DUP_ACCOUNT, "ui.account_dup", "Account", "duplicated");
            }
            UiTarget::DelAccount => {
                self.doc.delete_selected();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DEL_ACCOUNT, "ui.account_del", "Account", "deleted");
            }
            UiTarget::CopyCode => {
                if let Some(code) = self.doc.copy_selected_code() {
                    let _ = client.clipboard_set_text(&code);
                }
                self.doc
                    .sem_log
                    .log_human(ts, NID_COPY_CODE, "ui.copy_code", "2FA Code", "copied");
            }
            UiTarget::CounterOrNext => {
                self.doc.increment_hotp_or_step();
                self.doc.sem_log.log_human(
                    ts,
                    NID_COUNTER_OR_NEXT,
                    "ui.step_or_hotp",
                    "2FA Token",
                    &self.doc.status,
                );
            }
            UiTarget::ShowQr => {
                self.doc.toggle_show_qr();
                self.doc.sem_log.log_human(
                    ts,
                    NID_SHOW_QR,
                    "ui.toggle_qr",
                    "QR Preview",
                    if self.doc.show_qr { "shown" } else { "hidden" },
                );
            }
            UiTarget::EditIssuer => {
                self.doc.focus = FocusField::Issuer;
                self.doc
                    .sem_log
                    .log_human(ts, NID_EDIT_ISSUER, "ui.focus", "Issuer", "editing");
            }
            UiTarget::EditAccount => {
                self.doc.focus = FocusField::Account;
                self.doc
                    .sem_log
                    .log_human(ts, NID_EDIT_ACCOUNT, "ui.focus", "Account", "editing");
            }
            UiTarget::EditSecret => {
                self.doc.focus = FocusField::Secret;
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_EDIT_SECRET,
                    "ui.focus_secret",
                    "Base32 Secret",
                );
            }
            UiTarget::GenSeed => {
                self.doc.generate_fresh_seed(mix);
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_GEN_SEED,
                    "ui.seed_gen",
                    "Base32 Secret",
                );
            }
            UiTarget::ImportUri => {
                let _ = self.doc.import_otpauth_from_secret_field();
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_IMPORT_URI,
                    "ui.import_uri",
                    "otpauth URI",
                );
            }
            UiTarget::TypeTotp => {
                self.doc.form_type = OtpType::Totp;
                self.doc
                    .sem_log
                    .log_human(ts, NID_TYPE_TOTP, "ui.form_type", "Type", "TOTP");
            }
            UiTarget::TypeHotp => {
                self.doc.form_type = OtpType::Hotp;
                self.doc
                    .sem_log
                    .log_human(ts, NID_TYPE_HOTP, "ui.form_type", "Type", "HOTP");
            }
            UiTarget::AlgoSha1 => {
                self.doc.form_algo = HashAlgo::Sha1;
                self.doc
                    .sem_log
                    .log_human(ts, NID_ALGO_SHA1, "ui.form_algo", "Algo", "SHA1");
            }
            UiTarget::AlgoSha256 => {
                self.doc.form_algo = HashAlgo::Sha256;
                self.doc
                    .sem_log
                    .log_human(ts, NID_ALGO_SHA256, "ui.form_algo", "Algo", "SHA256");
            }
            UiTarget::Digits6 => {
                self.doc.form_digits = 6;
                self.doc
                    .sem_log
                    .log_human(ts, NID_DIGITS_6, "ui.form_digits", "Digits", "6");
            }
            UiTarget::Digits8 => {
                self.doc.form_digits = 8;
                self.doc
                    .sem_log
                    .log_human(ts, NID_DIGITS_8, "ui.form_digits", "Digits", "8");
            }
            UiTarget::Period30 => {
                self.doc.form_period = 30;
                self.doc
                    .sem_log
                    .log_human(ts, NID_PERIOD_30, "ui.form_period", "Period", "30s");
            }
            UiTarget::Period60 => {
                self.doc.form_period = 60;
                self.doc
                    .sem_log
                    .log_human(ts, NID_PERIOD_60, "ui.form_period", "Period", "60s");
            }
            UiTarget::FormCatWork => {
                self.doc.form_category = Category::Work;
                self.doc
                    .sem_log
                    .log_human(ts, NID_FORM_CAT_WORK, "ui.form_cat", "Category", "Work");
            }
            UiTarget::FormCatCloud => {
                self.doc.form_category = Category::Cloud;
                self.doc
                    .sem_log
                    .log_human(ts, NID_FORM_CAT_CLOUD, "ui.form_cat", "Category", "Cloud");
            }
            UiTarget::FormCatPersonal => {
                self.doc.form_category = Category::Personal;
                self.doc.sem_log.log_human(
                    ts,
                    NID_FORM_CAT_PERSONAL,
                    "ui.form_cat",
                    "Category",
                    "Personal",
                );
            }
            UiTarget::AddAccount => {
                let _ = self.doc.add_account_from_form(mix);
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_ADD_ACCOUNT,
                    "ui.account_add",
                    "Account",
                );
            }
            UiTarget::UpdateAccount => {
                let _ = self.doc.update_selected_from_form();
                self.doc.sem_log.log_secret(
                    ts,
                    LogActor::Human,
                    NID_UPDATE_ACCOUNT,
                    "ui.account_update",
                    "Account",
                );
            }
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, input: u32, client: &mut GuiClient) -> bool {
        let ctrl = (modifiers & MOD_CTRL) != 0;
        let mix = syscall::clock_ns();
        let ts = mix / 1_000_000;
        self.doc.set_clock_ms(ts);

        if vk == VK_ESCAPE {
            self.doc.focus = FocusField::None;
            self.doc.hide_qr();
            self.doc
                .sem_log
                .log_human(ts, NID_SHOW_QR, "ui.key_esc", "Vault", "clear_focus_qr");
            return true;
        }

        if ctrl {
            if let Some(ch) = vk_to_ascii(vk, 0) {
                match ch.to_ascii_lowercase() {
                    b'l' => {
                        if self.doc.locked {
                            let _ = self.doc.unlock_vault();
                            self.doc.sem_log.log_secret(ts, LogActor::Human, NID_LOCK_UNLOCK, "ui.key_unlock", "Vault");
                        } else {
                            self.doc.lock_vault(mix);
                            self.doc.sem_log.log_secret(ts, LogActor::Human, NID_LOCK_UNLOCK, "ui.key_lock", "Vault");
                        }
                        return true;
                    }
                    b's' if !self.doc.locked => {
                        if let Err(e) = self.doc.save_vault_to_fs(&mut self.fs, mix) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_SAVE_VAULT, "ui.key_save", "Vault", "encrypted");
                        return true;
                    }
                    b'z' if !self.doc.locked => {
                        self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "ui.key_undo", "Vault", "undo");
                        return true;
                    }
                    b'y' if !self.doc.locked => {
                        self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "ui.key_redo", "Vault", "redo");
                        return true;
                    }
                    b'c' if !self.doc.locked && self.doc.focus == FocusField::None => {
                        if let Some(code) = self.doc.copy_selected_code() {
                            let _ = client.clipboard_set_text(&code);
                        }
                        self.doc.sem_log.log_human(ts, NID_COPY_CODE, "ui.key_copy", "2FA Code", "copied");
                        return true;
                    }
                    _ => {}
                }
            }
        }

        // Handle active text/password input focus
        if self.doc.focus != FocusField::None {
            if vk == VK_TAB {
                self.doc.focus = if self.doc.locked {
                    FocusField::Passphrase
                } else {
                    match self.doc.focus {
                        FocusField::Passphrase => FocusField::Search,
                        FocusField::Search => FocusField::Issuer,
                        FocusField::Issuer => FocusField::Account,
                        FocusField::Account => FocusField::Secret,
                        FocusField::Secret => FocusField::Passphrase,
                        FocusField::None => FocusField::Search,
                    }
                };
                return true;
            }
            if vk == VK_RETURN {
                match self.doc.focus {
                    FocusField::Passphrase => {
                        if self.doc.locked {
                            let _ = self.doc.unlock_vault();
                        } else {
                            self.doc.lock_vault(mix);
                        }
                    }
                    FocusField::Secret => {
                        if self.doc.form_secret_input.trim().starts_with("otpauth://") {
                            let _ = self.doc.import_otpauth_from_secret_field();
                        } else {
                            let _ = self.doc.add_account_from_form(mix);
                        }
                    }
                    FocusField::Issuer | FocusField::Account => {
                        let _ = self.doc.update_selected_from_form();
                    }
                    FocusField::Search | FocusField::None => {
                        self.doc.focus = FocusField::None;
                    }
                }
                return true;
            }
            if vk == VK_BACK {
                match self.doc.focus {
                    FocusField::Passphrase => {
                        self.doc.passphrase_input.pop();
                        if self.doc.passphrase_input.is_empty() {
                            zeroize_string(&mut self.doc.passphrase_input);
                        }
                    }
                    FocusField::Search => {
                        let mut q = self.doc.search_query.clone();
                        q.pop();
                        self.doc.set_search_query(&q);
                    }
                    FocusField::Issuer => {
                        self.doc.form_issuer.pop();
                    }
                    FocusField::Account => {
                        self.doc.form_account.pop();
                    }
                    FocusField::Secret => {
                        self.doc.form_secret_input.pop();
                        if self.doc.form_secret_input.is_empty() {
                            zeroize_string(&mut self.doc.form_secret_input);
                        }
                    }
                    FocusField::None => {}
                }
                return true;
            }

            let ch_opt = if input >= 0x20 && input != 0x7F {
                char::from_u32(input)
            } else {
                vk_to_ascii(vk, modifiers).map(|b| b as char)
            };
            if let Some(ch) = ch_opt {
                if !ch.is_control() {
                    match self.doc.focus {
                        FocusField::Passphrase => {
                            if self.doc.passphrase_input.len() < 64 {
                                self.doc.passphrase_input.push(ch);
                            }
                            self.doc.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                NID_PASS_INPUT,
                                "ui.secret_input",
                                "Vault Master Passphrase",
                            );
                        }
                        FocusField::Search => {
                            if self.doc.search_query.len() < 48 {
                                let mut q = self.doc.search_query.clone();
                                q.push(ch);
                                self.doc.set_search_query(&q);
                            }
                        }
                        FocusField::Issuer => {
                            if self.doc.form_issuer.len() < 40 {
                                self.doc.form_issuer.push(ch);
                            }
                        }
                        FocusField::Account => {
                            if self.doc.form_account.len() < 48 {
                                self.doc.form_account.push(ch);
                            }
                        }
                        FocusField::Secret => {
                            if self.doc.form_secret_input.len() < 220 {
                                self.doc.form_secret_input.push(ch);
                            }
                            self.doc.sem_log.log_secret(
                                ts,
                                LogActor::Human,
                                NID_EDIT_SECRET,
                                "ui.secret_input",
                                "Base32 Secret",
                            );
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
            }
            return false;
        }

        if self.doc.locked {
            if vk == VK_RETURN {
                let _ = self.doc.unlock_vault();
                return true;
            }
            return false;
        }

        match vk {
            VK_UP => {
                self.doc.select_relative(-1);
                true
            }
            VK_DOWN => {
                self.doc.select_relative(1);
                true
            }
            VK_SPACE => {
                self.doc.toggle_live_clock();
                if self.doc.live_clock {
                    self.reset_clock_timer();
                }
                true
            }
            _ => false,
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis = self.doc.visible_account_indices().len();
        match layout::hit_ui(x, y, self.doc.locked, vis) {
            Some(
                UiTarget::PassInput
                | UiTarget::SearchInput
                | UiTarget::EditIssuer
                | UiTarget::EditAccount
                | UiTarget::EditSecret,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.locked {
            "TotpGuard - Offline 2FA Authenticator [LOCKED]"
        } else {
            "TotpGuard - Offline 2FA Authenticator Vault"
        };
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            title,
            win.active,
            true,
            appearance,
        );

        // Dark-glass vault backdrop
        surf.fill_rect(
            Rect::new(0, layout::TITLEBAR_H, WIN_W, WIN_H - 26),
            c(p.inset),
        );

        self.draw_toolbar(&mut surf, p);
        if self.doc.locked {
            self.draw_locked_overlay(&mut surf, p);
        } else {
            self.draw_left_column(&mut surf, p);
            self.draw_center_column(&mut surf, p);
            self.draw_right_column(&mut surf, p);
        }
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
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
        let bg = if !enabled {
            c(p.inset)
        } else if active {
            c(p.selection)
        } else if hovered {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if !enabled {
            c(p.line)
        } else if active || hovered {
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
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let fitted = truncate_text(Weight::Regular, 12, label, rect.width() - 8);
        let tw = fonts::text_width(Weight::Regular, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, tx, ty, &fitted, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_button(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg_base: Color,
        border_col: Color,
        enabled: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if !enabled {
            c(p.inset)
        } else if hovered {
            Color::rgb(
                bg_base.r.saturating_add(18),
                bg_base.g.saturating_add(18),
                bg_base.b.saturating_add(18),
            )
        } else {
            bg_base
        };
        let ink = if enabled {
            Color::rgb(255, 255, 255)
        } else {
            c(p.muted)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, if enabled { border_col } else { c(p.line) });
        let fitted = truncate_text(Weight::Bold, 12, label, rect.width() - 10);
        let tw = fonts::text_width(Weight::Bold, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, &fitted, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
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
            if is_secret {
                Color::rgb(52, 211, 153)
            } else {
                c(p.accent)
            }
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let inner_w = rect.width() - 14;
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        let clip = Rect::new(rect.left + 6, rect.top, rect.right - 6, rect.bottom);

        if display_text.is_empty() {
            let ph = truncate_text(Weight::Regular, 12, placeholder, inner_w);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, rect.left + 7, ty, &ph, c(p.muted), clip);
        } else {
            let shown = truncate_text(Weight::Regular, 12, display_text, inner_w);
            let ink = if is_secret { Color::rgb(52, 211, 153) } else { c(p.text) };
            let end_x = fonts::draw_text(surf, &self.font, Weight::Regular, 12, rect.left + 7, ty, &shown, ink, clip);
            if focused && end_x + 2 < rect.right - 4 {
                surf.fill_rect(Rect::from_xywh(end_x + 1, rect.top + 5, 2, rect.height() - 10), border);
            }
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        let unlocked = !self.doc.locked;
        self.draw_pill(surf, layout::save_vault_rect(), "Save Vault", false, unlocked, self.hover == Some(UiTarget::SaveVault), p);
        self.draw_pill(surf, layout::load_vault_rect(), "Load Vault", false, true, self.hover == Some(UiTarget::LoadVault), p);
        self.draw_pill(surf, layout::export_json_rect(), "Export JSON", false, unlocked, self.hover == Some(UiTarget::ExportJson), p);

        surf.fill_rect(Rect::from_xywh(257, 40, 1, 20), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(369, 40, 1, 20), c(p.line));
        self.draw_pill(
            surf,
            layout::live_clock_rect(),
            if self.doc.live_clock { "Live: ON" } else { "Live: OFF" },
            self.doc.live_clock,
            unlocked,
            self.hover == Some(UiTarget::LiveClock),
            p,
        );
        self.draw_pill(surf, layout::step_10s_rect(), "+10s", false, unlocked, self.hover == Some(UiTarget::Step10s), p);
        self.draw_pill(surf, layout::step_30s_rect(), "+30s", false, unlocked, self.hover == Some(UiTarget::Step30s), p);

        surf.fill_rect(Rect::from_xywh(555, 40, 1, 20), c(p.line));
        let pass_stars = masked_stars(self.doc.passphrase_input.len());
        self.draw_input_box(
            surf,
            layout::pass_input_rect(),
            &pass_stars,
            "Vault Passphrase...",
            self.doc.focus == FocusField::Passphrase,
            true,
            p,
        );

        if self.doc.locked {
            self.draw_accent_button(
                surf,
                layout::lock_unlock_rect(),
                "Unlock Vault",
                Color::rgb(16, 138, 96),
                Color::rgb(52, 211, 153),
                true,
                self.hover == Some(UiTarget::LockUnlock),
                p,
            );
        } else {
            self.draw_accent_button(
                surf,
                layout::lock_unlock_rect(),
                "Lock Vault",
                Color::rgb(175, 52, 62),
                Color::rgb(248, 113, 113),
                true,
                self.hover == Some(UiTarget::LockUnlock),
                p,
            );
        }
    }

    fn draw_locked_overlay(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let card = layout::locked_card_rect();
        surf.fill_rounded_rect(card, 12, c(p.surface));
        surf.draw_rounded_outline(card, 12, Color::rgb(52, 211, 153));

        // Vector shield padlock emblem (pure integer geometry)
        let cx = card.left + card.width() / 2;
        let cy = card.top + 66;
        surf.fill_rounded_rect(Rect::from_xywh(cx - 28, cy - 28, 56, 56), 28, Color::rgb(20, 42, 46));
        surf.draw_rounded_outline(Rect::from_xywh(cx - 28, cy - 28, 56, 56), 28, Color::rgb(52, 211, 153));
        // Shackle
        surf.draw_rounded_outline(Rect::from_xywh(cx - 10, cy - 18, 20, 20), 9, Color::rgb(52, 211, 153));
        // Lock body
        surf.fill_rounded_rect(Rect::from_xywh(cx - 14, cy - 4, 28, 20), 4, Color::rgb(52, 211, 153));
        surf.fill_rect(Rect::from_xywh(cx - 2, cy + 2, 4, 8), Color::rgb(15, 28, 32));

        let title = "TotpGuard Vault Locked";
        let tw = fonts::text_width(Weight::Bold, 20, title);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            20,
            cx - tw / 2,
            card.top + 112,
            title,
            c(p.text),
            card,
        );

        let line1 = truncate_text(
            Weight::Regular,
            14,
            "All TOTP/HOTP codes, Base32 seeds, and QR matrices are hidden.",
            card.width() - 36,
        );
        let w1 = fonts::text_width(Weight::Regular, 14, &line1);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            14,
            cx - w1 / 2,
            card.top + 148,
            &line1,
            c(p.muted),
            card,
        );

        let line2_raw = if self.doc.custom_passphrase_set {
            "Enter your master passphrase in the toolbar above to decrypt."
        } else {
            "Enter passphrase above (or leave empty for demo unlock)."
        };
        let line2 = truncate_text(Weight::Regular, 12, line2_raw, card.width() - 36);
        let w2 = fonts::text_width(Weight::Regular, 12, &line2);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            cx - w2 / 2,
            card.top + 178,
            &line2,
            Color::rgb(148, 163, 184),
            card,
        );

        let badge = "ChaCha20 + HMAC-SHA256 | Zeroized RAM";
        let bw = fonts::text_width(Weight::Bold, 12, badge);
        let brect = Rect::from_xywh(cx - (bw + 24) / 2, card.top + 206, bw + 24, 24);
        surf.fill_rounded_rect(brect, 12, Color::rgb(22, 34, 48));
        surf.draw_rounded_outline(brect, 12, c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            cx - bw / 2,
            brect.top + 4,
            badge,
            Color::rgb(52, 211, 153),
            brect,
        );

        self.draw_accent_button(
            surf,
            layout::unlock_main_rect(),
            "Unlock Vault",
            Color::rgb(16, 138, 96),
            Color::rgb(52, 211, 153),
            true,
            self.hover == Some(UiTarget::UnlockMain),
            p,
        );
    }

    fn draw_left_column(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LEFT_COL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(LEFT_COL_RECT.right - 1, LEFT_COL_RECT.top, LEFT_COL_RECT.right, LEFT_COL_RECT.bottom),
            c(p.line),
        );

        // Search input + Clear
        self.draw_input_box(
            surf,
            layout::search_input_rect(),
            &self.doc.search_query,
            "Search issuer or account...",
            self.doc.focus == FocusField::Search,
            false,
            p,
        );
        self.draw_pill(
            surf,
            layout::clear_search_rect(),
            "Clr",
            false,
            !self.doc.search_query.is_empty(),
            self.hover == Some(UiTarget::ClearSearch),
            p,
        );

        // Category filters
        self.draw_pill(surf, layout::cat_all_rect(), "All", self.doc.filter_cat == FilterCategory::All, true, self.hover == Some(UiTarget::CatAll), p);
        self.draw_pill(surf, layout::cat_work_rect(), "Work", self.doc.filter_cat == FilterCategory::Work, true, self.hover == Some(UiTarget::CatWork), p);
        self.draw_pill(surf, layout::cat_cloud_rect(), "Cloud", self.doc.filter_cat == FilterCategory::Cloud, true, self.hover == Some(UiTarget::CatCloud), p);
        self.draw_pill(surf, layout::cat_personal_rect(), "Personal", self.doc.filter_cat == FilterCategory::Personal, true, self.hover == Some(UiTarget::CatPersonal), p);

        // Visible account cards
        let filtered_total = self.doc.filtered_indices().len();
        let vis = self.doc.visible_account_indices();
        if vis.is_empty() {
            let empty_rect = Rect::from_xywh(14, 156, 268, 60);
            surf.fill_rounded_rect(empty_rect, 6, c(p.inset));
            surf.draw_rounded_outline(empty_rect, 6, c(p.line));
            let msg = truncate_text(Weight::Regular, 12, "No matching 2FA accounts", 252);
            let tw = fonts::text_width(Weight::Regular, 12, &msg);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                empty_rect.left + (empty_rect.width() - tw) / 2,
                empty_rect.top + 22,
                &msg,
                c(p.muted),
                empty_rect,
            );
        } else {
            for (row, &idx) in vis.iter().enumerate() {
                let acc = &self.doc.accounts[idx];
                let rect = layout::account_row_rect(row);
                let selected = acc.id == self.doc.selected_id;
                let hovered = self.hover == Some(UiTarget::AccountRow(row));

                let bg = if selected {
                    Color::rgb(26, 46, 68)
                } else if hovered {
                    c(p.raised)
                } else {
                    c(p.inset)
                };
                let border = if selected {
                    c(p.accent)
                } else if hovered {
                    Color::rgb(82, 108, 138)
                } else {
                    c(p.line)
                };
                surf.fill_rounded_rect(rect, 6, bg);
                surf.draw_rounded_outline(rect, 6, border);

                // Category accent strip
                let strip = Rect::from_xywh(rect.left + 1, rect.top + 6, 4, rect.height() - 12);
                surf.fill_rounded_rect(strip, 2, category_accent(acc.category));

                // Top line: Issuer (left) + badge (right)
                let badge_txt = acc.otp_type.badge();
                let bw = fonts::text_width(Weight::Bold, 12, badge_txt) + 10;
                let brect = Rect::from_xywh(rect.right - bw - 8, rect.top + 5, bw, 16);
                let badge_bg = if acc.otp_type == OtpType::Hotp {
                    Color::rgb(48, 36, 78)
                } else {
                    Color::rgb(20, 48, 44)
                };
                let badge_fg = if acc.otp_type == OtpType::Hotp {
                    Color::rgb(192, 132, 252)
                } else {
                    Color::rgb(52, 211, 153)
                };
                surf.fill_rounded_rect(brect, 4, badge_bg);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    brect.left + 5,
                    brect.top,
                    badge_txt,
                    badge_fg,
                    brect,
                );

                let max_iss_w = (brect.left - (rect.left + 12) - 6).max(20);
                let iss = truncate_text(Weight::Bold, 14, &acc.issuer, max_iss_w);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    14,
                    rect.left + 12,
                    rect.top + 4,
                    &iss,
                    c(p.text),
                    rect,
                );

                // Middle line: account email
                let acc_lbl = truncate_text(Weight::Regular, 12, &acc.account, rect.width() - 22);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    rect.left + 12,
                    rect.top + 21,
                    &acc_lbl,
                    c(p.muted),
                    rect,
                );

                // Bottom line: formatted code + remaining seconds / counter
                let code_str = acc.formatted_code(self.doc.unix_secs);
                let code_col = if acc.otp_type == OtpType::Totp {
                    let rem = acc.remaining_secs(self.doc.unix_secs);
                    if rem <= 5 {
                        Color::rgb(248, 113, 113)
                    } else if rem <= 10 {
                        Color::rgb(251, 191, 36)
                    } else {
                        Color::rgb(52, 211, 153)
                    }
                } else {
                    Color::rgb(125, 211, 252)
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    14,
                    rect.left + 12,
                    rect.top + 38,
                    &code_str,
                    code_col,
                    rect,
                );

                let right_meta = match acc.otp_type {
                    OtpType::Totp => format!("{}s  {}", acc.remaining_secs(self.doc.unix_secs), acc.algo.display_str()),
                    OtpType::Hotp => format!("#{}  {}", acc.counter, acc.algo.display_str()),
                };
                let rm = truncate_text(Weight::Regular, 12, &right_meta, 110);
                let rmw = fonts::text_width(Weight::Regular, 12, &rm);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    rect.right - rmw - 10,
                    rect.top + 39,
                    &rm,
                    c(p.muted),
                    rect,
                );
            }
        }

        // Bottom pagination + list action bar
        self.draw_pill(surf, layout::list_prev_rect(), "< Prev", false, self.doc.list_scroll > 0, self.hover == Some(UiTarget::ListPrev), p);
        self.draw_pill(
            surf,
            layout::list_next_rect(),
            "Next >",
            false,
            self.doc.list_scroll + VISIBLE_ACCOUNTS < filtered_total,
            self.hover == Some(UiTarget::ListNext),
            p,
        );
        self.draw_pill(surf, layout::new_form_rect(), "+ New", false, true, self.hover == Some(UiTarget::NewForm), p);
        self.draw_pill(surf, layout::dup_account_rect(), "Dup", false, self.doc.selected_account().is_some(), self.hover == Some(UiTarget::DupAccount), p);
        self.draw_pill(surf, layout::del_account_rect(), "Del", false, self.doc.selected_account().is_some(), self.hover == Some(UiTarget::DelAccount), p);
    }

    fn draw_countdown_ring(
        &self,
        surf: &mut SurfaceMut<'_>,
        cx: i32,
        cy: i32,
        radius: i32,
        remaining: u64,
        period: u64,
        is_hotp: bool,
        counter: u64,
        p: &gui_core::appearance::Palette,
    ) {
        let outer = radius;
        let inner = radius - 6;
        let outer_sq = outer * outer;
        let inner_sq = inner * inner;
        let sweep_deg10 = if is_hotp {
            3600
        } else {
            ((remaining.min(period) * 3600) / period.max(1)) as i32
        };

        let track_col = Color::rgb(34, 45, 62);
        let active_col = if is_hotp {
            Color::rgb(96, 165, 250)
        } else if remaining <= 5 {
            Color::rgb(239, 68, 68)
        } else if remaining <= 10 {
            Color::rgb(245, 158, 11)
        } else {
            Color::rgb(16, 185, 129)
        };

        for dy in -outer..=outer {
            for dx in -outer..=outer {
                let d2 = dx * dx + dy * dy;
                if d2 <= outer_sq && d2 >= inner_sq {
                    let ang = clockwise_deg10_from_top(dx, dy);
                    let col = if ang <= sweep_deg10 { active_col } else { track_col };
                    surf.put_rgb(cx + dx, cy + dy, col);
                }
            }
        }

        let center_txt = if is_hotp {
            format!("#{counter}")
        } else {
            format!("{remaining}s")
        };
        let fitted = truncate_text(Weight::Bold, 14, &center_txt, (inner * 2) - 4);
        let tw = fonts::text_width(Weight::Bold, 14, &fitted);
        let clip = Rect::from_xywh(cx - inner, cy - inner, inner * 2, inner * 2);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            cx - tw / 2,
            cy - FONT_H / 2,
            &fitted,
            if is_hotp { c(p.text) } else { active_col },
            clip,
        );
    }

    fn draw_center_column(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(CENTER_COL_RECT, c(p.inset));

        // 1. Hero Active Token Card
        let hero = layout::hero_card_rect();
        surf.fill_rounded_rect(hero, 8, c(p.surface));
        surf.draw_rounded_outline(hero, 8, c(p.line));

        if let Some(acc) = self.doc.selected_account() {
            // Category pill top-right
            let cat_txt = acc.category.as_str();
            let cw = fonts::text_width(Weight::Bold, 12, cat_txt) + 14;
            let crect = Rect::from_xywh(hero.right - cw - 10, hero.top + 10, cw, 20);
            surf.fill_rounded_rect(crect, 10, Color::rgb(26, 38, 54));
            surf.draw_rounded_outline(crect, 10, category_accent(acc.category));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                crect.left + 7,
                crect.top + 2,
                cat_txt,
                category_accent(acc.category),
                crect,
            );

            // Issuer & Account
            let iss_max = (crect.left - (hero.left + 12) - 8).max(40);
            let iss = truncate_text(Weight::Bold, 16, &acc.issuer, iss_max);
            fonts::draw_text(surf, &self.font, Weight::Bold, 16, hero.left + 12, hero.top + 10, &iss, c(p.text), hero);

            let sub = truncate_text(Weight::Regular, 12, &acc.account, hero.width() - 24);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, hero.left + 12, hero.top + 31, &sub, c(p.muted), hero);

            // Spec badges strip
            let spec_txt = match acc.otp_type {
                OtpType::Totp => format!(
                    "TOTP  |  {}  |  {} Digits  |  {}s Window",
                    acc.algo.display_str(),
                    acc.digits,
                    acc.period
                ),
                OtpType::Hotp => format!(
                    "HOTP  |  {}  |  {} Digits  |  Counter #{}",
                    acc.algo.display_str(),
                    acc.digits,
                    acc.counter
                ),
            };
            let spec_fit = truncate_text(Weight::Regular, 12, &spec_txt, hero.width() - 24);
            let spec_bar = Rect::from_xywh(hero.left + 12, hero.top + 52, hero.width() - 24, 22);
            surf.fill_rounded_rect(spec_bar, 4, c(p.inset));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                spec_bar.left + 8,
                spec_bar.top + 3,
                &spec_fit,
                Color::rgb(148, 163, 184),
                spec_bar,
            );

            // Large Current Code
            let code_grouped = acc.formatted_code(self.doc.unix_secs);
            let rem = acc.remaining_secs(self.doc.unix_secs);
            let code_col = if acc.otp_type == OtpType::Hotp {
                Color::rgb(125, 211, 252)
            } else if rem <= 5 {
                Color::rgb(248, 113, 113)
            } else if rem <= 10 {
                Color::rgb(251, 191, 36)
            } else {
                Color::rgb(52, 211, 153)
            };
            let code_box = Rect::from_xywh(hero.left + 12, hero.top + 84, 194, 52);
            surf.fill_rounded_rect(code_box, 6, c(p.inset));
            surf.draw_rounded_outline(code_box, 6, c(p.line));
            let code_fit = truncate_text(Weight::Bold, 24, &code_grouped, code_box.width() - 12);
            let code_w = fonts::text_width(Weight::Bold, 24, &code_fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                24,
                code_box.left + ((code_box.width() - code_w) / 2).max(4),
                code_box.top + 18,
                &code_fit,
                code_col,
                code_box,
            );

            // Next code preview pill
            let next_str = format!("Next: {}", acc.formatted_next_code(self.doc.unix_secs));
            let next_fit = truncate_text(Weight::Regular, 12, &next_str, 190);
            let next_box = Rect::from_xywh(hero.left + 12, hero.top + 142, 194, 22);
            surf.fill_rounded_rect(next_box, 4, Color::rgb(20, 28, 40));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                next_box.left + 8,
                next_box.top + 3,
                &next_fit,
                c(p.muted),
                next_box,
            );

            // Circular Countdown Ring
            let (rx, ry) = layout::ring_center();
            self.draw_countdown_ring(
                surf,
                rx,
                ry,
                RING_RADIUS,
                rem,
                acc.period,
                acc.otp_type == OtpType::Hotp,
                acc.counter,
                p,
            );

            // Hero Action Buttons
            self.draw_accent_button(
                surf,
                layout::copy_code_rect(),
                "Copy Code",
                Color::rgb(16, 138, 96),
                Color::rgb(52, 211, 153),
                true,
                self.hover == Some(UiTarget::CopyCode),
                p,
            );
            let step_lbl = if acc.otp_type == OtpType::Hotp {
                "+1 Counter"
            } else {
                "Next +30s"
            };
            self.draw_pill(
                surf,
                layout::counter_or_next_rect(),
                step_lbl,
                false,
                true,
                self.hover == Some(UiTarget::CounterOrNext),
                p,
            );
        } else {
            let msg = "Select or add a 2FA account";
            let tw = fonts::text_width(Weight::Regular, 14, msg);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                14,
                hero.left + (hero.width() - tw) / 2,
                hero.top + 96,
                msg,
                c(p.muted),
                hero,
            );
        }

        // 2. Scannable QR Provisioning Card
        let qrc = layout::qr_card_rect();
        surf.fill_rounded_rect(qrc, 8, c(p.surface));
        surf.draw_rounded_outline(qrc, 8, c(p.line));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            qrc.left + 12,
            qrc.top + 11,
            "QR Provisioning",
            c(p.text),
            qrc,
        );
        self.draw_pill(
            surf,
            layout::show_qr_rect(),
            if self.doc.show_qr { "Hide QR" } else { "Show QR" },
            self.doc.show_qr,
            self.doc.selected_account().is_some(),
            self.hover == Some(UiTarget::ShowQr),
            p,
        );

        let disp = layout::qr_display_rect();
        surf.fill_rounded_rect(disp, 6, c(p.inset));
        surf.draw_rounded_outline(disp, 6, c(p.line));

        if self.doc.show_qr {
            if let Some(mat) = &self.doc.cached_qr {
                // Crisp high-contrast QR code with mandatory quiet zone
                let quiet_modules = 2usize;
                let total_mods = mat.size + quiet_modules * 2;
                let max_px = (disp.height() - 28).min(disp.width() - 20) as usize;
                let mod_px = (max_px / total_mods).max(2);
                let frame_px = (total_mods * mod_px) as i32;
                let fx = disp.left + (disp.width() - frame_px) / 2;
                let fy = disp.top + 6 + ((disp.height() - 26 - frame_px) / 2).max(0);
                let white_box = Rect::from_xywh(fx, fy, frame_px, frame_px);
                surf.fill_rounded_rect(white_box, 4, Color::rgb(255, 255, 255));

                let ox = fx + (quiet_modules * mod_px) as i32;
                let oy = fy + (quiet_modules * mod_px) as i32;
                let dark = Color::rgb(12, 16, 24);
                for my in 0..mat.size {
                    for mx in 0..mat.size {
                        if mat.get(mx, my) {
                            let r = Rect::from_xywh(
                                ox + (mx * mod_px) as i32,
                                oy + (my * mod_px) as i32,
                                mod_px as i32,
                                mod_px as i32,
                            );
                            surf.fill_rect(r, dark);
                        }
                    }
                }

                let cap = format!("QR v{} ({}x{}) ECC-L  |  otpauth://", mat.version, mat.size, mat.size);
                let cap_fit = truncate_text(Weight::Regular, 12, &cap, disp.width() - 12);
                let cw = fonts::text_width(Weight::Regular, 12, &cap_fit);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    disp.left + (disp.width() - cw) / 2,
                    disp.bottom - 19,
                    &cap_fit,
                    Color::rgb(52, 211, 153),
                    disp,
                );
            }
        } else {
            // Shielded zero-leak QR placeholder
            let cx = disp.left + disp.width() / 2;
            let cy = disp.top + 72;
            surf.fill_rounded_rect(Rect::from_xywh(cx - 24, cy - 24, 48, 48), 24, Color::rgb(20, 34, 46));
            surf.draw_rounded_outline(Rect::from_xywh(cx - 24, cy - 24, 48, 48), 24, c(p.line));
            // Mini stylized QR finder icon inside shield
            surf.draw_rect_outline(Rect::from_xywh(cx - 11, cy - 11, 10, 10), Color::rgb(52, 211, 153), 2);
            surf.fill_rect(Rect::from_xywh(cx - 7, cy - 7, 2, 2), Color::rgb(52, 211, 153));
            surf.draw_rect_outline(Rect::from_xywh(cx + 2, cy - 11, 10, 10), Color::rgb(52, 211, 153), 2);
            surf.draw_rect_outline(Rect::from_xywh(cx - 11, cy + 2, 10, 10), Color::rgb(52, 211, 153), 2);
            surf.fill_rect(Rect::from_xywh(cx + 4, cy + 4, 6, 6), Color::rgb(148, 163, 184));

            let l1 = truncate_text(Weight::Bold, 12, "QR Matrix Masked (Zero-Leak)", disp.width() - 16);
            let w1 = fonts::text_width(Weight::Bold, 12, &l1);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, cx - w1 / 2, disp.top + 114, &l1, c(p.text), disp);

            let l2 = truncate_text(Weight::Regular, 12, "Toggle 'Show QR' to render scannable", disp.width() - 16);
            let w2 = fonts::text_width(Weight::Regular, 12, &l2);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, cx - w2 / 2, disp.top + 136, &l2, c(p.muted), disp);

            let l3 = truncate_text(Weight::Regular, 12, "Reed-Solomon otpauth:// provisioning code", disp.width() - 16);
            let w3 = fonts::text_width(Weight::Regular, 12, &l3);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, cx - w3 / 2, disp.top + 154, &l3, c(p.muted), disp);
        }
    }

    fn draw_right_column(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(RIGHT_COL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(RIGHT_COL_RECT.left, RIGHT_COL_RECT.top, RIGHT_COL_RECT.left + 1, RIGHT_COL_RECT.bottom),
            c(p.line),
        );

        let hdr = truncate_text(Weight::Bold, 14, "Account & Provisioning", 250);
        fonts::draw_text(surf, &self.font, Weight::Bold, 14, 618, 78, &hdr, c(p.text), RIGHT_COL_RECT);

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 618, 101, "Issuer", c(p.muted), RIGHT_COL_RECT);
        self.draw_input_box(
            surf,
            layout::edit_issuer_rect(),
            &self.doc.form_issuer,
            "e.g. GitHub Dev",
            self.doc.focus == FocusField::Issuer,
            false,
            p,
        );

        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 618, 149, "Account / Email", c(p.muted), RIGHT_COL_RECT);
        self.draw_input_box(
            surf,
            layout::edit_account_rect(),
            &self.doc.form_account,
            "e.g. dev@freemodos.org",
            self.doc.focus == FocusField::Account,
            false,
            p,
        );

        let sec_lbl = truncate_text(Weight::Regular, 12, "Base32 Seed / otpauth:// (Masked)", 250);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, 618, 197, &sec_lbl, Color::rgb(52, 211, 153), RIGHT_COL_RECT);
        let secret_stars = masked_stars(self.doc.form_secret_input.len());
        self.draw_input_box(
            surf,
            layout::edit_secret_rect(),
            &secret_stars,
            "******** (Base32 or otpauth://)",
            self.doc.focus == FocusField::Secret,
            true,
            p,
        );

        self.draw_pill(surf, layout::gen_seed_rect(), "Gen 160b Seed", false, true, self.hover == Some(UiTarget::GenSeed), p);
        self.draw_pill(surf, layout::import_uri_rect(), "Import URI", false, true, self.hover == Some(UiTarget::ImportUri), p);

        // Parameters grid
        self.draw_pill(surf, layout::type_totp_rect(), "TOTP (Time)", self.doc.form_type == OtpType::Totp, true, self.hover == Some(UiTarget::TypeTotp), p);
        self.draw_pill(surf, layout::type_hotp_rect(), "HOTP (Counter)", self.doc.form_type == OtpType::Hotp, true, self.hover == Some(UiTarget::TypeHotp), p);

        self.draw_pill(surf, layout::algo_sha1_rect(), "SHA-1", self.doc.form_algo == HashAlgo::Sha1, true, self.hover == Some(UiTarget::AlgoSha1), p);
        self.draw_pill(surf, layout::algo_sha256_rect(), "SHA-256", self.doc.form_algo == HashAlgo::Sha256, true, self.hover == Some(UiTarget::AlgoSha256), p);

        self.draw_pill(surf, layout::digits_6_rect(), "6 Digits", self.doc.form_digits == 6, true, self.hover == Some(UiTarget::Digits6), p);
        self.draw_pill(surf, layout::digits_8_rect(), "8 Digits", self.doc.form_digits == 8, true, self.hover == Some(UiTarget::Digits8), p);

        self.draw_pill(surf, layout::period_30_rect(), "30s Period", self.doc.form_period == 30, true, self.hover == Some(UiTarget::Period30), p);
        self.draw_pill(surf, layout::period_60_rect(), "60s Period", self.doc.form_period == 60, true, self.hover == Some(UiTarget::Period60), p);

        self.draw_pill(surf, layout::form_cat_work_rect(), "Work", self.doc.form_category == Category::Work, true, self.hover == Some(UiTarget::FormCatWork), p);
        self.draw_pill(surf, layout::form_cat_cloud_rect(), "Cloud", self.doc.form_category == Category::Cloud, true, self.hover == Some(UiTarget::FormCatCloud), p);
        self.draw_pill(surf, layout::form_cat_personal_rect(), "Personal", self.doc.form_category == Category::Personal, true, self.hover == Some(UiTarget::FormCatPersonal), p);

        // Save / Add buttons
        self.draw_accent_button(
            surf,
            layout::add_account_rect(),
            "+ Add New Account",
            Color::rgb(30, 96, 178),
            c(p.accent),
            true,
            self.hover == Some(UiTarget::AddAccount),
            p,
        );
        self.draw_pill(
            surf,
            layout::update_account_rect(),
            "Update Sel",
            false,
            self.doc.selected_account().is_some(),
            self.hover == Some(UiTarget::UpdateAccount),
            p,
        );
        self.draw_pill(
            surf,
            layout::clear_form_rect(),
            "Clear Form",
            false,
            true,
            self.hover == Some(UiTarget::ClearForm),
            p,
        );

        // Security posture badge
        let sb = layout::security_badge_rect();
        surf.fill_rounded_rect(sb, 5, c(p.inset));
        surf.draw_rounded_outline(sb, 5, c(p.line));
        let posture = truncate_text(Weight::Regular, 12, "ChaCha20+HMAC-SHA256 | Zero-Leak", sb.width() - 12);
        let pw = fonts::text_width(Weight::Regular, 12, &posture);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sb.left + ((sb.width() - pw) / 2).max(4),
            sb.top + 7,
            &posture,
            Color::rgb(52, 211, 153),
            sb,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let state_badge = if self.doc.locked {
            "LOCKED"
        } else if self.doc.live_clock {
            "UNLOCKED | LIVE 1Hz"
        } else {
            "UNLOCKED | PAUSED"
        };
        let raw_line = format!(
            "{}  |  {} Accounts  |  Epoch {}  |  {}",
            state_badge,
            self.doc.accounts.len(),
            self.doc.unix_secs,
            self.doc.status
        );
        let fitted = truncate_text(Weight::Regular, 12, &raw_line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            &fitted,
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
        "TotpGuard",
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
                    if app.handle_key(k.vk, k.modifiers, k.input, &mut client) {
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let was_live = app.doc.live_clock;
                    let mix = syscall::clock_ns();
                    let ts = mix / 1_000_000;
                    let act_id = act.act_id;
                    app.doc.set_clock_ms(ts);
                    let arg_len = (act.arg_len as usize).min(act.arg.len());
                    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                    let snap = semantic::build_semantic_tree_for_dispatch(
                        &app.doc,
                        act.node_id,
                        arg_str,
                    );
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("totpguard"),
                    );
                    let mut copied_code: Option<String> = None;
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&snap),
                        |nid, action| {
                            let app_ref = &mut *app;
                            let (outcome, copied) = semantic::handle_semantic_act(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                                mix,
                            );
                            if copied.is_some() {
                                copied_code = copied;
                            }
                            outcome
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
                    if let Some(code) = copied_code {
                        let _ = client.clipboard_set_text(&code);
                    }
                    if mutated {
                        if app.doc.live_clock && !was_live {
                            app.reset_clock_timer();
                        }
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
                            let vis = app.doc.visible_account_indices().len();
                            if let Some(target) = layout::hit_ui(p.x, p.y, app.doc.locked, vis) {
                                app.handle_click(target, &mut client);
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
                            let vis = app.doc.visible_account_indices().len();
                            let nh = layout::hit_ui(p.x, p.y, app.doc.locked, vis);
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
                        if !app.doc.locked && LEFT_COL_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.doc.scroll_list(-1);
                                app.doc.sem_log.log_human(
                                    ts,
                                    NID_ACCOUNT_LIST,
                                    "ui.wheel_scroll",
                                    "Accounts",
                                    &format!("offset={}", app.doc.list_scroll),
                                );
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.scroll_list(1);
                                app.doc.sem_log.log_human(
                                    ts,
                                    NID_ACCOUNT_LIST,
                                    "ui.wheel_scroll",
                                    "Accounts",
                                    &format!("offset={}", app.doc.list_scroll),
                                );
                                redraw = true;
                                user_interaction = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.doc.live_clock && !app.doc.locked {
            let now = syscall::clock_ns();
            if now >= app.next_tick_ns {
                let elapsed_secs = ((now - app.next_tick_ns) / 1_000_000_000) + 1;
                app.doc.unix_secs = app.doc.unix_secs.saturating_add(elapsed_secs);
                app.next_tick_ns = now.saturating_add(1_000_000_000);
                redraw = true;
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction || app.doc.live_clock);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }

        let wait_res = if app.doc.live_clock && !app.doc.locked {
            let now = syscall::clock_ns();
            let remain = app.next_tick_ns.saturating_sub(now).max(20_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
