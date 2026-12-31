//! LedgerBook — Deterministic pure-integer `880 x 580` at `(68, 46)` geometry & hit-testing
//! shared identically by `ui.rs` and `semantic.rs` so every interactive control matches its
//! semantic `Rect` with zero overlap and zero clipping across all 3 views.

use gui_core::Rect;

use crate::engine::LedgerDocument;
use crate::model::{ACCOUNT_COUNT, ENVELOPE_COUNT, TREND_MONTHS, ViewTab};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const CONTENT_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, WIN_H - 68 - 24);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 24, WIN_W, 24);

// Panel framing rects (visual containers)
pub const OV_ENV_PANEL: Rect = Rect::from_xywh(8, 142, 462, 292);
pub const OV_ACCT_PANEL: Rect = Rect::from_xywh(8, 440, 462, 110);
pub const OV_CAT_PANEL: Rect = Rect::from_xywh(478, 142, 394, 184);
pub const OV_TREND_PANEL: Rect = Rect::from_xywh(478, 334, 394, 166);
pub const OV_QUICK_PANEL: Rect = Rect::from_xywh(478, 506, 394, 44);

pub const LED_REGISTER_PANEL: Rect = Rect::from_xywh(8, 136, 580, 414);
pub const LED_INSPECTOR_PANEL: Rect = Rect::from_xywh(596, 136, 276, 414);

pub const REC_LIST_PANEL: Rect = Rect::from_xywh(8, 142, 568, 408);
pub const REC_INSPECTOR_PANEL: Rect = Rect::from_xywh(584, 142, 288, 408);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Persistent Top Toolbar
    Tab(usize),
    Currency(usize),
    Undo,
    Redo,
    SaveJson,
    LoadJson,
    ExportCsv,
    ImportBank,
    ExportPdf,
    ReloadDemo,

    // Tab 1: Overview & Budget
    OvKpi(usize),
    OvQuickAddTx,
    OvEnvRow(usize),
    OvEnvDec(usize),
    OvEnvInc(usize),
    OvAccountCard(usize),
    OvChartToggle,
    OvCatRow(usize),
    OvTrendMonth(usize),
    OvQuickAction(usize),

    // Tab 2: Transactions Ledger
    LedSearch,
    LedAcctFilter(usize), // 0 = All, 1..=4 = Accounts
    LedTypeFilter(usize), // 0 = All, 1=Exp, 2=Inc, 3=Xfer
    LedAddTx,
    LedDupTx,
    LedDelTx,
    LedResetFilters,
    LedCatFilter(usize), // 0 = All, 1..=7 = Categories
    LedUnrecToggle,
    LedScrollUp,
    LedScrollDown,
    LedTxRow(usize),
    LedTxReconcile(usize),
    LedInspDate,
    LedInspAmount,
    LedInspPayee,
    LedInspMemo,
    LedInspType(usize),
    LedInspAcct(usize),
    LedInspCatCycle,
    LedInspDestCycle,
    LedInspReconcile,

    // Tab 3: Subscriptions & Recurring
    RecKpi(usize),
    RecPostAll,
    RecResetCycle,
    RecAddBill,
    RecDelBill,
    RecScrollUp,
    RecScrollDown,
    RecBillRow(usize),
    RecBillActive(usize),
    RecBillPostOne(usize),
    RecInspName,
    RecInspAmount,
    RecInspDay,
    RecInspAcct(usize),
    RecInspCat(usize),
    RecInspActive,
    RecInspPosted,
}

// ============================================================================
// Root Semantic Command Controller (`NID_APP_CTL = 1`, titlebar strip)
// ============================================================================

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(8, 4, WIN_W - 88, 24)
}

pub fn led_tx_scroll_rect() -> Rect {
    Rect::from_xywh(12, 138, 572, 22)
}

pub fn rec_bill_scroll_rect() -> Rect {
    Rect::from_xywh(14, 146, 496, 20)
}

// ============================================================================
// Persistent Top Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 37, 124, 26),
        1 => Rect::from_xywh(136, 37, 94, 26),
        _ => Rect::from_xywh(234, 37, 102, 26),
    }
}

pub fn currency_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(346, 37, 50, 26),
        1 => Rect::from_xywh(399, 37, 52, 26),
        _ => Rect::from_xywh(454, 37, 50, 26),
    }
}

pub fn undo_rect() -> Rect { Rect::from_xywh(514, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(559, 37, 42, 26) }
pub fn save_rect() -> Rect { Rect::from_xywh(607, 37, 40, 26) }
pub fn load_rect() -> Rect { Rect::from_xywh(650, 37, 40, 26) }
pub fn export_csv_rect() -> Rect { Rect::from_xywh(696, 37, 42, 26) }
pub fn import_bank_rect() -> Rect { Rect::from_xywh(741, 37, 42, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(786, 37, 38, 26) }
pub fn demo_rect() -> Rect { Rect::from_xywh(827, 37, 45, 26) }

// ============================================================================
// Tab 1: Overview & Budget (`y = 74..550`)
// ============================================================================

pub fn ov_kpi_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 218, 74, 210, 60)
}

