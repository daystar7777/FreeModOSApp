//! InvoiceCraft — Deterministic pure-integer `880 x 580` at `(68, 46)` geometry & hit-testing
//! shared identically by `ui.rs` and `semantic.rs` so every interactive control matches its
//! semantic `Rect` with zero overlap and zero clipping.

use gui_core::Rect;

use crate::engine::{InvoiceDocument, MAX_VISIBLE_INVOICES, MAX_VISIBLE_ITEMS};
use crate::model::{Currency, DocType, StatusFilter, DISCOUNT_PRESETS_BPS, TAX_PRESETS_BPS};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const KPI_BAR_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 54);
pub const LIST_PANE_RECT: Rect = Rect::from_xywh(0, 122, 194, 434);
pub const EDITOR_PANE_RECT: Rect = Rect::from_xywh(194, 122, 354, 434);
pub const PREVIEW_PANE_RECT: Rect = Rect::from_xywh(548, 122, WIN_W - 548, 434);
pub const PAPER_RECT: Rect = Rect::from_xywh(562, 130, 304, 418);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 24, WIN_W, 24);

/// Reserved non-overlapping rect in the window titlebar for `NID_APP_CTL` (`id = 1`).
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}

/// Non-overlapping header rect for the invoice list scroll area (`NID_INV_LIST_SCROLL`).
pub fn inv_list_header_rect() -> Rect {
    Rect::from_xywh(7, 127, 128, 20)
}

/// Non-overlapping header rect for the line-items scroll area (`NID_ITEM_LIST_SCROLL`).
pub fn item_list_header_rect() -> Rect {
    Rect::from_xywh(202, 252, 96, 22)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewInvoice,
    DupInvoice,
    DelInvoice,
    Undo,
    Redo,
    SaveJson,
    LoadJson,
    ExportPdf,
    ExportCsv,
    ExportMd,
    ReloadDemo,
    SearchInput,
    DocTypeBtn(usize),

    // KPI Ribbon Controls
    FilterStatus(usize),
    CurrencyBtn(usize),
    CycleStatus,

    // Left Invoice Rail
    InvScrollUp,
    InvScrollDn,
    InvSlot(usize),

    // Center Invoice & Line Item Editor
    EditClient,
    EditDue,
    EditTerms,
    EditEmail,
    EditNotes,
    AddItem,
    DupItem,
    DelItem,
    ItemScrollUp,
    ItemScrollDn,
    ItemSlot(usize),
    ItemDesc,
    ItemQtyDec,
    ItemQtyVal,
    ItemQtyInc,
    ItemPriceDec,
    ItemPriceVal,
    ItemPriceInc,
    TaxPreset(usize),
    DiscPreset(usize),
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn new_inv_rect() -> Rect { Rect::from_xywh(8, 37, 54, 26) }
pub fn dup_inv_rect() -> Rect { Rect::from_xywh(65, 37, 38, 26) }
pub fn del_inv_rect() -> Rect { Rect::from_xywh(106, 37, 36, 26) }
pub fn undo_rect() -> Rect { Rect::from_xywh(148, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(193, 37, 42, 26) }

pub fn save_json_rect() -> Rect { Rect::from_xywh(243, 37, 42, 26) }
pub fn load_json_rect() -> Rect { Rect::from_xywh(288, 37, 42, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(338, 37, 44, 26) }
pub fn export_csv_rect() -> Rect { Rect::from_xywh(385, 37, 42, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(430, 37, 36, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(470, 37, 46, 26) }

pub fn search_rect() -> Rect { Rect::from_xywh(524, 37, 194, 26) }

pub fn doctype_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(724, 37, 48, 26),
        1 => Rect::from_xywh(775, 37, 48, 26),
        _ => Rect::from_xywh(826, 37, 46, 26),
    }
}

// ============================================================================
// Live KPI Bar & Status/Currency Strip (`y = 73..118`)
// ============================================================================

pub fn kpi_paid_rect() -> Rect { Rect::from_xywh(8, 73, 186, 44) }
pub fn kpi_pending_rect() -> Rect { Rect::from_xywh(200, 73, 186, 44) }
pub fn kpi_overdue_rect() -> Rect { Rect::from_xywh(392, 73, 186, 44) }

pub fn filter_status_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(586, 73, 42, 21),
        1 => Rect::from_xywh(631, 73, 52, 21),
        2 => Rect::from_xywh(686, 73, 48, 21),
        3 => Rect::from_xywh(737, 73, 48, 21),
        _ => Rect::from_xywh(788, 73, 84, 21),
    }
}

pub fn currency_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(586, 97, 48, 21),
        1 => Rect::from_xywh(637, 97, 48, 21),
        _ => Rect::from_xywh(688, 97, 48, 21),
    }
}

pub fn cycle_status_rect() -> Rect { Rect::from_xywh(742, 97, 130, 21) }

// ============================================================================
// Left Invoice List Rail (`x = 0..194`, `y = 122..556`)
// ============================================================================

pub fn inv_scroll_up_rect() -> Rect { Rect::from_xywh(140, 127, 22, 20) }
pub fn inv_scroll_dn_rect() -> Rect { Rect::from_xywh(165, 127, 22, 20) }

pub fn inv_slot_rect(slot: usize) -> Rect {
    Rect::from_xywh(7, 152 + slot as i32 * 66, 180, 62)
}

// ============================================================================
// Center Invoice & Line-Item Editor (`x = 194..548`, `y = 122..556`)
// ============================================================================

pub fn edit_client_rect() -> Rect { Rect::from_xywh(202, 159, 206, 22) }
pub fn edit_due_rect() -> Rect { Rect::from_xywh(414, 159, 126, 22) }
pub fn edit_terms_rect() -> Rect { Rect::from_xywh(202, 197, 166, 22) }
pub fn edit_email_rect() -> Rect { Rect::from_xywh(374, 197, 166, 22) }
pub fn edit_notes_rect() -> Rect { Rect::from_xywh(246, 223, 294, 22) }

