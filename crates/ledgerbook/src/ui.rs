//! LedgerBook — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, refined dark-glass finance aesthetic (`desktop_theme().palette()`),
//! strict `uitk::fonts::text_width` measurement & truncation (zero overflow), integer Donut Ring
//! + 6-Month Income vs Expense trend charts, zero-based budget fill bars with over-budget badges,
//! double-entry ledger editor, recurring bill scheduler, `FieldIme`, and OS-Native Semantic UI.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{appearance::Palette, Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, LedgerDocument};
use crate::layout::{
    self, UiTarget, CONTENT_RECT, LED_INSPECTOR_PANEL, LED_REGISTER_PANEL, OV_ACCT_PANEL,
    OV_CAT_PANEL, OV_ENV_PANEL, OV_QUICK_PANEL, OV_TREND_PANEL, REC_INSPECTOR_PANEL,
    REC_LIST_PANEL, STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    clockwise_deg_from_top, format_money, format_money_compact, format_money_signed, pct_i32,
    Category, ChartMode, Currency, FocusField, OverviewMetrics, TxType, ViewTab, ACCOUNT_COUNT,
    ENVELOPE_COUNT, TREND_MONTHS,
};
use crate::semantic::{
    self, NID_APP_CTL, NID_CUR_BASE, NID_EXPORT_CSV, NID_EXPORT_PDF, NID_IMPORT_BANK,
    NID_LED_ACCT_FLT_BASE, NID_LED_ADD_TX, NID_LED_CAT_FLT_BASE, NID_LED_DEL_TX, NID_LED_DUP_TX,
    NID_LED_INSP_ACCT_BASE, NID_LED_INSP_AMT, NID_LED_INSP_CAT, NID_LED_INSP_DATE,
    NID_LED_INSP_DEST, NID_LED_INSP_MEMO, NID_LED_INSP_PAYEE, NID_LED_INSP_REC,
    NID_LED_INSP_TYPE_BASE, NID_LED_RESET_FLT, NID_LED_SCROLL_DN, NID_LED_SCROLL_UP,
    NID_LED_SEARCH, NID_LED_TX_REC_BASE, NID_LED_TX_ROW_BASE, NID_LED_TX_SCROLL,
    NID_LED_TYPE_FLT_BASE, NID_LED_UNREC_TOGGLE, NID_LOAD_JSON, NID_OV_ACCT_BASE, NID_OV_CAT_BASE,
    NID_OV_CHART_TOGGLE, NID_OV_ENV_BASE, NID_OV_ENV_DEC_BASE, NID_OV_ENV_INC_BASE,
    NID_OV_KPI_BASE, NID_OV_QUICK_ACT_BASE, NID_OV_QUICK_ADD, NID_OV_TREND_BASE,
    NID_REC_ACTIVE_BASE, NID_REC_ADD_BILL, NID_REC_BILL_SCROLL, NID_REC_DEL_BILL,
    NID_REC_INSP_ACCT_BASE, NID_REC_INSP_ACTIVE, NID_REC_INSP_AMT, NID_REC_INSP_CAT_BASE,
    NID_REC_INSP_DAY, NID_REC_INSP_NAME, NID_REC_INSP_POSTED, NID_REC_KPI_BASE, NID_REC_POST1_BASE,
    NID_REC_POST_ALL, NID_REC_RESET_CYCLE, NID_REC_ROW_BASE, NID_REC_SCROLL_DN, NID_REC_SCROLL_UP,
    NID_REDO, NID_RELOAD_DEMO, NID_SAVE_JSON, NID_TAB_BASE, NID_UNDO,
};

const COL_EMERALD: u32 = 0x22C55E;
const COL_CORAL: u32 = 0xEF4444;
const COL_AMBER: u32 = 0xF59E0B;
const COL_CYAN: u32 = 0x06B6D4;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn mix_rgb(bg: Color, fg: Color, alpha: u32) -> Color {
    let a = alpha.min(255);
    let inv = 255 - a;
    Color::rgb(
        ((fg.r as u32 * a + bg.r as u32 * inv + 127) / 255) as u8,
        ((fg.g as u32 * a + bg.g as u32 * inv + 127) / 255) as u8,
        ((fg.b as u32 * a + bg.b as u32 * inv + 127) / 255) as u8,
    )
}

/// Measure UTF-8 text via `uitk::fonts::text_width` and truncate cleanly with `...`
/// on valid char boundaries so text NEVER overflows or clips its container.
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