pub fn ov_env_quick_add_rect() -> Rect {
    Rect::from_xywh(406, 147, 58, 20)
}

pub fn ov_env_row_rect(idx: usize) -> Rect {
    let ry = 174 + (idx as i32) * 42;
    Rect::from_xywh(14, ry, 378, 38)
}

pub fn ov_env_dec_rect(idx: usize) -> Rect {
    let ry = 174 + (idx as i32) * 42;
    Rect::from_xywh(396, ry + 7, 32, 24)
}

pub fn ov_env_inc_rect(idx: usize) -> Rect {
    let ry = 174 + (idx as i32) * 42;
    Rect::from_xywh(432, ry + 7, 32, 24)
}

pub fn ov_account_card_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(14 + col * 226, 466 + row * 40, 220, 36)
}

pub fn ov_chart_toggle_rect() -> Rect {
    Rect::from_xywh(798, 146, 68, 20)
}

pub fn ov_cat_row_rect(idx: usize) -> Rect {
    let ry = 174 + (idx as i32) * 24;
    Rect::from_xywh(616, ry, 250, 21)
}

pub fn ov_donut_area_rect() -> Rect {
    Rect::from_xywh(484, 174, 126, 144)
}

pub fn ov_trend_month_rect(idx: usize) -> Rect {
    Rect::from_xywh(486 + (idx as i32) * 63, 364, 59, 130)
}

pub fn ov_quick_action_rect(idx: usize) -> Rect {
    Rect::from_xywh(484 + (idx as i32) * 97, 514, 91, 28)
}

// ============================================================================
// Tab 2: Transactions Ledger (`y = 75..550`)
// ============================================================================

pub fn led_search_rect() -> Rect { Rect::from_xywh(8, 75, 198, 26) }

pub fn led_acct_filter_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(212, 75, 34, 26),
        1 => Rect::from_xywh(249, 75, 48, 26),
        2 => Rect::from_xywh(300, 75, 44, 26),
        3 => Rect::from_xywh(347, 75, 42, 26),
        _ => Rect::from_xywh(392, 75, 36, 26),
    }
}

pub fn led_type_filter_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(436, 75, 34, 26),
        1 => Rect::from_xywh(473, 75, 38, 26),
        2 => Rect::from_xywh(514, 75, 36, 26),
        _ => Rect::from_xywh(553, 75, 42, 26),
    }
}

pub fn led_add_tx_rect() -> Rect { Rect::from_xywh(605, 75, 68, 26) }
pub fn led_dup_tx_rect() -> Rect { Rect::from_xywh(677, 75, 42, 26) }
pub fn led_del_tx_rect() -> Rect { Rect::from_xywh(723, 75, 42, 26) }
pub fn led_reset_flt_rect() -> Rect { Rect::from_xywh(769, 75, 103, 26) }

pub fn led_cat_filter_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 105, 34, 22),
        1 => Rect::from_xywh(45, 105, 62, 22),
        2 => Rect::from_xywh(110, 105, 46, 22),
        3 => Rect::from_xywh(159, 105, 64, 22),
        4 => Rect::from_xywh(226, 105, 70, 22),
        5 => Rect::from_xywh(299, 105, 46, 22),
        6 => Rect::from_xywh(348, 105, 60, 22),
        _ => Rect::from_xywh(411, 105, 56, 22),
    }
}

pub fn led_unrec_toggle_rect() -> Rect { Rect::from_xywh(475, 105, 86, 22) }
pub fn led_scroll_up_rect() -> Rect { Rect::from_xywh(567, 105, 24, 22) }
pub fn led_scroll_dn_rect() -> Rect { Rect::from_xywh(594, 105, 24, 22) }
pub fn led_summary_label_rect() -> Rect { Rect::from_xywh(626, 105, 246, 22) }

pub fn led_tx_row_rect(slot: usize) -> Rect {
    let ry = 164 + (slot as i32) * 38;
    Rect::from_xywh(12, ry, 536, 35)
}

pub fn led_tx_rec_rect(slot: usize) -> Rect {
    let ry = 164 + (slot as i32) * 38;
    Rect::from_xywh(552, ry + 6, 32, 23)
}

pub fn led_insp_date_rect() -> Rect { Rect::from_xywh(604, 180, 114, 24) }
pub fn led_insp_amt_rect() -> Rect { Rect::from_xywh(724, 180, 140, 24) }
pub fn led_insp_payee_rect() -> Rect { Rect::from_xywh(604, 222, 260, 24) }
pub fn led_insp_memo_rect() -> Rect { Rect::from_xywh(604, 264, 260, 24) }