pub fn add_item_rect() -> Rect { Rect::from_xywh(304, 252, 54, 22) }
pub fn dup_item_rect() -> Rect { Rect::from_xywh(362, 252, 42, 22) }
pub fn del_item_rect() -> Rect { Rect::from_xywh(408, 252, 40, 22) }
pub fn item_scroll_up_rect() -> Rect { Rect::from_xywh(492, 252, 22, 22) }
pub fn item_scroll_dn_rect() -> Rect { Rect::from_xywh(518, 252, 22, 22) }

pub fn item_slot_rect(slot: usize) -> Rect {
    Rect::from_xywh(202, 278 + slot as i32 * 26, 338, 24)
}

pub fn item_editor_box_rect() -> Rect { Rect::from_xywh(202, 386, 338, 78) }
pub fn item_desc_rect() -> Rect { Rect::from_xywh(208, 404, 326, 22) }

pub fn item_qty_dec_rect() -> Rect { Rect::from_xywh(234, 432, 22, 24) }
pub fn item_qty_val_rect() -> Rect { Rect::from_xywh(258, 432, 40, 24) }
pub fn item_qty_inc_rect() -> Rect { Rect::from_xywh(300, 432, 22, 24) }

pub fn item_price_dec_rect() -> Rect { Rect::from_xywh(360, 432, 22, 24) }
pub fn item_price_val_rect() -> Rect { Rect::from_xywh(384, 432, 124, 24) }
pub fn item_price_inc_rect() -> Rect { Rect::from_xywh(510, 432, 24, 24) }

pub fn tax_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(262 + idx as i32 * 48, 472, 44, 22)
}

pub fn disc_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(262 + idx as i32 * 48, 498, 44, 22)
}

pub fn total_readout_rect() -> Rect { Rect::from_xywh(202, 524, 338, 26) }

// ============================================================================
// Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, doc: &InvoiceDocument) -> Option<UiTarget> {
    if new_inv_rect().contains_point(x, y) { return Some(UiTarget::NewInvoice); }
    if dup_inv_rect().contains_point(x, y) { return Some(UiTarget::DupInvoice); }
    if del_inv_rect().contains_point(x, y) { return Some(UiTarget::DelInvoice); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if save_json_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_json_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if search_rect().contains_point(x, y) { return Some(UiTarget::SearchInput); }

    for i in 0..DocType::ALL.len() {
        if doctype_rect(i).contains_point(x, y) {
            return Some(UiTarget::DocTypeBtn(i));
        }
    }

    for i in 0..StatusFilter::ALL_MODES.len() {
        if filter_status_rect(i).contains_point(x, y) {
            return Some(UiTarget::FilterStatus(i));
        }
    }
    for i in 0..Currency::ALL.len() {
        if currency_rect(i).contains_point(x, y) {
            return Some(UiTarget::CurrencyBtn(i));
        }
    }
    if cycle_status_rect().contains_point(x, y) {
        return Some(UiTarget::CycleStatus);
    }

    if inv_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::InvScrollUp); }
    if inv_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::InvScrollDn); }

    let vis_invs = doc.visible_invoice_ids();
    for slot in 0..vis_invs.len().min(MAX_VISIBLE_INVOICES) {
        if inv_slot_rect(slot).contains_point(x, y) {
            return Some(UiTarget::InvSlot(slot));
        }
    }

    if edit_client_rect().contains_point(x, y) { return Some(UiTarget::EditClient); }
    if edit_due_rect().contains_point(x, y) { return Some(UiTarget::EditDue); }
    if edit_terms_rect().contains_point(x, y) { return Some(UiTarget::EditTerms); }
    if edit_email_rect().contains_point(x, y) { return Some(UiTarget::EditEmail); }
    if edit_notes_rect().contains_point(x, y) { return Some(UiTarget::EditNotes); }

    if add_item_rect().contains_point(x, y) { return Some(UiTarget::AddItem); }
    if dup_item_rect().contains_point(x, y) { return Some(UiTarget::DupItem); }
    if del_item_rect().contains_point(x, y) { return Some(UiTarget::DelItem); }
    if item_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ItemScrollUp); }
    if item_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::ItemScrollDn); }

    let vis_items = doc
        .selected_invoice()
        .map(|inv| inv.items.len().saturating_sub(doc.item_scroll).min(MAX_VISIBLE_ITEMS))
        .unwrap_or(0);
    for slot in 0..vis_items {
        if item_slot_rect(slot).contains_point(x, y) {
            return Some(UiTarget::ItemSlot(slot));
        }
    }

    if item_desc_rect().contains_point(x, y) { return Some(UiTarget::ItemDesc); }
    if item_qty_dec_rect().contains_point(x, y) { return Some(UiTarget::ItemQtyDec); }
    if item_qty_val_rect().contains_point(x, y) { return Some(UiTarget::ItemQtyVal); }
    if item_qty_inc_rect().contains_point(x, y) { return Some(UiTarget::ItemQtyInc); }
    if item_price_dec_rect().contains_point(x, y) { return Some(UiTarget::ItemPriceDec); }
    if item_price_val_rect().contains_point(x, y) { return Some(UiTarget::ItemPriceVal); }
    if item_price_inc_rect().contains_point(x, y) { return Some(UiTarget::ItemPriceInc); }

    for i in 0..TAX_PRESETS_BPS.len() {
        if tax_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::TaxPreset(i));
        }
    }
    for i in 0..DISCOUNT_PRESETS_BPS.len() {
        if disc_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::DiscPreset(i));
        }
    }

    None
}