/// Fit trailing characters of a focused text field so the caret stays visible.
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut out = String::new();
    while start > 0 {
        start -= 1;
        let cand: String = chars[start..].iter().collect();
        if fonts::text_width(weight, px, &cand) > max_w {
            break;
        }
        out = cand;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_text_fit(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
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
        fonts::draw_text(surf, font, weight, px, x, y, &fitted, color, clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_right_fit(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    right_x: i32,
    y: i32,
    max_w: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    let fitted = fit_text_ellipsis(weight, px, text, max_w);
    if !fitted.is_empty() {
        let w = fonts::text_width(weight, px, &fitted);
        let x = (right_x - w).max(clip.left);
        fonts::draw_text(surf, font, weight, px, x, y, &fitted, color, clip);
    }
}

fn draw_text_center_fit(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let fitted = fit_text_ellipsis(weight, px, text, rect.width() - 6);
    if !fitted.is_empty() {
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + (rect.width() - tw) / 2;
        let ty = rect.top + (rect.height() - (px as i32)) / 2 - 1;
        fonts::draw_text(surf, font, weight, px, tx, ty, &fitted, color, rect);
    }
}

pub struct App {
    doc: LedgerDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    edit_undo_armed: bool,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: LedgerDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            edit_undo_armed: true,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::Search => {
                self.ime.flush(&mut self.doc.filter.search);
                self.doc.tx_scroll = 0;
                self.doc.ensure_visible_tx_selection();
            }
            FocusField::TxDate => {
                if let Some(tx) = self.doc.selected_tx_mut() {
                    self.ime.flush(&mut tx.date);
                }
            }
            FocusField::TxAmount => {
                let mut buf = core::mem::take(&mut self.doc.tx_amount_buf);
                self.ime.flush(&mut buf);
                let _ = self.doc.apply_tx_amount_str(&buf);
            }
            FocusField::TxPayee => {
                if let Some(tx) = self.doc.selected_tx_mut() {
                    self.ime.flush(&mut tx.payee);
                }
            }
            FocusField::TxMemo => {
                if let Some(tx) = self.doc.selected_tx_mut() {
                    self.ime.flush(&mut tx.memo);
                }
            }
            FocusField::BillName => {
                if let Some(b) = self.doc.selected_bill_mut() {
                    self.ime.flush(&mut b.name);
                }
            }
            FocusField::BillAmount => {
                let mut buf = core::mem::take(&mut self.doc.bill_amount_buf);
                self.ime.flush(&mut buf);
                let _ = self.doc.apply_bill_amount_str(&buf);
            }
            FocusField::BillDay => {
                let mut buf = core::mem::take(&mut self.doc.bill_day_buf);
                self.ime.flush(&mut buf);
                let _ = self.doc.apply_bill_day_str(&buf);
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
        self.edit_undo_armed = true;
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.focus = next;
            self.edit_undo_armed = true;
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, &self.doc) {
            Some(
                UiTarget::LedSearch
                | UiTarget::LedInspDate
                | UiTarget::LedInspAmount
                | UiTarget::LedInspPayee
                | UiTarget::LedInspMemo
                | UiTarget::RecInspName
                | UiTarget::RecInspAmount
                | UiTarget::RecInspDay,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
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
            "ledgerbook",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        // Focusable textboxes first
        match target {
            UiTarget::LedSearch => {
                self.set_focus(FocusField::Search);
                self.doc.sem_log.log_human(ts, NID_LED_SEARCH, "focus", "Search Transactions", "");
                return;
            }
            UiTarget::LedInspDate => {
                if self.doc.selected_tx().is_some() {
                    self.set_focus(FocusField::TxDate);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_DATE, "focus", "Transaction Date", "");
                }
                return;
            }
            UiTarget::LedInspAmount => {
                if self.doc.selected_tx().is_some() {
                    self.set_focus(FocusField::TxAmount);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_AMT, "focus", "Transaction Amount", "");
                }
                return;
            }
            UiTarget::LedInspPayee => {
                if self.doc.selected_tx().is_some() {
                    self.set_focus(FocusField::TxPayee);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_PAYEE, "focus", "Transaction Payee", "");
                }
                return;
            }
            UiTarget::LedInspMemo => {
                if self.doc.selected_tx().is_some() {
                    self.set_focus(FocusField::TxMemo);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_MEMO, "focus", "Transaction Memo", "");
                }
                return;
            }
            UiTarget::RecInspName => {
                if self.doc.selected_bill().is_some() {
                    self.set_focus(FocusField::BillName);
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_NAME, "focus", "Bill Name", "");
                }
                return;
            }
            UiTarget::RecInspAmount => {
                if self.doc.selected_bill().is_some() {
                    self.set_focus(FocusField::BillAmount);
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_AMT, "focus", "Bill Amount", "");
                }
                return;
            }
            UiTarget::RecInspDay => {
                if self.doc.selected_bill().is_some() {
                    self.set_focus(FocusField::BillDay);
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_DAY, "focus", "Bill Due Day", "");
                }
                return;
            }
            _ => self.set_focus(FocusField::None),
        }

        match target {
            // Persistent Top Toolbar
            UiTarget::Tab(i) => {
                self.doc.set_tab(ViewTab::from_index(i));
                self.doc.sem_log.log_human(ts, NID_TAB_BASE + i as u32, "select", "Tab", &self.doc.status.clone());
            }
            UiTarget::Currency(i) => {
                let c = Currency::from_index(i);
                self.doc.set_currency(c);
                self.doc.sem_log.log_human(ts, NID_CUR_BASE + i as u32, "click", "Currency", c.code());
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "click", "Undo", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "click", "Redo", &self.doc.status.clone());
            }
            UiTarget::SaveJson => {
                if let Err(e) = self.doc.save_json_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "click", "Save JSON", &self.doc.status.clone());
            }
            UiTarget::LoadJson => {
                if let Err(e) = self.doc.load_json_from_fs_as(&self.fs, LogActor::Human) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_LOAD_JSON, "click", "Load JSON", &self.doc.status.clone());
            }
            UiTarget::ExportCsv => {
                if let Err(e) = self.doc.export_csv_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("CSV export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_CSV, "click", "Export CSV", &self.doc.status.clone());
            }
            UiTarget::ImportBank => {
                if let Err(e) = self.doc.import_bank_from_fs_as(&self.fs, LogActor::Human) {
                    self.doc.status = format!("Import: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_IMPORT_BANK, "click", "Import Bank", &self.doc.status.clone());
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_PDF, "click", "Export PDF", &self.doc.status.clone());
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "click", "Reload Demo", "showcase");
            }

            // Tab 1: Overview & Budget
            UiTarget::OvKpi(i) => {
                match i {
                    0 => self.doc.jump_to_ledger_filtered(None, None, None, false),
                    1 => self.doc.jump_to_ledger_filtered(None, None, Some(TxType::Income), false),
                    2 => self.doc.jump_to_ledger_filtered(None, None, Some(TxType::Expense), false),
                    _ => self.doc.set_tab(ViewTab::Recurring),
                }
                self.doc.sem_log.log_human(ts, NID_OV_KPI_BASE + i as u32, "click", "KPI", &format!("idx={i}"));
            }
            UiTarget::OvQuickAddTx => {
                self.doc.add_transaction();
                self.set_focus(FocusField::TxPayee);
                self.doc.sem_log.log_human(ts, NID_OV_QUICK_ADD, "click", "Add Transaction", &self.doc.status.clone());
            }
            UiTarget::OvEnvRow(i) => {
                if i < self.doc.envelopes.len() {
                    self.doc.selected_envelope = i;
                    let cat = self.doc.envelopes[i].category;
                    self.doc.status = format!("Selected {} envelope (click -$50/+$50 to adjust)", cat.name());
                    self.doc.sem_log.log_human(ts, NID_OV_ENV_BASE + i as u32, "select", "Envelope", cat.name());
                }
            }
            UiTarget::OvEnvDec(i) => {
                self.doc.adjust_envelope_budget(i, -5_000);
                self.doc.sem_log.log_human(ts, NID_OV_ENV_DEC_BASE + i as u32, "adjust", "Budget", &self.doc.status.clone());
            }
            UiTarget::OvEnvInc(i) => {
                self.doc.adjust_envelope_budget(i, 5_000);
                self.doc.sem_log.log_human(ts, NID_OV_ENV_INC_BASE + i as u32, "adjust", "Budget", &self.doc.status.clone());
            }
            UiTarget::OvAccountCard(i) => {
                if let Some(a) = self.doc.accounts.get(i) {
                    let aid = a.id;
                    let name = a.name.clone();
                    self.doc.jump_to_ledger_filtered(Some(aid), None, None, false);
                    self.doc.status = format!("Filtered ledger to {name}");
                    self.doc.sem_log.log_human(ts, NID_OV_ACCT_BASE + i as u32, "click", "Account", &name);
                }
            }
            UiTarget::OvChartToggle => {
                self.doc.toggle_chart_mode();
                self.doc.sem_log.log_human(ts, NID_OV_CHART_TOGGLE, "click", "Chart Mode", &self.doc.status.clone());
            }
            UiTarget::OvCatRow(i) => {
                let cat = Category::from_envelope_index(i);
                self.doc.selected_envelope = i;
                self.doc.jump_to_ledger_filtered(None, Some(cat), None, false);
                self.doc.status = format!("Filtered ledger to {}", cat.name());
                self.doc.sem_log.log_human(ts, NID_OV_CAT_BASE + i as u32, "click", "Category", cat.name());
            }
            UiTarget::OvTrendMonth(i) => {
                self.doc.selected_trend_month = i;
                let m = self.doc.compute_metrics();
                if let Some(mt) = m.trend.get(i) {
                    let net = mt.income_cents - mt.expense_cents;
                    self.doc.status = format!(
                        "{}: Income {} | Expense {} | Net {}",
                        mt.label,
                        format_money(mt.income_cents, self.doc.currency),
                        format_money(mt.expense_cents, self.doc.currency),
                        format_money_signed(net, self.doc.currency)
                    );
                    self.doc.sem_log.log_human(ts, NID_OV_TREND_BASE + i as u32, "select", "Trend Month", &mt.label);
                }
            }
            UiTarget::OvQuickAction(i) => {
                match i {
                    0 => {
                        self.doc.add_transaction();
                        self.set_focus(FocusField::TxPayee);
                    }
                    1 => { self.doc.post_due_bills(); }
                    2 => {
                        if let Err(e) = self.doc.export_pdf_to_fs_as(&mut self.fs, LogActor::Human) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                    }
                    _ => self.doc.jump_to_ledger_filtered(None, None, None, true),
                }
                self.doc.sem_log.log_human(ts, NID_OV_QUICK_ACT_BASE + i as u32, "click", "Quick Action", &self.doc.status.clone());
            }

            // Tab 2: Transactions Ledger
            UiTarget::LedAcctFilter(i) => {
                self.doc.filter.account_id = if i == 0 {
                    None
                } else {
                    self.doc.accounts.get(i - 1).map(|a| a.id)
                };
                self.doc.tx_scroll = 0;
                self.doc.ensure_visible_tx_selection();
                self.doc.sync_editor_buffers();
                self.doc.sem_log.log_human(ts, NID_LED_ACCT_FLT_BASE + i as u32, "filter", "Account", &format!("idx={i}"));
            }
            UiTarget::LedTypeFilter(i) => {
                self.doc.filter.tx_type = if i == 0 { None } else { Some(TxType::from_index(i - 1)) };
                self.doc.tx_scroll = 0;
                self.doc.ensure_visible_tx_selection();
                self.doc.sync_editor_buffers();
                self.doc.sem_log.log_human(ts, NID_LED_TYPE_FLT_BASE + i as u32, "filter", "Type", &format!("idx={i}"));
            }
            UiTarget::LedAddTx => {
                self.doc.add_transaction();
                self.set_focus(FocusField::TxPayee);
                self.doc.sem_log.log_human(ts, NID_LED_ADD_TX, "click", "Add Transaction", &self.doc.status.clone());
            }
            UiTarget::LedDupTx => {
                self.doc.duplicate_selected_tx();
                self.doc.sem_log.log_human(ts, NID_LED_DUP_TX, "click", "Duplicate Tx", &self.doc.status.clone());
            }
            UiTarget::LedDelTx => {
                self.doc.delete_selected_tx();
                self.doc.sem_log.log_human(ts, NID_LED_DEL_TX, "click", "Delete Tx", &self.doc.status.clone());
            }
            UiTarget::LedResetFilters => {
                self.doc.reset_filters();
                self.doc.sem_log.log_human(ts, NID_LED_RESET_FLT, "click", "Reset Filters", "cleared");
            }
            UiTarget::LedCatFilter(i) => {
                self.doc.filter.category = if i == 0 { None } else { Category::ALL.get(i - 1).copied() };
                self.doc.tx_scroll = 0;
                self.doc.ensure_visible_tx_selection();
                self.doc.sync_editor_buffers();
                self.doc.sem_log.log_human(ts, NID_LED_CAT_FLT_BASE + i as u32, "filter", "Category", &format!("idx={i}"));
            }
            UiTarget::LedUnrecToggle => {
                self.doc.filter.unreconciled_only = !self.doc.filter.unreconciled_only;
                self.doc.tx_scroll = 0;
                self.doc.ensure_visible_tx_selection();
                self.doc.sync_editor_buffers();
                self.doc.sem_log.log_human(ts, NID_LED_UNREC_TOGGLE, "toggle", "Unreconciled", &format!("{}", self.doc.filter.unreconciled_only));
            }
            UiTarget::LedScrollUp => {
                self.doc.scroll_tx(-2);
                self.doc.sem_log.log_human(ts, NID_LED_SCROLL_UP, "scroll", "Ledger", &format!("offset={}", self.doc.tx_scroll));
            }
            UiTarget::LedScrollDown => {
                self.doc.scroll_tx(2);
                self.doc.sem_log.log_human(ts, NID_LED_SCROLL_DN, "scroll", "Ledger", &format!("offset={}", self.doc.tx_scroll));
            }
            UiTarget::LedTxRow(slot) => {
                let vis = self.doc.visible_tx_indices();
                if let Some(&ti) = vis.get(slot) {
                    let id = self.doc.transactions[ti].id;
                    self.doc.select_tx(id);
                    self.doc.status = format!("Selected Tx #{id}: {}", self.doc.transactions[ti].payee);
                    self.doc.sem_log.log_human(ts, NID_LED_TX_ROW_BASE + slot as u32, "select", "Tx", &format!("id={id}"));
                }
            }
            UiTarget::LedTxReconcile(slot) => {
                let vis = self.doc.visible_tx_indices();
                if let Some(&ti) = vis.get(slot) {
                    let id = self.doc.transactions[ti].id;
                    self.doc.toggle_tx_reconcile(id);
                    self.doc.sem_log.log_human(ts, NID_LED_TX_REC_BASE + slot as u32, "toggle", "Reconcile", &format!("id={id}"));
                }
            }
            UiTarget::LedInspType(i) => {
                let ty = TxType::from_index(i);
                self.doc.set_selected_tx_type(ty);
                self.doc.sem_log.log_human(ts, NID_LED_INSP_TYPE_BASE + i as u32, "click", "Tx Type", ty.label());
            }
            UiTarget::LedInspAcct(i) => {
                if let Some(a) = self.doc.accounts.get(i) {
                    let aid = a.id;
                    let name = a.name.clone();
                    self.doc.set_selected_tx_account(aid);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_ACCT_BASE + i as u32, "click", "Tx Account", &name);
                }
            }
            UiTarget::LedInspCatCycle => {
                self.doc.cycle_selected_tx_category();
                self.doc.sem_log.log_human(ts, NID_LED_INSP_CAT, "click", "Tx Category", &self.doc.status.clone());
            }
            UiTarget::LedInspDestCycle => {
                self.doc.cycle_selected_tx_transfer_dest();
                self.doc.sem_log.log_human(ts, NID_LED_INSP_DEST, "click", "Transfer To", &self.doc.status.clone());
            }
            UiTarget::LedInspReconcile => {
                if let Some(id) = self.doc.selected_tx_id {
                    self.doc.toggle_tx_reconcile(id);
                    self.doc.sem_log.log_human(ts, NID_LED_INSP_REC, "toggle", "Reconciled", &format!("id={id}"));
                }
            }

            // Tab 3: Recurring Bills
            UiTarget::RecKpi(i) => {
                let monthly = self.doc.recurring_monthly_burn_cents();
                let (due_n, due_sum) = self.doc.recurring_due_summary();
                self.doc.status = format!(
                    "Recurring Burn: {}/mo · {} due ({})",
                    format_money(monthly, self.doc.currency),
                    due_n,
                    format_money(due_sum, self.doc.currency)
                );
                self.doc.sem_log.log_human(ts, NID_REC_KPI_BASE + i as u32, "click", "Recurring KPI", "");
            }
            UiTarget::RecPostAll => {
                self.doc.post_due_bills();
                self.doc.sem_log.log_human(ts, NID_REC_POST_ALL, "click", "Post Due Bills", &self.doc.status.clone());
            }
            UiTarget::RecResetCycle => {
                self.doc.reset_recurring_cycle();
                self.doc.sem_log.log_human(ts, NID_REC_RESET_CYCLE, "click", "Reset Cycle", "reset");
            }
            UiTarget::RecAddBill => {
                self.doc.add_recurring_bill();
                self.set_focus(FocusField::BillName);
                self.doc.sem_log.log_human(ts, NID_REC_ADD_BILL, "click", "Add Bill", &self.doc.status.clone());
            }
            UiTarget::RecDelBill => {
                self.doc.delete_selected_bill();
                self.doc.sem_log.log_human(ts, NID_REC_DEL_BILL, "click", "Delete Bill", &self.doc.status.clone());
            }
            UiTarget::RecScrollUp => {
                self.doc.scroll_bills(-2);
                self.doc.sem_log.log_human(ts, NID_REC_SCROLL_UP, "scroll", "Bills", &format!("offset={}", self.doc.bill_scroll));
            }
            UiTarget::RecScrollDown => {
                self.doc.scroll_bills(2);
                self.doc.sem_log.log_human(ts, NID_REC_SCROLL_DN, "scroll", "Bills", &format!("offset={}", self.doc.bill_scroll));
            }
            UiTarget::RecBillRow(slot) => {
                let vis = self.doc.visible_bill_indices();
                if let Some(&bi) = vis.get(slot) {
                    let id = self.doc.recurring[bi].id;
                    self.doc.select_bill(id);
                    self.doc.sem_log.log_human(ts, NID_REC_ROW_BASE + slot as u32, "select", "Bill", &format!("id={id}"));
                }
            }
            UiTarget::RecBillActive(slot) => {
                let vis = self.doc.visible_bill_indices();
                if let Some(&bi) = vis.get(slot) {
                    let id = self.doc.recurring[bi].id;
                    self.doc.toggle_bill_active(id);
                    self.doc.sem_log.log_human(ts, NID_REC_ACTIVE_BASE + slot as u32, "toggle", "Bill Active", &format!("id={id}"));
                }
            }
            UiTarget::RecBillPostOne(slot) => {
                let vis = self.doc.visible_bill_indices();
                if let Some(&bi) = vis.get(slot) {
                    let id = self.doc.recurring[bi].id;
                    self.doc.post_single_bill(id);
                    self.doc.sem_log.log_human(ts, NID_REC_POST1_BASE + slot as u32, "click", "Post Bill", &format!("id={id}"));
                }
            }
            UiTarget::RecInspAcct(i) => {
                if let Some(a) = self.doc.accounts.get(i) {
                    let aid = a.id;
                    let name = a.name.clone();
                    if self.doc.selected_bill().is_some() {
                        self.doc.push_undo();
                        if let Some(b) = self.doc.selected_bill_mut() {
                            b.account_id = aid;
                        }
                        self.doc.status = format!("Bill account -> {name}");
                        self.doc.sem_log.log_human(ts, NID_REC_INSP_ACCT_BASE + i as u32, "click", "Bill Account", &name);
                    }
                }
            }
            UiTarget::RecInspCat(i) => {
                let cat = Category::from_envelope_index(i);
                if self.doc.selected_bill().is_some() {
                    self.doc.push_undo();
                    if let Some(b) = self.doc.selected_bill_mut() {
                        b.category = cat;
                    }
                    self.doc.status = format!("Bill category -> {}", cat.name());
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_CAT_BASE + i as u32, "click", "Bill Category", cat.name());
                }
            }
            UiTarget::RecInspActive => {
                if let Some(id) = self.doc.selected_bill_id {
                    self.doc.toggle_bill_active(id);
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_ACTIVE, "toggle", "Bill Active", &format!("id={id}"));
                }
            }
            UiTarget::RecInspPosted => {
                if let Some(id) = self.doc.selected_bill_id {
                    self.doc.toggle_bill_posted(id);
                    self.doc.sem_log.log_human(ts, NID_REC_INSP_POSTED, "toggle", "Bill Posted", &format!("id={id}"));
                }
            }
            _ => {}
        }
    }

    fn edit_focused_field(&mut self, vk: u16, mods: u32, input: u32, is_backspace: bool) -> bool {
        let field = self.doc.focus;
        let max_bytes = match field {
            FocusField::Search => 48,
            FocusField::TxDate => 16,
            FocusField::TxAmount | FocusField::BillAmount => 20,
            FocusField::TxPayee | FocusField::BillName => 64,
            FocusField::TxMemo => 96,
            FocusField::BillDay => 4,
            FocusField::None => return false,
        };

        match field {
            FocusField::Search => {
                self.ime.sync(&mut self.doc.filter.search, input);
                let ok = if is_backspace {
                    self.ime.backspace(&mut self.doc.filter.search);
                    true
                } else {
                    self.ime.key(&mut self.doc.filter.search, vk, mods, max_bytes).is_some()
                };
                if ok {
                    self.doc.tx_scroll = 0;
                    self.doc.ensure_visible_tx_selection();
                }
                ok
            }
            FocusField::TxAmount => {
                self.ime.sync(&mut self.doc.tx_amount_buf, input);
                let ok = if is_backspace {
                    self.ime.backspace(&mut self.doc.tx_amount_buf);
                    true
                } else {
                    self.ime.key(&mut self.doc.tx_amount_buf, vk, mods, max_bytes).is_some()
                };
                if ok {
                    let buf = self.doc.tx_amount_buf.clone();
                    if let Some(cents) = crate::model::parse_amount_in_currency(&buf, self.doc.currency) {
                        if self.edit_undo_armed {
                            self.doc.push_undo();
                            self.edit_undo_armed = false;
                        }
                        if let Some(tx) = self.doc.selected_tx_mut() {
                            tx.amount_cents = cents.max(1);
                        }
                    }
                }
                ok
            }
            FocusField::BillAmount => {
                self.ime.sync(&mut self.doc.bill_amount_buf, input);
                let ok = if is_backspace {
                    self.ime.backspace(&mut self.doc.bill_amount_buf);
                    true
                } else {
                    self.ime.key(&mut self.doc.bill_amount_buf, vk, mods, max_bytes).is_some()
                };
                if ok {
                    let buf = self.doc.bill_amount_buf.clone();
                    if let Some(cents) = crate::model::parse_amount_in_currency(&buf, self.doc.currency) {
                        if self.edit_undo_armed {
                            self.doc.push_undo();
                            self.edit_undo_armed = false;
                        }
                        if let Some(b) = self.doc.selected_bill_mut() {
                            b.amount_cents = cents.max(1);
                        }
                    }
                }
                ok
            }
            FocusField::BillDay => {
                self.ime.sync(&mut self.doc.bill_day_buf, input);
                let ok = if is_backspace {
                    self.ime.backspace(&mut self.doc.bill_day_buf);
                    true
                } else {
                    self.ime.key(&mut self.doc.bill_day_buf, vk, mods, max_bytes).is_some()
                };
                if ok {
                    if let Ok(d) = self.doc.bill_day_buf.trim().parse::<u8>() {
                        if self.edit_undo_armed {
                            self.doc.push_undo();
                            self.edit_undo_armed = false;
                        }
                        if let Some(b) = self.doc.selected_bill_mut() {
                            b.due_day = d.clamp(1, 28);
                        }
                    }
                }
                ok
            }
            FocusField::TxDate | FocusField::TxPayee | FocusField::TxMemo => {
                if self.doc.selected_tx().is_none() {
                    return false;
                }
                if self.edit_undo_armed {
                    self.doc.push_undo();
                    self.edit_undo_armed = false;
                }
                if let Some(tx) = self.doc.selected_tx_mut() {
                    let target = match field {
                        FocusField::TxDate => &mut tx.date,
                        FocusField::TxPayee => &mut tx.payee,
                        _ => &mut tx.memo,
                    };
                    self.ime.sync(target, input);
                    if is_backspace {
                        self.ime.backspace(target);
                        return true;
                    }
                    return self.ime.key(target, vk, mods, max_bytes).is_some();
                }
                false
            }
            FocusField::BillName => {
                if self.doc.selected_bill().is_none() {
                    return false;
                }
                if self.edit_undo_armed {
                    self.doc.push_undo();
                    self.edit_undo_armed = false;
                }
                if let Some(b) = self.doc.selected_bill_mut() {
                    self.ime.sync(&mut b.name, input);
                    if is_backspace {
                        self.ime.backspace(&mut b.name);
                        return true;
                    }
                    return self.ime.key(&mut b.name, vk, mods, max_bytes).is_some();
                }
                false
            }
            FocusField::None => false,
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.flush_ime();
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "key.shortcut", "Ctrl+Z", &self.doc.status.clone());
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "key.shortcut", "Ctrl+Y", &self.doc.status.clone());
                        return ok;
                    }
                    b'n' => {
                        self.flush_ime();
                        self.doc.add_transaction();
                        self.set_focus(FocusField::TxPayee);
                        self.doc.sem_log.log_human(ts, NID_LED_ADD_TX, "key.shortcut", "Ctrl+N", &self.doc.status.clone());
                        return true;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_json_to_fs_as(&mut self.fs, LogActor::Human) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "key.shortcut", "Ctrl+S", &self.doc.status.clone());
                        return true;
                    }
                    b'p' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_pdf_to_fs_as(&mut self.fs, LogActor::Human) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_EXPORT_PDF, "key.shortcut", "Ctrl+P", &self.doc.status.clone());
                        return true;
                    }
                    b'f' => {
                        self.doc.set_tab(ViewTab::Ledger);
                        self.set_focus(FocusField::Search);
                        self.doc.sem_log.log_human(ts, NID_LED_SEARCH, "key.shortcut", "Ctrl+F", "focus search");
                        return true;
                    }
                    _ => {}
                }
            }
        }

        if self.doc.focus != FocusField::None {
            let field_nid = match self.doc.focus {
                FocusField::Search => NID_LED_SEARCH,
                FocusField::TxDate => NID_LED_INSP_DATE,
                FocusField::TxAmount => NID_LED_INSP_AMT,
                FocusField::TxPayee => NID_LED_INSP_PAYEE,
                FocusField::TxMemo => NID_LED_INSP_MEMO,
                FocusField::BillName => NID_REC_INSP_NAME,
                FocusField::BillAmount => NID_REC_INSP_AMT,
                FocusField::BillDay => NID_REC_INSP_DAY,
                FocusField::None => 0,
            };
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    self.doc.sem_log.log_human(ts, field_nid, "edit.commit", "field", "done");
                    return true;
                }
                VK_TAB => {
                    let next = match self.doc.focus {
                        FocusField::TxDate => FocusField::TxAmount,
                        FocusField::TxAmount => FocusField::TxPayee,
                        FocusField::TxPayee => FocusField::TxMemo,
                        FocusField::TxMemo => FocusField::TxDate,
                        FocusField::BillName => FocusField::BillAmount,
                        FocusField::BillAmount => FocusField::BillDay,
                        FocusField::BillDay => FocusField::BillName,
                        _ => FocusField::None,
                    };
                    self.set_focus(next);
                    return true;
                }
                VK_BACK => {
                    let ok = self.edit_focused_field(vk, mods, input, true);
                    if ok {
                        self.doc.sem_log.log_human(ts, field_nid, "edit.type", "field", "backspace");
                    }
                    return ok;
                }
                _ => {
                    let ok = self.edit_focused_field(vk, mods, input, false);
                    if ok {
                        self.doc.sem_log.log_human(ts, field_nid, "edit.type", "field", "char");
                    }
                    return ok;
                }
            }
        }

        match vk {
            VK_UP => {
                if self.doc.tab == ViewTab::Ledger {
                    self.doc.scroll_tx(-1);
                    self.doc.sem_log.log_human(ts, NID_LED_TX_SCROLL, "key.scroll", "Up", &format!("offset={}", self.doc.tx_scroll));
                    return true;
                } else if self.doc.tab == ViewTab::Recurring {
                    self.doc.scroll_bills(-1);
                    self.doc.sem_log.log_human(ts, NID_REC_BILL_SCROLL, "key.scroll", "Up", &format!("offset={}", self.doc.bill_scroll));
                    return true;
                }
                false
            }
            VK_DOWN => {
                if self.doc.tab == ViewTab::Ledger {
                    self.doc.scroll_tx(1);
                    self.doc.sem_log.log_human(ts, NID_LED_TX_SCROLL, "key.scroll", "Down", &format!("offset={}", self.doc.tx_scroll));
                    return true;
                } else if self.doc.tab == ViewTab::Recurring {
                    self.doc.scroll_bills(1);
                    self.doc.sem_log.log_human(ts, NID_REC_BILL_SCROLL, "key.scroll", "Down", &format!("offset={}", self.doc.bill_scroll));
                    return true;
                }
                false
            }
            VK_DELETE => {
                if self.doc.tab == ViewTab::Ledger {
                    let ok = self.doc.delete_selected_tx();
                    self.doc.sem_log.log_human(ts, NID_LED_DEL_TX, "key.shortcut", "Delete", &self.doc.status.clone());
                    return ok;
                } else if self.doc.tab == ViewTab::Recurring {
                    let ok = self.doc.delete_selected_bill();
                    self.doc.sem_log.log_human(ts, NID_REC_DEL_BILL, "key.shortcut", "Delete", &self.doc.status.clone());
                    return ok;
                }
                false
            }
            _ => {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    match ch {
                        b'1' => {
                            self.doc.set_tab(ViewTab::Overview);
                            self.doc.sem_log.log_human(ts, NID_TAB_BASE, "key.tab", "Overview", "");
                            return true;
                        }
                        b'2' => {
                            self.doc.set_tab(ViewTab::Ledger);
                            self.doc.sem_log.log_human(ts, NID_TAB_BASE + 1, "key.tab", "Ledger", "");
                            return true;
                        }
                        b'3' => {
                            self.doc.set_tab(ViewTab::Recurring);
                            self.doc.sem_log.log_human(ts, NID_TAB_BASE + 2, "key.tab", "Recurring", "");
                            return true;
                        }
                        _ => {}
                    }
                }
                false
            }
        }
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish: bool) {
        let theme = desktop_theme();
        let palette = theme.palette();
        let metrics = self.doc.compute_metrics();

        let mut surf = client.surface_mut(win);
        widgets::draw_window_frame(&mut surf, &self.font, "LedgerBook — Personal & Studio Finance", win.active, true);
        surf.fill_rect(CONTENT_RECT, c(palette.surface));

        self.draw_toolbar(&mut surf, palette);
        match self.doc.tab {
            ViewTab::Overview => self.draw_overview(&mut surf, palette, &metrics),
            ViewTab::Ledger => self.draw_ledger(&mut surf, palette, &metrics),
            ViewTab::Recurring => self.draw_recurring(&mut surf, palette, &metrics),
        }
        self.draw_status_bar(&mut surf, palette, &metrics);

        drop(surf);
        let _ = client.commit_full(win);
        if publish {
            self.publish_semantic(client, win);
        }
    }

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &Palette,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        accent_override: Option<u32>,
    ) {
        let base_surface = c(p.raised);
        let accent = c(accent_override.unwrap_or(p.accent));
        let bg = if active {
            accent
        } else if hovered {
            mix_rgb(base_surface, accent, 55)
        } else {
            base_surface
        };
        let border = if active {
            accent
        } else if hovered {
            mix_rgb(c(p.line), accent, 140)
        } else {
            c(p.line)
        };
        let fg = if active { c(p.on_selection) } else { c(p.text) };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        draw_text_center_fit(
            surf,
            &self.font,
            if active { Weight::Bold } else { Weight::Regular },
            11,
            rect,
            label,
            fg,
        );
    }

    fn draw_input_box(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &Palette,
        rect: Rect,
        text: &str,
        placeholder: &str,
        focused: bool,
    ) {
        surf.fill_rounded_rect(rect, 4, c(p.inset));
        surf.draw_rounded_outline(rect, 4, if focused { c(p.accent) } else { c(p.line) });
        let max_w = rect.width() - 12;
        let ty = rect.top + (rect.height() - 12) / 2 - 1;
        if text.is_empty() && !focused {
            draw_text_fit(surf, &self.font, Weight::Regular, 11, rect.left + 6, ty, max_w, placeholder, c(p.muted), rect);
        } else {
            let shown = if focused {
                let with_caret = format!("{text}|");
                fit_text_tail(Weight::Regular, 11, &with_caret, max_w)
            } else {
                fit_text_ellipsis(Weight::Regular, 11, text, max_w)
            };
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, rect.left + 6, ty, &shown, c(p.text), rect);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        let tab_labels = [
            String::from("1. Overview"),
            format!("2. Ledger ({})", self.doc.transactions.len()),
            format!("3. Recurring ({})", self.doc.recurring.len()),
        ];
        for (i, lbl) in tab_labels.iter().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::tab_rect(i),
                lbl,
                self.doc.tab.index() == i,
                self.hover == Some(UiTarget::Tab(i)),
                None,
            );
        }

        // Subtle separator
        surf.fill_rect(Rect::from_xywh(340, 41, 1, 18), c(p.line));

        for (i, cur) in Currency::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::currency_rect(i),
                cur.button_label(),
                self.doc.currency == cur,
                self.hover == Some(UiTarget::Currency(i)),
                Some(COL_CYAN),
            );
        }

        surf.fill_rect(Rect::from_xywh(509, 41, 1, 18), c(p.line));

        self.draw_pill_btn(surf, p, layout::undo_rect(), "Undo", false, self.hover == Some(UiTarget::Undo), None);
        self.draw_pill_btn(surf, p, layout::redo_rect(), "Redo", false, self.hover == Some(UiTarget::Redo), None);
        self.draw_pill_btn(surf, p, layout::save_rect(), "Save", false, self.hover == Some(UiTarget::SaveJson), None);
        self.draw_pill_btn(surf, p, layout::load_rect(), "Load", false, self.hover == Some(UiTarget::LoadJson), None);
        self.draw_pill_btn(surf, p, layout::export_csv_rect(), "CSV", false, self.hover == Some(UiTarget::ExportCsv), None);
        self.draw_pill_btn(surf, p, layout::import_bank_rect(), "Imp", false, self.hover == Some(UiTarget::ImportBank), None);
        self.draw_pill_btn(surf, p, layout::export_pdf_rect(), "PDF", false, self.hover == Some(UiTarget::ExportPdf), Some(COL_EMERALD));
        self.draw_pill_btn(surf, p, layout::demo_rect(), "Demo", false, self.hover == Some(UiTarget::ReloadDemo), None);
    }

    // ------------------------------------------------------------------------
    // Tab 1: Overview & Budget
    // ------------------------------------------------------------------------

    fn draw_overview(&self, surf: &mut SurfaceMut<'_>, p: &Palette, m: &OverviewMetrics) {
        let cur = self.doc.currency;

        // 1. Top 4 KPI Cards
        let kpi_defs = [
            (
                "NET WORTH",
                format_money(m.net_worth_cents, cur),
                format!("4 Accounts · {}", if m.trial_balance.balanced { "Dr=Cr OK" } else { "Check" }),
                p.accent,
                p.text,
            ),
            (
                "MONTHLY INCOME",
                format_money_signed(m.monthly_income_cents, cur),
                String::from("Dec 2026 · Inflows"),
                COL_EMERALD,
                COL_EMERALD,
            ),
            (
                "MONTHLY EXPENSE",
                format_money(-m.monthly_expense_cents, cur),
                if m.over_budget_count > 0 {
                    format!("{} envelope(s) OVER!", m.over_budget_count)
                } else {
                    String::from("All envelopes on track")
                },
                COL_CORAL,
                COL_CORAL,
            ),
            (
                "SAVINGS RATE",
                format!("{}%", m.savings_rate_pct),
                format!("Net {} · Ready {}", format_money_compact(m.monthly_net_cents, cur), format_money_compact(m.ready_to_assign_cents, cur)),
                COL_CYAN,
                COL_CYAN,
            ),
        ];

        for (i, (title, big, sub, bar_rgb, val_rgb)) in kpi_defs.iter().enumerate() {
            let r = layout::ov_kpi_rect(i);
            let hovered = self.hover == Some(UiTarget::OvKpi(i));
            let bg = if hovered { mix_rgb(c(p.raised), c(*bar_rgb), 28) } else { c(p.raised) };
            surf.fill_rounded_rect(r, 7, bg);
            surf.fill_rect(Rect::from_xywh(r.left + 8, r.top + 1, r.width() - 16, 3), c(*bar_rgb));
            surf.draw_rounded_outline(r, 7, if hovered { c(*bar_rgb) } else { c(p.line) });

            draw_text_fit(surf, &self.font, Weight::Bold, 10, r.left + 12, r.top + 8, r.width() - 24, title, c(p.muted), r);
            draw_text_fit(surf, &self.font, Weight::Bold, 16, r.left + 12, r.top + 22, r.width() - 24, big, c(*val_rgb), r);
            draw_text_fit(surf, &self.font, Weight::Regular, 10, r.left + 12, r.top + 43, r.width() - 24, sub, c(p.muted), r);
        }

        // 2. Left Panel A: Zero-Based Budget Envelopes
        surf.fill_rounded_rect(OV_ENV_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(OV_ENV_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            OV_ENV_PANEL.left + 10,
            OV_ENV_PANEL.top + 8,
            230,
            "Zero-Based Budget Envelopes",
            c(p.text),
            OV_ENV_PANEL,
        );
        let ready_txt = format!("Ready: {}", format_money(m.ready_to_assign_cents, cur));
        let ready_col = if m.ready_to_assign_cents < 0 { c(COL_CORAL) } else { c(COL_EMERALD) };
        draw_text_right_fit(
            surf,
            &self.font,
            Weight::Bold,
            11,
            layout::ov_env_quick_add_rect().left - 8,
            OV_ENV_PANEL.top + 9,
            150,
            &ready_txt,
            ready_col,
            OV_ENV_PANEL,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::ov_env_quick_add_rect(),
            "+ Tx",
            false,
            self.hover == Some(UiTarget::OvQuickAddTx),
            Some(COL_EMERALD),
        );

        for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
            let row = layout::ov_env_row_rect(i);
            let selected = self.doc.selected_envelope == i;
            let hovered = self.hover == Some(UiTarget::OvEnvRow(i));
            let row_bg = if selected {
                mix_rgb(c(p.inset), c(env.category.color_rgb()), 34)
            } else if hovered {
                mix_rgb(c(p.inset), c(p.accent), 22)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(row, 5, row_bg);
            surf.draw_rounded_outline(
                row,
                5,
                if env.over_budget {
                    c(COL_CORAL)
                } else if selected {
                    c(env.category.color_rgb())
                } else {
                    c(p.line)
                },
            );

            // Color dot + Category name
            surf.fill_circle(row.left + 10, row.top + 11, 4, c(env.category.color_rgb()), row);
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                11,
                row.left + 20,
                row.top + 4,
                115,
                env.category.name(),
                c(p.text),
                row,
            );

            // Over-budget warning badge!
            if env.over_budget {
                let badge = Rect::from_xywh(row.left + 126, row.top + 3, 98, 15);
                surf.fill_rounded_rect(badge, 4, mix_rgb(c(p.inset), c(COL_CORAL), 195));
                let over_txt = format!("OVER +{}", format_money_compact(-env.remaining_cents, cur));
                draw_text_center_fit(surf, &self.font, Weight::Bold, 10, badge, &over_txt, c(0xFFFFFF));
            } else if env.fill_pct >= 90 {
                let badge = Rect::from_xywh(row.left + 126, row.top + 3, 72, 15);
                surf.fill_rounded_rect(badge, 4, mix_rgb(c(p.inset), c(COL_AMBER), 160));
                draw_text_center_fit(surf, &self.font, Weight::Bold, 10, badge, "NEAR CAP", c(0x111827));
            }

            // Spent / Budget right-aligned
            let ratio_txt = format!(
                "{} / {}",
                format_money(env.spent_cents, cur),
                format_money(env.budgeted_cents, cur)
            );
            draw_text_right_fit(
                surf,
                &self.font,
                Weight::Regular,
                11,
                row.right - 8,
                row.top + 4,
                148,
                &ratio_txt,
                if env.over_budget { c(COL_CORAL) } else { c(p.text) },
                row,
            );

            // Progress fill bar
            let bar_track = Rect::from_xywh(row.left + 10, row.top + 24, row.width() - 56, 8);
            surf.fill_rounded_rect(bar_track, 4, mix_rgb(c(p.surface), c(p.line), 110));
            let fill_w = ((env.fill_pct.clamp(0, 100) * bar_track.width()) / 100).max(if env.spent_cents > 0 { 4 } else { 0 });
            let fill_col = if env.over_budget {
                c(COL_CORAL)
            } else if env.fill_pct >= 88 {
                c(COL_AMBER)
            } else {
                c(env.category.color_rgb())
            };
            if fill_w > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar_track.left, bar_track.top, fill_w.min(bar_track.width()), bar_track.height()),
                    4,
                    fill_col,
                );
            }
            let pct_txt = format!("{}%", env.fill_pct);
            draw_text_right_fit(
                surf,
                &self.font,
                Weight::Bold,
                10,
                row.right - 8,
                row.top + 21,
                38,
                &pct_txt,
                if env.over_budget { c(COL_CORAL) } else { c(p.muted) },
                row,
            );

            self.draw_pill_btn(
                surf,
                p,
                layout::ov_env_dec_rect(i),
                "-50",
                false,
                self.hover == Some(UiTarget::OvEnvDec(i)),
                None,
            );
            self.draw_pill_btn(
                surf,
                p,
                layout::ov_env_inc_rect(i),
                "+50",
                false,
                self.hover == Some(UiTarget::OvEnvInc(i)),
                None,
            );
        }

        // 3. Left Panel B: 4 Accounts Summary Strip
        surf.fill_rounded_rect(OV_ACCT_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(OV_ACCT_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            OV_ACCT_PANEL.left + 10,
            OV_ACCT_PANEL.top + 6,
            260,
            "Accounts & Double-Entry Balances",
            c(p.text),
            OV_ACCT_PANEL,
        );
        let tb_txt = if m.trial_balance.balanced { "Trial Balance: Dr=Cr OK" } else { "Trial Balance: CHECK" };
        draw_text_right_fit(
            surf,
            &self.font,
            Weight::Bold,
            10,
            OV_ACCT_PANEL.right - 10,
            OV_ACCT_PANEL.top + 8,
            170,
            tb_txt,
            if m.trial_balance.balanced { c(COL_EMERALD) } else { c(COL_CORAL) },
            OV_ACCT_PANEL,
        );

        for (i, acct) in self.doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
            let r = layout::ov_account_card_rect(i);
            let hovered = self.hover == Some(UiTarget::OvAccountCard(i));
            let bal = m.account_balances.get(i).copied().unwrap_or(acct.opening_cents);
            let bg = if hovered { mix_rgb(c(p.inset), c(acct.accent_rgb), 38) } else { c(p.inset) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 5, 3, r.height() - 10), c(acct.accent_rgb));
            surf.draw_rounded_outline(r, 5, if hovered { c(acct.accent_rgb) } else { c(p.line) });

            draw_text_fit(surf, &self.font, Weight::Bold, 11, r.left + 10, r.top + 4, 110, &acct.name, c(p.text), r);
            draw_text_fit(surf, &self.font, Weight::Regular, 10, r.left + 10, r.top + 19, 80, acct.kind.label(), c(p.muted), r);
            draw_text_right_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.right - 8,
                r.top + 10,
                110,
                &format_money(bal, cur),
                if bal < 0 { c(COL_CORAL) } else { c(p.text) },
                r,
            );
        }

        // 4. Right Panel C: Category Spending Breakdown (Pure-Integer Donut Ring + Shares / Bars)
        surf.fill_rounded_rect(OV_CAT_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(OV_CAT_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            OV_CAT_PANEL.left + 10,
            OV_CAT_PANEL.top + 6,
            260,
            "Category Spending Breakdown",
            c(p.text),
            OV_CAT_PANEL,
        );
        let toggle_lbl = match self.doc.chart_mode {
            ChartMode::Donut => "View: Ring",
            ChartMode::Bars => "View: Bars",
        };
        self.draw_pill_btn(
            surf,
            p,
            layout::ov_chart_toggle_rect(),
            toggle_lbl,
            false,
            self.hover == Some(UiTarget::OvChartToggle),
            None,
        );

        let total_spent: i64 = m.envelopes.iter().map(|e| e.spent_cents).sum();
        self.draw_donut_ring(surf, p, m, total_spent);

        for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
            let r = layout::ov_cat_row_rect(i);
            let hovered = self.hover == Some(UiTarget::OvCatRow(i));
            let selected = self.doc.selected_envelope == i;
            if hovered || selected {
                surf.fill_rounded_rect(r, 4, mix_rgb(c(p.inset), c(env.category.color_rgb()), if selected { 40 } else { 25 }));
            }
            surf.fill_circle(r.left + 7, r.top + 10, 4, c(env.category.color_rgb()), r);
            draw_text_fit(surf, &self.font, Weight::Regular, 11, r.left + 16, r.top + 4, 88, env.category.short(), c(p.text), r);

            // Mini share bar
            let share = pct_i32(env.spent_cents, total_spent).clamp(0, 100);
            let bar_r = Rect::from_xywh(r.left + 102, r.top + 7, 56, 7);
            surf.fill_rounded_rect(bar_r, 3, c(p.inset));
            let bw = (share * bar_r.width()) / 100;
            if bw > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar_r.left, bar_r.top, bw.max(3).min(bar_r.width()), bar_r.height()),
                    3,
                    c(env.category.color_rgb()),
                );
            }
            let right_lbl = format!("{}% {}", share, format_money_compact(env.spent_cents, cur));
            draw_text_right_fit(surf, &self.font, Weight::Bold, 10, r.right - 4, r.top + 5, 86, &right_lbl, c(p.text), r);
        }

        // 5. Right Panel D: 6-Month Income vs Expense Trend Bars
        surf.fill_rounded_rect(OV_TREND_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(OV_TREND_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            OV_TREND_PANEL.left + 10,
            OV_TREND_PANEL.top + 6,
            230,
            "6-Month Income vs Expense",
            c(p.text),
            OV_TREND_PANEL,
        );
        // Legend dots
        surf.fill_rect(Rect::from_xywh(742, 344, 8, 8), c(COL_EMERALD));
        draw_text_fit(surf, &self.font, Weight::Regular, 10, 754, 341, 45, "Income", c(p.muted), OV_TREND_PANEL);
        surf.fill_rect(Rect::from_xywh(804, 344, 8, 8), c(COL_CORAL));
        draw_text_fit(surf, &self.font, Weight::Regular, 10, 816, 341, 50, "Expense", c(p.muted), OV_TREND_PANEL);

        let max_mo = m
            .trend
            .iter()
            .flat_map(|t| [t.income_cents, t.expense_cents])
            .max()
            .unwrap_or(100_000)
            .max(10_000);

        // Subtle horizontal reference gridlines
        for g in 0..3 {
            let gy = 382 + g * 28;
            surf.fill_rect(Rect::from_xywh(486, gy, 378, 1), mix_rgb(c(p.raised), c(p.line), 90));
        }

        for (i, mt) in m.trend.iter().take(TREND_MONTHS).enumerate() {
            let col = layout::ov_trend_month_rect(i);
            let selected = self.doc.selected_trend_month == i;
            let hovered = self.hover == Some(UiTarget::OvTrendMonth(i));
            if selected || hovered {
                surf.fill_rounded_rect(col, 5, mix_rgb(c(p.inset), c(p.accent), if selected { 45 } else { 22 }));
            }
            let base_y = col.bottom - 30;
            let max_h = 84;
            let inc_h = (((mt.income_cents.max(0) * max_h as i64) / max_mo) as i32).clamp(4, max_h);
            let exp_h = (((mt.expense_cents.max(0) * max_h as i64) / max_mo) as i32).clamp(4, max_h);

            let bar_w = 18;
            let inc_x = col.left + 9;
            let exp_x = col.left + 31;
            surf.fill_rounded_rect(Rect::from_xywh(inc_x, base_y - inc_h, bar_w, inc_h), 3, c(COL_EMERALD));
            surf.fill_rounded_rect(Rect::from_xywh(exp_x, base_y - exp_h, bar_w, exp_h), 3, c(COL_CORAL));
            surf.fill_rect(Rect::from_xywh(col.left + 4, base_y, col.width() - 8, 1), c(p.line));

            draw_text_center_fit(
                surf,
                &self.font,
                if selected { Weight::Bold } else { Weight::Regular },
                10,
                Rect::from_xywh(col.left, base_y + 2, col.width(), 14),
                &mt.label,
                if selected { c(p.text) } else { c(p.muted) },
            );
            let net = mt.income_cents - mt.expense_cents;
            draw_text_center_fit(
                surf,
                &self.font,
                Weight::Regular,
                9,
                Rect::from_xywh(col.left, base_y + 15, col.width(), 13),
                &format_money_compact(net, cur),
                if net >= 0 { c(COL_EMERALD) } else { c(COL_CORAL) },
            );
        }

        // 6. Right Panel E: Quick Actions Strip
        surf.fill_rounded_rect(OV_QUICK_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(OV_QUICK_PANEL, 7, c(p.line));
        let (due_n, _) = self.doc.recurring_due_summary();
        let qa_labels = [
            String::from("+ Add Tx"),
            format!("Post Bills ({due_n})"),
            String::from("Export PDF"),
            String::from("Reconcile"),
        ];
        let qa_accents = [Some(COL_EMERALD), Some(COL_AMBER), Some(p.accent), Some(COL_CYAN)];
        for i in 0..4 {
            self.draw_pill_btn(
                surf,
                p,
                layout::ov_quick_action_rect(i),
                &qa_labels[i],
                i == 1 && due_n > 0,
                self.hover == Some(UiTarget::OvQuickAction(i)),
                qa_accents[i],
            );
        }
    }

    /// Pure-integer Donut Ring Chart (or vertical mini-bars comparison in `Bars` mode).
    fn draw_donut_ring(&self, surf: &mut SurfaceMut<'_>, p: &Palette, m: &OverviewMetrics, total: i64) {
        let area = layout::ov_donut_area_rect();
        if self.doc.chart_mode == ChartMode::Bars {
            // Alternate view: Budget vs Spent mini vertical comparison bars inside left chart area
            surf.fill_rounded_rect(area, 6, c(p.inset));
            let max_v = m
                .envelopes
                .iter()
                .flat_map(|e| [e.budgeted_cents, e.spent_cents])
                .max()
                .unwrap_or(100_000)
                .max(10_000);
            let base_y = area.bottom - 18;
            let max_h = area.height() - 32;
            for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
                let bx = area.left + 6 + (i as i32) * 19;
                let bh = (((env.budgeted_cents.max(0) * max_h as i64) / max_v) as i32).clamp(3, max_h);
                let sh = (((env.spent_cents.max(0) * max_h as i64) / max_v) as i32).clamp(3, max_h);
                surf.fill_rect(Rect::from_xywh(bx, base_y - bh, 7, bh), mix_rgb(c(p.inset), c(p.muted), 130));
                surf.fill_rect(
                    Rect::from_xywh(bx + 8, base_y - sh, 7, sh),
                    if env.over_budget { c(COL_CORAL) } else { c(env.category.color_rgb()) },
                );
            }
            draw_text_center_fit(
                surf,
                &self.font,
                Weight::Regular,
                9,
                Rect::from_xywh(area.left, base_y + 2, area.width(), 14),
                "Budget vs Spent",
                c(p.muted),
            );
            return;
        }

        let cx = area.left + area.width() / 2;
        let cy = area.top + area.height() / 2;
        let r_outer: i32 = 52;
        let r_inner: i32 = 31;
        let r_out2 = r_outer * r_outer;
        let r_in2 = r_inner * r_inner;

        // Build cumulative angle table `[0..360)` in pure integer math
        let mut segs: [(i32, i32, u32); ENVELOPE_COUNT] = [(0, 0, 0); ENVELOPE_COUNT];
        let mut cum: i64 = 0;
        let mut prev_deg: i32 = 0;
        let last_non_zero = m.envelopes.iter().rposition(|e| e.spent_cents > 0);
        for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
            cum += env.spent_cents.max(0);
            let end_deg = if total <= 0 {
                0
            } else if Some(i) == last_non_zero {
                360
            } else {
                ((cum * 360) / total) as i32
            };
            segs[i] = (prev_deg, end_deg, env.category.color_rgb());
            prev_deg = end_deg;
        }

        let bg = c(p.raised);
        for py in (cy - r_outer)..=(cy + r_outer) {
            let dy = py - cy;
            let dy2 = dy * dy;
            for px in (cx - r_outer)..=(cx + r_outer) {
                let dx = px - cx;
                let d2 = dx * dx + dy2;
                if d2 >= r_in2 && d2 <= r_out2 {
                    let deg = clockwise_deg_from_top(dx, dy);
                    let mut col = mix_rgb(bg, c(p.line), 120);
                    for &(s, e, rgb) in &segs {
                        if deg >= s && deg < e {
                            let span = e - s;
                            if span > 10 && (deg == s || deg + 1 == e) {
                                col = mix_rgb(bg, c(rgb), 110);
                            } else {
                                col = c(rgb);
                            }
                            break;
                        }
                    }
                    surf.put_rgb(px, py, col);
                }
            }
        }

        // Center donut readout
        let center_top = Rect::from_xywh(cx - 28, cy - 14, 56, 16);
        let center_bot = Rect::from_xywh(cx - 28, cy + 2, 56, 13);
        draw_text_center_fit(
            surf,
            &self.font,
            Weight::Bold,
            11,
            center_top,
            &format_money_compact(total, self.doc.currency),
            c(p.text),
        );
        draw_text_center_fit(surf, &self.font, Weight::Regular, 9, center_bot, "tracked", c(p.muted));
    }

    // ------------------------------------------------------------------------
    // Tab 2: Transactions Ledger
    // ------------------------------------------------------------------------

    fn draw_ledger(&self, surf: &mut SurfaceMut<'_>, p: &Palette, m: &OverviewMetrics) {
        let cur = self.doc.currency;

        // Filter Row 1
        self.draw_input_box(
            surf,
            p,
            layout::led_search_rect(),
            &self.doc.filter.search,
            "Search payee, memo, cat...",
            self.doc.focus == FocusField::Search,
        );

        self.draw_pill_btn(
            surf,
            p,
            layout::led_acct_filter_rect(0),
            "All",
            self.doc.filter.account_id.is_none(),
            self.hover == Some(UiTarget::LedAcctFilter(0)),
            None,
        );
        for (i, a) in self.doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::led_acct_filter_rect(i + 1),
                &a.short_name,
                self.doc.filter.account_id == Some(a.id),
                self.hover == Some(UiTarget::LedAcctFilter(i + 1)),
                Some(a.accent_rgb),
            );
        }

        let type_labels = ["All", "Exp", "Inc", "Xfer"];
        for (i, lbl) in type_labels.iter().enumerate() {
            let active = if i == 0 {
                self.doc.filter.tx_type.is_none()
            } else {
                self.doc.filter.tx_type == Some(TxType::from_index(i - 1))
            };
            self.draw_pill_btn(
                surf,
                p,
                layout::led_type_filter_rect(i),
                lbl,
                active,
                self.hover == Some(UiTarget::LedTypeFilter(i)),
                None,
            );
        }

        self.draw_pill_btn(surf, p, layout::led_add_tx_rect(), "+ New Tx", true, self.hover == Some(UiTarget::LedAddTx), Some(COL_EMERALD));
        self.draw_pill_btn(surf, p, layout::led_dup_tx_rect(), "Dup", false, self.hover == Some(UiTarget::LedDupTx), None);
        self.draw_pill_btn(surf, p, layout::led_del_tx_rect(), "Del", false, self.hover == Some(UiTarget::LedDelTx), Some(COL_CORAL));
        self.draw_pill_btn(surf, p, layout::led_reset_flt_rect(), "Reset Filters", false, self.hover == Some(UiTarget::LedResetFilters), None);

        // Filter Row 2
        self.draw_pill_btn(
            surf,
            p,
            layout::led_cat_filter_rect(0),
            "All",
            self.doc.filter.category.is_none(),
            self.hover == Some(UiTarget::LedCatFilter(0)),
            None,
        );
        for (i, cat) in Category::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::led_cat_filter_rect(i + 1),
                cat.short(),
                self.doc.filter.category == Some(cat),
                self.hover == Some(UiTarget::LedCatFilter(i + 1)),
                Some(cat.color_rgb()),
            );
        }
        self.draw_pill_btn(
            surf,
            p,
            layout::led_unrec_toggle_rect(),
            if self.doc.filter.unreconciled_only { "[x] Unrec" } else { "[ ] Unrec" },
            self.doc.filter.unreconciled_only,
            self.hover == Some(UiTarget::LedUnrecToggle),
            Some(COL_AMBER),
        );
        self.draw_pill_btn(surf, p, layout::led_scroll_up_rect(), "^", false, self.hover == Some(UiTarget::LedScrollUp), None);
        self.draw_pill_btn(surf, p, layout::led_scroll_dn_rect(), "v", false, self.hover == Some(UiTarget::LedScrollDown), None);

        let filtered_len = self.doc.filtered_tx_indices().len();
        let sum_r = layout::led_summary_label_rect();
        let sum_txt = format!(
            "{}/{} tx · Trial Bal {}",
            filtered_len,
            self.doc.transactions.len(),
            if m.trial_balance.balanced { "Dr=Cr OK" } else { "CHECK" }
        );
        draw_text_right_fit(
            surf,
            &self.font,
            Weight::Bold,
            11,
            sum_r.right - 2,
            sum_r.top + 5,
            sum_r.width() - 4,
            &sum_txt,
            if m.trial_balance.balanced { c(COL_EMERALD) } else { c(COL_CORAL) },
            sum_r,
        );

        // Left Register Table
        surf.fill_rounded_rect(LED_REGISTER_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(LED_REGISTER_PANEL, 7, c(p.line));
        let hdr = Rect::from_xywh(LED_REGISTER_PANEL.left + 2, LED_REGISTER_PANEL.top + 2, LED_REGISTER_PANEL.width() - 4, 22);
        surf.fill_rect(hdr, c(p.bar));
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 18, hdr.top + 5, 58, "DATE", c(p.muted), hdr);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 82, hdr.top + 5, 220, "PAYEE & DOUBLE-ENTRY LEGS", c(p.muted), hdr);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 314, hdr.top + 5, 76, "ACCOUNT", c(p.muted), hdr);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 394, hdr.top + 5, 68, "CATEGORY", c(p.muted), hdr);
        draw_text_right_fit(surf, &self.font, Weight::Bold, 10, 544, hdr.top + 5, 78, "AMOUNT", c(p.muted), hdr);
        draw_text_center_fit(surf, &self.font, Weight::Bold, 10, Rect::from_xywh(552, hdr.top + 2, 32, 18), "REC", c(p.muted));

        let vis = self.doc.visible_tx_indices();
        if vis.is_empty() {
            draw_text_center_fit(
                surf,
                &self.font,
                Weight::Regular,
                12,
                LED_REGISTER_PANEL,
                "No transactions match active filters — click Reset Filters or + New Tx",
                c(p.muted),
            );
        }

        for (slot, &ti) in vis.iter().enumerate() {
            let tx = &self.doc.transactions[ti];
            let r = layout::led_tx_row_rect(slot);
            let selected = self.doc.selected_tx_id == Some(tx.id);
            let hovered = self.hover == Some(UiTarget::LedTxRow(slot));
            let row_bg = if selected {
                mix_rgb(c(p.inset), c(p.accent), 50)
            } else if hovered {
                mix_rgb(c(p.inset), c(p.accent), 22)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 5, row_bg);
            surf.draw_rounded_outline(r, 5, if selected { c(p.accent) } else { c(p.line) });

            let short_date = if tx.date.len() >= 10 { &tx.date[5..10] } else { tx.date.as_str() };
            draw_text_fit(surf, &self.font, Weight::Regular, 11, r.left + 6, r.top + 4, 54, short_date, c(p.muted), r);
            draw_text_fit(surf, &self.font, Weight::Bold, 11, r.left + 66, r.top + 3, 232, &tx.payee, c(p.text), r);

            // Second micro-line: authentic double-entry Dr / Cr legs!
            let legs = tx.postings(&self.doc.accounts);
            let leg_txt = format!("Dr {}  /  Cr {}", legs[0].ledger_account, legs[1].ledger_account);
            draw_text_fit(surf, &self.font, Weight::Regular, 9, r.left + 66, r.top + 19, 390, &leg_txt, c(p.muted), r);

            draw_text_fit(
                surf,
                &self.font,
                Weight::Regular,
                10,
                r.left + 302,
                r.top + 4,
                76,
                self.doc.account_short(tx.account_id),
                c(p.text),
                r,
            );
            let cat_pill = Rect::from_xywh(r.left + 382, r.top + 3, 68, 16);
            surf.fill_rounded_rect(cat_pill, 4, mix_rgb(c(p.inset), c(tx.category.color_rgb()), 150));
            draw_text_center_fit(surf, &self.font, Weight::Bold, 9, cat_pill, tx.category.short(), c(0xFFFFFF));

            let (amt_str, amt_col) = match tx.tx_type {
                TxType::Expense => (format_money(-tx.amount_cents, cur), c(COL_CORAL)),
                TxType::Income => (format_money_signed(tx.amount_cents, cur), c(COL_EMERALD)),
                TxType::Transfer => (format!("->{}", format_money(tx.amount_cents, cur)), c(COL_CYAN)),
            };
            draw_text_right_fit(surf, &self.font, Weight::Bold, 11, r.right - 6, r.top + 4, 86, &amt_str, amt_col, r);

            let rec_r = layout::led_tx_rec_rect(slot);
            self.draw_pill_btn(
                surf,
                p,
                rec_r,
                if tx.reconciled { "R" } else { "-" },
                tx.reconciled,
                self.hover == Some(UiTarget::LedTxReconcile(slot)),
                Some(COL_EMERALD),
            );
        }

        // Right Double-Entry Inspector
        surf.fill_rounded_rect(LED_INSPECTOR_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(LED_INSPECTOR_PANEL, 7, c(p.line));
        let hdr_title = if let Some(tx) = self.doc.selected_tx() {
            format!("Double-Entry Editor · Tx #{}", tx.id)
        } else {
            String::from("Double-Entry Editor")
        };
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            LED_INSPECTOR_PANEL.left + 10,
            LED_INSPECTOR_PANEL.top + 8,
            LED_INSPECTOR_PANEL.width() - 20,
            &hdr_title,
            c(p.text),
            LED_INSPECTOR_PANEL,
        );

        let (date_v, payee_v, memo_v, cur_ty, cur_acct, cur_cat, cur_dest, cur_rec) =
            if let Some(tx) = self.doc.selected_tx() {
                (
                    tx.date.as_str(),
                    tx.payee.as_str(),
                    tx.memo.as_str(),
                    tx.tx_type,
                    tx.account_id,
                    tx.category,
                    tx.transfer_to_id,
                    tx.reconciled,
                )
            } else {
                ("", "", "", TxType::Expense, 0, Category::Food, 0, false)
            };

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 166, 110, "Date (YYYY-MM-DD)", c(p.muted), LED_INSPECTOR_PANEL);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 724, 166, 138, &format!("Amount ({})", cur.code()), c(p.muted), LED_INSPECTOR_PANEL);
        self.draw_input_box(surf, p, layout::led_insp_date_rect(), date_v, "2026-12-22", self.doc.focus == FocusField::TxDate);
        self.draw_input_box(surf, p, layout::led_insp_amt_rect(), &self.doc.tx_amount_buf, "0.00", self.doc.focus == FocusField::TxAmount);

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 208, 120, "Payee / Merchant", c(p.muted), LED_INSPECTOR_PANEL);
        self.draw_input_box(surf, p, layout::led_insp_payee_rect(), payee_v, "Payee name...", self.doc.focus == FocusField::TxPayee);

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 250, 120, "Memo / Reference", c(p.muted), LED_INSPECTOR_PANEL);
        self.draw_input_box(surf, p, layout::led_insp_memo_rect(), memo_v, "Notes...", self.doc.focus == FocusField::TxMemo);

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 291, 140, "Entry Type", c(p.muted), LED_INSPECTOR_PANEL);
        for (i, ty) in TxType::ALL.iter().copied().enumerate() {
            let accent = match ty {
                TxType::Expense => Some(COL_CORAL),
                TxType::Income => Some(COL_EMERALD),
                TxType::Transfer => Some(COL_CYAN),
            };
            self.draw_pill_btn(
                surf,
                p,
                layout::led_insp_type_rect(i),
                ty.label(),
                cur_ty == ty,
                self.hover == Some(UiTarget::LedInspType(i)),
                accent,
            );
        }

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 331, 140, "Primary Account", c(p.muted), LED_INSPECTOR_PANEL);
        for (i, a) in self.doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::led_insp_acct_rect(i),
                &a.short_name,
                cur_acct == a.id,
                self.hover == Some(UiTarget::LedInspAcct(i)),
                Some(a.accent_rgb),
            );
        }

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 604, 371, 128, "Category (Click)", c(p.muted), LED_INSPECTOR_PANEL);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 740, 371, 124, "Transfer Dest", c(p.muted), LED_INSPECTOR_PANEL);
        self.draw_pill_btn(
            surf,
            p,
            layout::led_insp_cat_rect(),
            &format!("{} >", cur_cat.short()),
            true,
            self.hover == Some(UiTarget::LedInspCatCycle),
            Some(cur_cat.color_rgb()),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::led_insp_dest_rect(),
            &format!("To: {}", self.doc.account_short(cur_dest)),
            cur_ty == TxType::Transfer,
            self.hover == Some(UiTarget::LedInspDestCycle),
            Some(COL_CYAN),
        );

        self.draw_pill_btn(
            surf,
            p,
            layout::led_insp_rec_rect(),
            if cur_rec { "[x] Reconciled with Bank Statement" } else { "[ ] Pending Reconciliation" },
            cur_rec,
            self.hover == Some(UiTarget::LedInspReconcile),
            Some(COL_EMERALD),
        );

        // Double-Entry Journal Posting Box
        let jr = layout::led_insp_journal_rect();
        surf.fill_rounded_rect(jr, 6, c(p.inset));
        surf.draw_rounded_outline(jr, 6, c(p.line));
        draw_text_fit(surf, &self.font, Weight::Bold, 10, jr.left + 8, jr.top + 6, jr.width() - 16, "DOUBLE-ENTRY JOURNAL POSTINGS", c(p.muted), jr);
        if let Some(tx) = self.doc.selected_tx() {
            let legs = tx.postings(&self.doc.accounts);
            draw_text_fit(surf, &self.font, Weight::Bold, 10, jr.left + 8, jr.top + 24, 154, &format!("DR  {}", legs[0].ledger_account), c(COL_EMERALD), jr);
            draw_text_right_fit(surf, &self.font, Weight::Bold, 10, jr.right - 8, jr.top + 24, 90, &format_money(legs[0].amount_cents, cur), c(COL_EMERALD), jr);

            draw_text_fit(surf, &self.font, Weight::Bold, 10, jr.left + 8, jr.top + 42, 154, &format!("CR  {}", legs[1].ledger_account), c(COL_CORAL), jr);
            draw_text_right_fit(surf, &self.font, Weight::Bold, 10, jr.right - 8, jr.top + 42, 90, &format_money(-legs[1].amount_cents, cur), c(COL_CORAL), jr);

            surf.fill_rect(Rect::from_xywh(jr.left + 8, jr.top + 62, jr.width() - 16, 1), c(p.line));
            let sum = legs[0].amount_cents + legs[1].amount_cents;
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                10,
                jr.left + 8,
                jr.top + 70,
                jr.width() - 16,
                &format!("Invariant Dr+Cr = {}  (Balanced)", format_money(sum, cur)),
                c(COL_CYAN),
                jr,
            );
        }
    }

    // ------------------------------------------------------------------------
    // Tab 3: Subscriptions & Recurring
    // ------------------------------------------------------------------------

    fn draw_recurring(&self, surf: &mut SurfaceMut<'_>, p: &Palette, m: &OverviewMetrics) {
        let cur = self.doc.currency;
        let monthly = self.doc.recurring_monthly_burn_cents();
        let annual = monthly.saturating_mul(12);
        let (due_cnt, due_total) = self.doc.recurring_due_summary();

        let kpis = [
            ("MONTHLY RECURRING BURN", format_money(monthly, cur), format!("{} active schedules", self.doc.recurring.iter().filter(|b| b.active).count()), COL_AMBER),
            ("ANNUALIZED RUN RATE", format_money(annual, cur), String::from("12-month fixed projection"), p.accent),
            ("DUE THIS MONTH", format_money(due_total, cur), format!("{due_cnt} unposted bill(s) ready"), if due_cnt > 0 { COL_CORAL } else { COL_EMERALD }),
        ];
        for (i, (title, val, sub, rgb)) in kpis.iter().enumerate() {
            let r = layout::rec_kpi_rect(i);
            surf.fill_rounded_rect(r, 7, c(p.raised));
            surf.fill_rect(Rect::from_xywh(r.left + 8, r.top + 1, r.width() - 16, 3), c(*rgb));
            surf.draw_rounded_outline(r, 7, c(p.line));
            draw_text_fit(surf, &self.font, Weight::Bold, 10, r.left + 10, r.top + 8, r.width() - 20, title, c(p.muted), r);
            draw_text_fit(surf, &self.font, Weight::Bold, 15, r.left + 10, r.top + 22, r.width() - 20, val, c(*rgb), r);
            draw_text_fit(surf, &self.font, Weight::Regular, 10, r.left + 10, r.top + 43, r.width() - 20, sub, c(p.muted), r);
        }

        self.draw_pill_btn(
            surf,
            p,
            layout::rec_post_all_rect(),
            &format!("Post Due Bills ({due_cnt})"),
            due_cnt > 0,
            self.hover == Some(UiTarget::RecPostAll),
            Some(COL_EMERALD),
        );
        self.draw_pill_btn(surf, p, layout::rec_reset_cycle_rect(), "Reset Cycle", false, self.hover == Some(UiTarget::RecResetCycle), None);
        self.draw_pill_btn(surf, p, layout::rec_add_bill_rect(), "+ Add Bill", false, self.hover == Some(UiTarget::RecAddBill), Some(p.accent));
        self.draw_pill_btn(surf, p, layout::rec_del_bill_rect(), "Delete Bill", false, self.hover == Some(UiTarget::RecDelBill), Some(COL_CORAL));

        // Left Schedule List
        surf.fill_rounded_rect(REC_LIST_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(REC_LIST_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            REC_LIST_PANEL.left + 10,
            REC_LIST_PANEL.top + 7,
            400,
            "Monthly Recurring Bills & Subscriptions Schedule",
            c(p.text),
            REC_LIST_PANEL,
        );
        self.draw_pill_btn(surf, p, layout::rec_scroll_up_rect(), "^", false, self.hover == Some(UiTarget::RecScrollUp), None);
        self.draw_pill_btn(surf, p, layout::rec_scroll_dn_rect(), "v", false, self.hover == Some(UiTarget::RecScrollDown), None);

        let vis = self.doc.visible_bill_indices();
        for (slot, &bi) in vis.iter().enumerate() {
            let b = &self.doc.recurring[bi];
            let r = layout::rec_bill_row_rect(slot);
            let selected = self.doc.selected_bill_id == Some(b.id);
            let hovered = self.hover == Some(UiTarget::RecBillRow(slot));
            let bg = if selected {
                mix_rgb(c(p.inset), c(p.accent), 46)
            } else if hovered {
                mix_rgb(c(p.inset), c(p.accent), 22)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 6, bg);
            surf.draw_rounded_outline(r, 6, if selected { c(p.accent) } else { c(p.line) });

            let day_badge = Rect::from_xywh(r.left + 6, r.top + 8, 46, 26);
            surf.fill_rounded_rect(day_badge, 4, mix_rgb(c(p.surface), c(b.category.color_rgb()), 90));
            draw_text_center_fit(surf, &self.font, Weight::Bold, 10, day_badge, &format!("Day {:02}", b.due_day), c(p.text));

            draw_text_fit(surf, &self.font, Weight::Bold, 11, r.left + 58, r.top + 5, 220, &b.name, c(p.text), r);
            draw_text_fit(
                surf,
                &self.font,
                Weight::Regular,
                10,
                r.left + 58,
                r.top + 22,
                190,
                &format!("{} · {}", self.doc.account_name(b.account_id), b.category.name()),
                c(p.muted),
                r,
            );

            // Status pill
            let (st_txt, st_rgb) = if !b.active {
                ("PAUSED", p.muted)
            } else if b.posted_this_month {
                ("POSTED", COL_EMERALD)
            } else {
                ("DUE", COL_AMBER)
            };
            let st_r = Rect::from_xywh(r.left + 256, r.top + 21, 56, 15);
            surf.fill_rounded_rect(st_r, 4, mix_rgb(c(p.inset), c(st_rgb), 160));
            draw_text_center_fit(surf, &self.font, Weight::Bold, 9, st_r, st_txt, c(0xFFFFFF));

            draw_text_right_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.right - 8,
                r.top + 12,
                92,
                &format_money(b.amount_cents, cur),
                c(p.text),
                r,
            );

            self.draw_pill_btn(
                surf,
                p,
                layout::rec_bill_active_rect(slot),
                if b.active { "Active" } else { "Paused" },
                b.active,
                self.hover == Some(UiTarget::RecBillActive(slot)),
                Some(COL_CYAN),
            );
            self.draw_pill_btn(
                surf,
                p,
                layout::rec_bill_post1_rect(slot),
                if b.posted_this_month { "Posted" } else { "Post Now" },
                !b.posted_this_month && b.active,
                self.hover == Some(UiTarget::RecBillPostOne(slot)),
                Some(COL_EMERALD),
            );
        }

        // Right Recurring Inspector
        surf.fill_rounded_rect(REC_INSPECTOR_PANEL, 7, c(p.raised));
        surf.draw_rounded_outline(REC_INSPECTOR_PANEL, 7, c(p.line));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            REC_INSPECTOR_PANEL.left + 10,
            REC_INSPECTOR_PANEL.top + 8,
            260,
            "Recurring Bill Inspector",
            c(p.text),
            REC_INSPECTOR_PANEL,
        );

        let (b_name, b_acct, b_cat, b_active, b_posted) = if let Some(b) = self.doc.selected_bill() {
            (b.name.as_str(), b.account_id, b.category, b.active, b.posted_this_month)
        } else {
            ("", 0, Category::Subscriptions, false, false)
        };

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 594, 170, 140, "Subscription / Bill Name", c(p.muted), REC_INSPECTOR_PANEL);
        self.draw_input_box(surf, p, layout::rec_insp_name_rect(), b_name, "Bill name...", self.doc.focus == FocusField::BillName);

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 594, 212, 130, &format!("Amount ({})", cur.code()), c(p.muted), REC_INSPECTOR_PANEL);
        draw_text_fit(surf, &self.font, Weight::Bold, 10, 734, 212, 128, "Due Day (1-28)", c(p.muted), REC_INSPECTOR_PANEL);
        self.draw_input_box(surf, p, layout::rec_insp_amt_rect(), &self.doc.bill_amount_buf, "0.00", self.doc.focus == FocusField::BillAmount);
        self.draw_input_box(surf, p, layout::rec_insp_day_rect(), &self.doc.bill_day_buf, "15", self.doc.focus == FocusField::BillDay);

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 594, 255, 160, "Funding Account", c(p.muted), REC_INSPECTOR_PANEL);
        for (i, a) in self.doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::rec_insp_acct_rect(i),
                &a.short_name,
                b_acct == a.id,
                self.hover == Some(UiTarget::RecInspAcct(i)),
                Some(a.accent_rgb),
            );
        }

        draw_text_fit(surf, &self.font, Weight::Bold, 10, 594, 297, 160, "Budget Envelope", c(p.muted), REC_INSPECTOR_PANEL);
        for (i, cat) in Category::ENVELOPES.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::rec_insp_cat_rect(i),
                cat.short(),
                b_cat == cat,
                self.hover == Some(UiTarget::RecInspCat(i)),
                Some(cat.color_rgb()),
            );
        }

        self.draw_pill_btn(
            surf,
            p,
            layout::rec_insp_active_rect(),
            if b_active { "[x] Active" } else { "[ ] Paused" },
            b_active,
            self.hover == Some(UiTarget::RecInspActive),
            Some(COL_CYAN),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::rec_insp_posted_rect(),
            if b_posted { "[x] Posted" } else { "[ ] Due Now" },
            b_posted,
            self.hover == Some(UiTarget::RecInspPosted),
            Some(COL_EMERALD),
        );

        // Cashflow Forecast Impact Card
        let imp = layout::rec_insp_impact_rect();
        surf.fill_rounded_rect(imp, 6, c(p.inset));
        surf.draw_rounded_outline(imp, 6, c(p.line));
        draw_text_fit(surf, &self.font, Weight::Bold, 10, imp.left + 8, imp.top + 8, imp.width() - 16, "CASHFLOW FORECAST AFTER DUE BILLS", c(p.muted), imp);
        let proj_exp = m.monthly_expense_cents + due_total;
        let proj_net = m.monthly_income_cents - proj_exp;
        let proj_rate = pct_i32(proj_net, m.monthly_income_cents);
        let proj_nw = m.net_worth_cents - due_total;

        let lines = [
            ("Pending Due Outflow:", format_money(-due_total, cur), COL_AMBER),
            ("Projected Dec Expense:", format_money(-proj_exp, cur), COL_CORAL),
            ("Projected Dec Net:", format_money_signed(proj_net, cur), if proj_net >= 0 { COL_EMERALD } else { COL_CORAL }),
            ("Projected Savings Rate:", format!("{proj_rate}%"), COL_CYAN),
            ("Projected Net Worth:", format_money(proj_nw, cur), p.text),
        ];
        for (i, (k, v, rgb)) in lines.iter().enumerate() {
            let ly = imp.top + 28 + (i as i32) * 19;
            draw_text_fit(surf, &self.font, Weight::Regular, 10, imp.left + 8, ly, 150, k, c(p.muted), imp);
            draw_text_right_fit(surf, &self.font, Weight::Bold, 10, imp.right - 8, ly, 104, v, c(*rgb), imp);
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &Palette, m: &OverviewMetrics) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "{}  |  NW {}  |  Save {}%  |  {}  |  1-3 Tabs  Ctrl+N/Z/Y/S/P  |  {}",
            self.doc.currency.code(),
            format_money(m.net_worth_cents, self.doc.currency),
            m.savings_rate_pct,
            if m.trial_balance.balanced { "Dr=Cr OK" } else { "Dr!=Cr" },
            self.doc.status
        );
        let fitted = fit_text_ellipsis(Weight::Regular, 11, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2 + 1,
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
        "LedgerBook",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees 64 KiB bare-metal user stack safety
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
                    app.flush_ime();
                    let ts_ms = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("ledgerbook"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts_ms,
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
                            if let Some(target) = layout::hit_ui(p.x, p.y, &app.doc) {
                                app.handle_ui_click(target);
                                redraw = true;
                                user_interaction = true;
                            } else {
                                app.set_focus(FocusField::None);
                                redraw = true;
                                user_interaction = true;
                            }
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
                            let nh = layout::hit_ui(p.x, p.y, &app.doc);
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
                        let delta = if p.wheel > 0 { -1 } else { 1 };
                        if app.doc.tab == ViewTab::Ledger && LED_REGISTER_PANEL.contains_point(p.x, p.y) {
                            app.doc.scroll_tx(delta);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_LED_TX_SCROLL,
                                "wheel.scroll",
                                "Transactions Register",
                                &format!("offset={}", app.doc.tx_scroll),
                            );
                            redraw = true;
                            user_interaction = true;
                        } else if app.doc.tab == ViewTab::Recurring && REC_LIST_PANEL.contains_point(p.x, p.y) {
                            app.doc.scroll_bills(delta);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                NID_REC_BILL_SCROLL,
                                "wheel.scroll",
                                "Recurring Bills List",
                                &format!("offset={}", app.doc.bill_scroll),
                            );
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