pub fn led_insp_type_rect(idx: usize) -> Rect {
    Rect::from_xywh(604 + (idx as i32) * 88, 304, 84, 24)
}

pub fn led_insp_acct_rect(idx: usize) -> Rect {
    Rect::from_xywh(604 + (idx as i32) * 66, 344, 62, 24)
}

pub fn led_insp_cat_rect() -> Rect { Rect::from_xywh(604, 384, 130, 24) }
pub fn led_insp_dest_rect() -> Rect { Rect::from_xywh(740, 384, 124, 24) }
pub fn led_insp_rec_rect() -> Rect { Rect::from_xywh(604, 416, 260, 24) }
pub fn led_insp_journal_rect() -> Rect { Rect::from_xywh(604, 448, 260, 94) }

// ============================================================================
// Tab 3: Subscriptions & Recurring (`y = 74..550`)
// ============================================================================

pub fn rec_kpi_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 74, 192, 60),
        1 => Rect::from_xywh(208, 74, 192, 60),
        _ => Rect::from_xywh(408, 74, 188, 60),
    }
}

pub fn rec_post_all_rect() -> Rect { Rect::from_xywh(604, 75, 144, 27) }
pub fn rec_reset_cycle_rect() -> Rect { Rect::from_xywh(754, 75, 118, 27) }
pub fn rec_add_bill_rect() -> Rect { Rect::from_xywh(604, 107, 130, 27) }
pub fn rec_del_bill_rect() -> Rect { Rect::from_xywh(740, 107, 132, 27) }

pub fn rec_scroll_up_rect() -> Rect { Rect::from_xywh(516, 146, 26, 20) }
pub fn rec_scroll_dn_rect() -> Rect { Rect::from_xywh(546, 146, 26, 20) }

pub fn rec_bill_row_rect(slot: usize) -> Rect {
    let ry = 174 + (slot as i32) * 46;
    Rect::from_xywh(14, ry, 408, 42)
}

pub fn rec_bill_active_rect(slot: usize) -> Rect {
    let ry = 174 + (slot as i32) * 46;
    Rect::from_xywh(426, ry + 9, 68, 24)
}

pub fn rec_bill_post1_rect(slot: usize) -> Rect {
    let ry = 174 + (slot as i32) * 46;
    Rect::from_xywh(498, ry + 9, 72, 24)
}

pub fn rec_insp_name_rect() -> Rect { Rect::from_xywh(594, 184, 268, 24) }
pub fn rec_insp_amt_rect() -> Rect { Rect::from_xywh(594, 226, 132, 24) }
pub fn rec_insp_day_rect() -> Rect { Rect::from_xywh(734, 226, 128, 24) }

pub fn rec_insp_acct_rect(idx: usize) -> Rect {
    Rect::from_xywh(594 + (idx as i32) * 68, 268, 64, 24)
}

pub fn rec_insp_cat_rect(idx: usize) -> Rect {
    let row = (idx / 3) as i32;
    let col = (idx % 3) as i32;
    Rect::from_xywh(594 + col * 91, 310 + row * 28, 86, 24)
}

pub fn rec_insp_active_rect() -> Rect { Rect::from_xywh(594, 376, 130, 24) }
pub fn rec_insp_posted_rect() -> Rect { Rect::from_xywh(732, 376, 130, 24) }
pub fn rec_insp_impact_rect() -> Rect { Rect::from_xywh(594, 412, 268, 128) }

// ============================================================================
// Unified Pointer Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, doc: &LedgerDocument) -> Option<UiTarget> {
    // Persistent Top Toolbar
    for i in 0..3 {
        if tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tab(i));
        }
    }
    for i in 0..3 {
        if currency_rect(i).contains_point(x, y) {
            return Some(UiTarget::Currency(i));
        }
    }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if save_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if import_bank_rect().contains_point(x, y) { return Some(UiTarget::ImportBank); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }

    match doc.tab {
        ViewTab::Overview => {
            for i in 0..4 {
                if ov_kpi_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvKpi(i));
                }
            }
            if ov_env_quick_add_rect().contains_point(x, y) {
                return Some(UiTarget::OvQuickAddTx);
            }
            let env_n = doc.envelopes.len().min(ENVELOPE_COUNT);
            for i in 0..env_n {
                if ov_env_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvEnvRow(i));
                }
                if ov_env_dec_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvEnvDec(i));
                }
                if ov_env_inc_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvEnvInc(i));
                }
            }
            let acct_n = doc.accounts.len().min(ACCOUNT_COUNT);
            for i in 0..acct_n {
                if ov_account_card_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvAccountCard(i));
                }
            }
            if ov_chart_toggle_rect().contains_point(x, y) {
                return Some(UiTarget::OvChartToggle);
            }
            for i in 0..ENVELOPE_COUNT {
                if ov_cat_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvCatRow(i));
                }
            }
            for i in 0..TREND_MONTHS {
                if ov_trend_month_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvTrendMonth(i));
                }
            }
            for i in 0..4 {
                if ov_quick_action_rect(i).contains_point(x, y) {
                    return Some(UiTarget::OvQuickAction(i));
                }
            }
            None
        }
        ViewTab::Ledger => {
            if led_search_rect().contains_point(x, y) { return Some(UiTarget::LedSearch); }
            for i in 0..5 {
                if led_acct_filter_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LedAcctFilter(i));
                }
            }
            for i in 0..4 {
                if led_type_filter_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LedTypeFilter(i));
                }
            }
            if led_add_tx_rect().contains_point(x, y) { return Some(UiTarget::LedAddTx); }
            if led_dup_tx_rect().contains_point(x, y) { return Some(UiTarget::LedDupTx); }
            if led_del_tx_rect().contains_point(x, y) { return Some(UiTarget::LedDelTx); }
            if led_reset_flt_rect().contains_point(x, y) { return Some(UiTarget::LedResetFilters); }
            for i in 0..8 {
                if led_cat_filter_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LedCatFilter(i));
                }
            }
            if led_unrec_toggle_rect().contains_point(x, y) { return Some(UiTarget::LedUnrecToggle); }
            if led_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::LedScrollUp); }
            if led_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::LedScrollDown); }

            let vis = doc.visible_tx_indices();
            for slot in 0..vis.len() {
                if led_tx_row_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::LedTxRow(slot));
                }
                if led_tx_rec_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::LedTxReconcile(slot));
                }
            }

            if led_insp_date_rect().contains_point(x, y) { return Some(UiTarget::LedInspDate); }
            if led_insp_amt_rect().contains_point(x, y) { return Some(UiTarget::LedInspAmount); }
            if led_insp_payee_rect().contains_point(x, y) { return Some(UiTarget::LedInspPayee); }
            if led_insp_memo_rect().contains_point(x, y) { return Some(UiTarget::LedInspMemo); }
            for i in 0..3 {
                if led_insp_type_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LedInspType(i));
                }
            }
            for i in 0..doc.accounts.len().min(ACCOUNT_COUNT) {
                if led_insp_acct_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LedInspAcct(i));
                }
            }
            if led_insp_cat_rect().contains_point(x, y) { return Some(UiTarget::LedInspCatCycle); }
            if led_insp_dest_rect().contains_point(x, y) { return Some(UiTarget::LedInspDestCycle); }
            if led_insp_rec_rect().contains_point(x, y) { return Some(UiTarget::LedInspReconcile); }
            None
        }
        ViewTab::Recurring => {
            for i in 0..3 {
                if rec_kpi_rect(i).contains_point(x, y) {
                    return Some(UiTarget::RecKpi(i));
                }
            }
            if rec_post_all_rect().contains_point(x, y) { return Some(UiTarget::RecPostAll); }
            if rec_reset_cycle_rect().contains_point(x, y) { return Some(UiTarget::RecResetCycle); }
            if rec_add_bill_rect().contains_point(x, y) { return Some(UiTarget::RecAddBill); }
            if rec_del_bill_rect().contains_point(x, y) { return Some(UiTarget::RecDelBill); }
            if rec_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::RecScrollUp); }
            if rec_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::RecScrollDown); }

            let vis = doc.visible_bill_indices();
            for slot in 0..vis.len() {
                if rec_bill_row_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::RecBillRow(slot));
                }
                if rec_bill_active_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::RecBillActive(slot));
                }
                if rec_bill_post1_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::RecBillPostOne(slot));
                }
            }

            if rec_insp_name_rect().contains_point(x, y) { return Some(UiTarget::RecInspName); }
            if rec_insp_amt_rect().contains_point(x, y) { return Some(UiTarget::RecInspAmount); }
            if rec_insp_day_rect().contains_point(x, y) { return Some(UiTarget::RecInspDay); }
            for i in 0..doc.accounts.len().min(ACCOUNT_COUNT) {
                if rec_insp_acct_rect(i).contains_point(x, y) {
                    return Some(UiTarget::RecInspAcct(i));
                }
            }
            for i in 0..ENVELOPE_COUNT {
                if rec_insp_cat_rect(i).contains_point(x, y) {
                    return Some(UiTarget::RecInspCat(i));
                }
            }
            if rec_insp_active_rect().contains_point(x, y) { return Some(UiTarget::RecInspActive); }
            if rec_insp_posted_rect().contains_point(x, y) { return Some(UiTarget::RecInspPosted); }
            None
        }
    }
}
