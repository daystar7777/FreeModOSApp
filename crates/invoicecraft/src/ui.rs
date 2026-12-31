//! InvoiceCraft — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, executive dark-glass workspace (`desktop_theme().palette()`)
//! with a bright crisp live WYSIWYG A4 Invoice Paper Preview card, strict
//! `uitk::fonts::text_width` truncation/wrapping (zero overflow), `FieldIme`, and
//! OS-Native Semantic UI (`app-semantic`).

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, InvoiceDocument, MAX_VISIBLE_INVOICES, MAX_VISIBLE_ITEMS};
use crate::layout::{
    self, UiTarget, EDITOR_PANE_RECT, KPI_BAR_RECT, LIST_PANE_RECT, PAPER_RECT, PREVIEW_PANE_RECT,
    STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    format_bps, format_money, Currency, DocType, FocusField, Invoice, KpiSummary, StatusFilter,
    DISCOUNT_PRESETS_BPS, TAX_PRESETS_BPS,
};
use crate::semantic::{
    self, NID_ADD_ITEM, NID_CURRENCY_BASE, NID_CYCLE_STATUS, NID_DEL_INV, NID_DEL_ITEM,
    NID_DISC_BASE, NID_DOCTYPE_BASE, NID_DUP_INV, NID_DUP_ITEM, NID_EDIT_CLIENT, NID_EDIT_DUE,
    NID_EDIT_EMAIL, NID_EDIT_NOTES, NID_EDIT_TERMS, NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF,
    NID_FILTER_STATUS_BASE, NID_INV_LIST_SCROLL, NID_INV_SCROLL_DN, NID_INV_SCROLL_UP,
    NID_INV_SLOT_BASE, NID_ITEM_DESC, NID_ITEM_LIST_SCROLL, NID_ITEM_PRICE_DEC, NID_ITEM_PRICE_INC,
    NID_ITEM_PRICE_VAL, NID_ITEM_QTY_DEC, NID_ITEM_QTY_INC, NID_ITEM_QTY_VAL, NID_ITEM_SCROLL_DN,
    NID_ITEM_SCROLL_UP, NID_ITEM_SLOT_BASE, NID_LOAD_JSON, NID_NEW_INV, NID_REDO, NID_RELOAD_DEMO,
    NID_SAVE_JSON, NID_SEARCH, NID_TAX_BASE, NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Mix two colors in pure integer arithmetic (`alpha` out of 255 of `fg` over `bg`).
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

/// Fit trailing tail of a focused editable text field so the active caret end remains visible.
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

/// Word-wrap UTF-8 text into at most `max_lines` lines whose measured width stays
/// strictly within `max_w`, applying `...` ellipsis on the final line if truncated.
fn wrap_text_lines(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    if max_w <= 8 || max_lines == 0 || text.trim().is_empty() {
        return lines;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut idx = 0usize;
    while idx < words.len() && lines.len() < max_lines {
        let is_last = lines.len() + 1 == max_lines;
        if is_last {
            let rest = words[idx..].join(" ");
            lines.push(fit_text_ellipsis(weight, px, &rest, max_w));
            break;
        }
        let mut cur = String::new();
        while idx < words.len() {
            let w = words[idx];
            let cand = if cur.is_empty() {
                String::from(w)
            } else {
                format!("{cur} {w}")
            };
            if fonts::text_width(weight, px, &cand) <= max_w {
                cur = cand;
                idx += 1;
            } else if cur.is_empty() {
                cur = fit_text_ellipsis(weight, px, w, max_w);
                idx += 1;
                break;
            } else {
                break;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

pub struct App {
    doc: InvoiceDocument,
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
            doc: InvoiceDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::new(0),
            hover: None,
            win_drag: None,
            edit_undo_armed: true,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::Search => self.ime.flush(&mut self.doc.search_query),
            FocusField::ClientName => {
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    self.ime.flush(&mut inv.client_name);
                }
            }
            FocusField::DueDate => {
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    self.ime.flush(&mut inv.due_date);
                }
            }
            FocusField::Terms => {
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    self.ime.flush(&mut inv.terms);
                }
            }
            FocusField::ClientEmail => {
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    self.ime.flush(&mut inv.client_email);
                }
            }
            FocusField::Notes => {
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    self.ime.flush(&mut inv.notes);
                }
            }
            FocusField::ItemDesc => {
                let item_idx = self.doc.selected_item_idx;
                if let Some(inv) = self.doc.selected_invoice_mut() {
                    if let Some(it) = inv.items.get_mut(item_idx) {
                        self.ime.flush(&mut it.description);
                    }
                }
            }
            FocusField::ItemQty => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
                self.doc.apply_qty_buf_live();
                self.doc.sync_item_buffers();
            }
            FocusField::ItemPrice => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
                self.doc.apply_price_buf_live();
                self.doc.sync_item_buffers();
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
            let prev = self.doc.focus;
            self.flush_ime();
            if prev != FocusField::None {
                let ts = now_ms();
                let (nid, target) = match prev {
                    FocusField::Search => (NID_SEARCH, "Search Invoices"),
                    FocusField::ClientName => (NID_EDIT_CLIENT, "Client Name"),
                    FocusField::DueDate => (NID_EDIT_DUE, "Due Date"),
                    FocusField::Terms => (NID_EDIT_TERMS, "Payment Terms"),
                    FocusField::ClientEmail => (NID_EDIT_EMAIL, "Client Email"),
                    FocusField::Notes => (NID_EDIT_NOTES, "Invoice Notes"),
                    FocusField::ItemDesc => (NID_ITEM_DESC, "Item Description"),
                    FocusField::ItemQty => (NID_ITEM_QTY_VAL, "Item Quantity"),
                    FocusField::ItemPrice => (NID_ITEM_PRICE_VAL, "Item Unit Price"),
                    FocusField::None => (0, ""),
                };
                self.doc
                    .sem_log
                    .log_human(ts, nid, "field.commit", target, "blur");
            }
            self.doc.focus = next;
            self.edit_undo_armed = true;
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
            "invoicecraft",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::SearchInput => {
                self.set_focus(FocusField::Search);
                self.doc.status = String::from("Searching invoices by number or client...");
                self.doc
                    .sem_log
                    .log_human(ts, NID_SEARCH, "focus", "Search Invoices", "click");
                return;
            }
            UiTarget::EditClient => {
                if self.doc.selected_invoice().is_some() {
                    self.set_focus(FocusField::ClientName);
                    self.doc.status = String::from("Editing client name (Enter=done, Tab=next)");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_EDIT_CLIENT, "focus", "Client Name", "click");
                }
                return;
            }
            UiTarget::EditDue => {
                if self.doc.selected_invoice().is_some() {
                    self.set_focus(FocusField::DueDate);
                    self.doc.status = String::from("Editing due date (YYYY-MM-DD)");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_EDIT_DUE, "focus", "Due Date", "click");
                }
                return;
            }
            UiTarget::EditTerms => {
                if self.doc.selected_invoice().is_some() {
                    self.set_focus(FocusField::Terms);
                    self.doc.status = String::from("Editing payment terms");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_EDIT_TERMS, "focus", "Payment Terms", "click");
                }
                return;
            }
            UiTarget::EditEmail => {
                if self.doc.selected_invoice().is_some() {
                    self.set_focus(FocusField::ClientEmail);
                    self.doc.status = String::from("Editing client email");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_EDIT_EMAIL, "focus", "Client Email", "click");
                }
                return;
            }
            UiTarget::EditNotes => {
                if self.doc.selected_invoice().is_some() {
                    self.set_focus(FocusField::Notes);
                    self.doc.status = String::from("Editing invoice notes");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_EDIT_NOTES, "focus", "Invoice Notes", "click");
                }
                return;
            }
            UiTarget::ItemDesc => {
                if self.doc.selected_item().is_some() {
                    self.set_focus(FocusField::ItemDesc);
                    self.doc.status = String::from("Editing line item description");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_ITEM_DESC, "focus", "Item Description", "click");
                }
                return;
            }
            UiTarget::ItemQtyVal => {
                if self.doc.selected_item().is_some() {
                    self.set_focus(FocusField::ItemQty);
                    self.doc.status = String::from("Editing quantity (integer 1..9999)");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_ITEM_QTY_VAL, "focus", "Item Quantity", "click");
                }
                return;
            }
            UiTarget::ItemPriceVal => {
                if self.doc.selected_item().is_some() {
                    self.set_focus(FocusField::ItemPrice);
                    self.doc.status = String::from("Editing unit price (e.g. 145.00 or 1800000)");
                    self.doc
                        .sem_log
                        .log_human(ts, NID_ITEM_PRICE_VAL, "focus", "Item Unit Price", "click");
                }
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::NewInvoice => {
                let id = self.doc.new_invoice(DocType::Invoice);
                self.doc
                    .sem_log
                    .log_human(ts, NID_NEW_INV, "invoice.new", "Invoice", &format!("id={id}"));
            }
            UiTarget::DupInvoice => {
                self.doc.duplicate_selected_invoice();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DUP_INV, "invoice.dup", "Invoice", &self.doc.status.clone());
            }
            UiTarget::DelInvoice => {
                self.doc.delete_selected_invoice();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DEL_INV, "invoice.delete", "Invoice", &self.doc.status.clone());
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_UNDO, "undo", "workspace", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_REDO, "redo", "workspace", &self.doc.status.clone());
            }
            UiTarget::SaveJson => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_SAVE_JSON, "save", "workspace", "click");
                if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadJson => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_LOAD_JSON, "load", "workspace", "click");
                if let Err(e) = self.doc.load_json_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::ExportPdf => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_PDF, "export.pdf", "invoice", "click");
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
            }
            UiTarget::ExportCsv => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_CSV, "export.csv", "ledger", "click");
                if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                    self.doc.status = format!("CSV export failed: {e}");
                }
            }
            UiTarget::ExportMd => {
                self.doc
                    .sem_log
                    .log_human(ts, NID_EXPORT_MD, "export.md", "invoice", "click");
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("Markdown export failed: {e}");
                }
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RELOAD_DEMO, "demo", "workspace", "reload");
            }
            UiTarget::DocTypeBtn(i) => {
                let dt = DocType::from_index(i);
                self.doc.set_selected_doc_type(dt);
                self.doc.sem_log.log_human(
                    ts,
                    NID_DOCTYPE_BASE + i as u32,
                    "invoice.type",
                    dt.name(),
                    "click",
                );
            }
            UiTarget::FilterStatus(i) => {
                if let Some(&sf) = StatusFilter::ALL_MODES.get(i) {
                    self.doc.set_status_filter(sf);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FILTER_STATUS_BASE + i as u32,
                        "filter",
                        sf.label(),
                        "click",
                    );
                }
            }
            UiTarget::CurrencyBtn(i) => {
                let cur = Currency::from_index(i);
                self.doc.set_selected_currency(cur);
                self.doc.sem_log.log_human(
                    ts,
                    NID_CURRENCY_BASE + i as u32,
                    "invoice.currency",
                    cur.code(),
                    "click",
                );
            }
            UiTarget::CycleStatus => {
                self.doc.cycle_selected_status();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CYCLE_STATUS,
                    "invoice.status",
                    "cycle",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::InvScrollUp => {
                self.doc.scroll_invoices(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_INV_SCROLL_UP,
                    "scroll",
                    "Invoices List",
                    &format!("up offset={}", self.doc.inv_scroll),
                );
            }
            UiTarget::InvScrollDn => {
                self.doc.scroll_invoices(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_INV_SCROLL_DN,
                    "scroll",
                    "Invoices List",
                    &format!("down offset={}", self.doc.inv_scroll),
                );
            }
            UiTarget::InvSlot(slot) => {
                let vis = self.doc.visible_invoice_ids();
                if let Some(&id) = vis.get(slot) {
                    self.doc.select_invoice(id);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_INV_SLOT_BASE + slot as u32,
                        "invoice.select",
                        "Invoices List",
                        &format!("id={id}"),
                    );
                }
            }
            UiTarget::AddItem => {
                self.doc.add_line_item();
                self.doc
                    .sem_log
                    .log_human(ts, NID_ADD_ITEM, "item.add", "Line Items List", "click");
            }
            UiTarget::DupItem => {
                self.doc.duplicate_selected_item();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DUP_ITEM, "item.dup", "Line Items List", "click");
            }
            UiTarget::DelItem => {
                self.doc.delete_selected_item();
                self.doc
                    .sem_log
                    .log_human(ts, NID_DEL_ITEM, "item.delete", "Line Items List", "click");
            }
            UiTarget::ItemScrollUp => {
                self.doc.scroll_items(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_SCROLL_UP,
                    "scroll",
                    "Line Items List",
                    &format!("up offset={}", self.doc.item_scroll),
                );
            }
            UiTarget::ItemScrollDn => {
                self.doc.scroll_items(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_SCROLL_DN,
                    "scroll",
                    "Line Items List",
                    &format!("down offset={}", self.doc.item_scroll),
                );
            }
            UiTarget::ItemSlot(slot) => {
                let abs = self.doc.item_scroll + slot;
                self.doc.select_item(abs);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_SLOT_BASE + slot as u32,
                    "item.select",
                    "Line Items List",
                    &format!("idx={abs}"),
                );
            }
            UiTarget::ItemQtyDec => {
                self.doc.adjust_selected_item_qty(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_QTY_DEC,
                    "item.qty",
                    "Item Quantity",
                    &self.doc.qty_buf.clone(),
                );
            }
            UiTarget::ItemQtyInc => {
                self.doc.adjust_selected_item_qty(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_QTY_INC,
                    "item.qty",
                    "Item Quantity",
                    &self.doc.qty_buf.clone(),
                );
            }
            UiTarget::ItemPriceDec => {
                self.doc.adjust_selected_item_price(-1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_PRICE_DEC,
                    "item.price",
                    "Item Unit Price",
                    &self.doc.price_buf.clone(),
                );
            }
            UiTarget::ItemPriceInc => {
                self.doc.adjust_selected_item_price(1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_ITEM_PRICE_INC,
                    "item.price",
                    "Item Unit Price",
                    &self.doc.price_buf.clone(),
                );
            }
            UiTarget::TaxPreset(i) => {
                if let Some(&bps) = TAX_PRESETS_BPS.get(i) {
                    self.doc.set_selected_tax_bps(bps);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_TAX_BASE + i as u32,
                        "invoice.tax",
                        "Tax",
                        &format_bps(bps),
                    );
                }
            }
            UiTarget::DiscPreset(i) => {
                if let Some(&bps) = DISCOUNT_PRESETS_BPS.get(i) {
                    self.doc.set_selected_discount_bps(bps);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_DISC_BASE + i as u32,
                        "invoice.discount",
                        "Discount",
                        &format_bps(bps),
                    );
                }
            }
            UiTarget::SearchInput
            | UiTarget::EditClient
            | UiTarget::EditDue
            | UiTarget::EditTerms
            | UiTarget::EditEmail
            | UiTarget::EditNotes
            | UiTarget::ItemDesc
            | UiTarget::ItemQtyVal
            | UiTarget::ItemPriceVal => {}
        }
    }

    fn apply_numeric_key(&mut self, field: FocusField, vk: u16, mods: u32, is_backspace: bool) -> bool {
        let is_price = field == FocusField::ItemPrice;
        if is_backspace {
            if self.edit_undo_armed {
                self.doc.push_undo();
                self.edit_undo_armed = false;
            }
            let buf = if is_price {
                &mut self.doc.price_buf
            } else {
                &mut self.doc.qty_buf
            };
            buf.pop();
            if is_price {
                self.doc.apply_price_buf_live();
            } else {
                self.doc.apply_qty_buf_live();
            }
            return true;
        }
        let Some(b) = vk_to_ascii(vk, mods) else {
            return false;
        };
        let allow_dot = is_price
            && self
                .doc
                .selected_invoice()
                .map(|inv| inv.currency.decimals() > 0)
                .unwrap_or(true)
            && !self.doc.price_buf.contains('.');
        let ok = b.is_ascii_digit() || (b == b'.' && allow_dot);
        if !ok {
            return false;
        }
        let max_len = if is_price { 14 } else { 4 };
        let cur_len = if is_price {
            self.doc.price_buf.len()
        } else {
            self.doc.qty_buf.len()
        };
        if cur_len >= max_len {
            return false;
        }
        if self.edit_undo_armed {
            self.doc.push_undo();
            self.edit_undo_armed = false;
        }
        if is_price {
            self.doc.price_buf.push(b as char);
            self.doc.apply_price_buf_live();
        } else {
            self.doc.qty_buf.push(b as char);
            self.doc.apply_qty_buf_live();
        }
        true
    }

    fn apply_text_key(
        &mut self,
        field: FocusField,
        vk: u16,
        mods: u32,
        input: u32,
        is_backspace: bool,
    ) -> bool {
        if matches!(field, FocusField::ItemQty | FocusField::ItemPrice) {
            return self.apply_numeric_key(field, vk, mods, is_backspace);
        }

        let max_bytes = match field {
            FocusField::Search => 48,
            FocusField::ClientName => 72,
            FocusField::DueDate => 20,
            FocusField::Terms => 48,
            FocusField::ClientEmail => 64,
            FocusField::Notes => 180,
            FocusField::ItemDesc => 88,
            _ => return false,
        };

        if field == FocusField::Search {
            self.ime.sync(&mut self.doc.search_query, input);
            let changed = if is_backspace {
                self.ime.backspace(&mut self.doc.search_query);
                true
            } else {
                self.ime
                    .key(&mut self.doc.search_query, vk, mods, max_bytes)
                    .is_some()
            };
            if changed {
                self.doc.inv_scroll = 0;
                self.doc.ensure_visible_selection_after_filter();
            }
            return changed;
        }

        let Some(inv_idx) = self.doc.selected_index() else {
            return false;
        };
        let item_idx = self.doc.selected_item_idx;

        fn field_mut<'a>(
            invs: &'a mut [Invoice],
            inv_idx: usize,
            item_idx: usize,
            field: FocusField,
        ) -> Option<&'a mut String> {
            let inv = invs.get_mut(inv_idx)?;
            match field {
                FocusField::ClientName => Some(&mut inv.client_name),
                FocusField::DueDate => Some(&mut inv.due_date),
                FocusField::Terms => Some(&mut inv.terms),
                FocusField::ClientEmail => Some(&mut inv.client_email),
                FocusField::Notes => Some(&mut inv.notes),
                FocusField::ItemDesc => inv.items.get_mut(item_idx).map(|it| &mut it.description),
                _ => None,
            }
        }

        if is_backspace {
            if self.edit_undo_armed {
                self.doc.push_undo();
                self.edit_undo_armed = false;
            }
            if let Some(target) = field_mut(&mut self.doc.invoices, inv_idx, item_idx, field) {
                self.ime.sync(target, input);
                self.ime.backspace(target);
                self.doc.dirty = true;
                return true;
            }
            return false;
        }

        let before = match field_mut(&mut self.doc.invoices, inv_idx, item_idx, field) {
            Some(s) => s.clone(),
            None => return false,
        };
        let ok = if let Some(target) = field_mut(&mut self.doc.invoices, inv_idx, item_idx, field) {
            self.ime.sync(target, input);
            self.ime.key(target, vk, mods, max_bytes).is_some()
        } else {
            false
        };
        if ok {
            if self.edit_undo_armed {
                if let Some(target) = field_mut(&mut self.doc.invoices, inv_idx, item_idx, field) {
                    let after = core::mem::replace(target, before);
                    self.doc.push_undo();
                    if let Some(target2) =
                        field_mut(&mut self.doc.invoices, inv_idx, item_idx, field)
                    {
                        *target2 = after;
                    }
                }
                self.edit_undo_armed = false;
            }
            self.doc.dirty = true;
        }
        ok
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
                        if ok {
                            self.doc
                                .sem_log
                                .log_human(ts, NID_UNDO, "key.undo", "workspace", "Ctrl+Z");
                        }
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        if ok {
                            self.doc
                                .sem_log
                                .log_human(ts, NID_REDO, "key.redo", "workspace", "Ctrl+Y");
                        }
                        return ok;
                    }
                    b'n' => {
                        self.flush_ime();
                        let id = self.doc.new_invoice(DocType::Invoice);
                        self.set_focus(FocusField::ClientName);
                        self.doc.sem_log.log_human(
                            ts,
                            NID_NEW_INV,
                            "key.new",
                            "Invoice",
                            &format!("id={id}"),
                        );
                        return true;
                    }
                    b'd' => {
                        self.flush_ime();
                        let ok = self.doc.duplicate_selected_invoice().is_some();
                        if ok {
                            self.doc
                                .sem_log
                                .log_human(ts, NID_DUP_INV, "key.dup", "Invoice", "Ctrl+D");
                        }
                        return ok;
                    }
                    b's' => {
                        self.flush_ime();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_SAVE_JSON, "key.save", "workspace", "Ctrl+S");
                        if let Err(e) = self.doc.save_json_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        return true;
                    }
                    b'p' => {
                        self.flush_ime();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_EXPORT_PDF, "key.pdf", "invoice", "Ctrl+P");
                        if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                            self.doc.status = format!("PDF export failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_EXPORT_CSV, "key.csv", "ledger", "Ctrl+E");
                        if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                            self.doc.status = format!("CSV export failed: {e}");
                        }
                        return true;
                    }
                    b'm' => {
                        self.flush_ime();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_EXPORT_MD, "key.md", "invoice", "Ctrl+M");
                        if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                            self.doc.status = format!("Markdown export failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
        }

        if self.doc.focus != FocusField::None {
            if vk == VK_ESCAPE || vk == VK_RETURN {
                self.set_focus(FocusField::None);
                return true;
            }
            if vk == VK_TAB {
                let next = self.doc.focus.next_editor_field();
                self.set_focus(next);
                return true;
            }
            if vk == VK_BACK {
                return self.apply_text_key(self.doc.focus, vk, mods, input, true);
            }
            return self.apply_text_key(self.doc.focus, vk, mods, input, false);
        }

        // Unfocused navigation keys
        match vk {
            VK_UP => {
                let ids = self.doc.filtered_invoice_ids();
                if let Some(cur) = self.doc.selected_invoice_id {
                    if let Some(pos) = ids.iter().position(|&id| id == cur) {
                        if pos > 0 {
                            self.doc.select_invoice(ids[pos - 1]);
                            if pos - 1 < self.doc.inv_scroll {
                                self.doc.inv_scroll = pos - 1;
                            }
                            return true;
                        }
                    }
                }
                false
            }
            VK_DOWN => {
                let ids = self.doc.filtered_invoice_ids();
                if let Some(cur) = self.doc.selected_invoice_id {
                    if let Some(pos) = ids.iter().position(|&id| id == cur) {
                        if pos + 1 < ids.len() {
                            self.doc.select_invoice(ids[pos + 1]);
                            if pos + 1 >= self.doc.inv_scroll + MAX_VISIBLE_INVOICES {
                                self.doc.inv_scroll = pos + 2 - MAX_VISIBLE_INVOICES;
                            }
                            return true;
                        }
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, &self.doc) {
            Some(
                UiTarget::SearchInput
                | UiTarget::EditClient
                | UiTarget::EditDue
                | UiTarget::EditTerms
                | UiTarget::EditEmail
                | UiTarget::EditNotes
                | UiTarget::ItemDesc
                | UiTarget::ItemQtyVal
                | UiTarget::ItemPriceVal,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing Helpers
    // ========================================================================

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        enabled: bool,
        active: bool,
        primary: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if primary && enabled {
            if hovered {
                mix_rgb(c(p.accent), Color::rgb(255, 255, 255), 32)
            } else {
                c(p.accent)
            }
        } else if active {
            c(p.selection)
        } else if hovered && enabled {
            mix_rgb(c(p.raised), c(p.accent), 36)
        } else if enabled {
            c(p.raised)
        } else {
            c(p.inset)
        };
        let border = if primary && enabled {
            mix_rgb(c(p.accent), Color::rgb(255, 255, 255), 50)
        } else if active || (hovered && enabled) {
            c(p.accent)
        } else {
            c(p.line)
        };
        let fg = if primary && enabled {
            Color::rgb(255, 255, 255)
        } else if active {
            c(p.on_selection)
        } else if enabled {
            c(p.text)
        } else {
            c(p.muted)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active || primary {
            Weight::Bold
        } else {
            Weight::Regular
        };
        let fitted = fit_text_ellipsis(weight, 12, label, rect.width() - 6);
        let tw = fonts::text_width(weight, 12, &fitted);
        let tx = rect.left + (rect.width() - tw) / 2;
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, 12, tx, ty, &fitted, fg, rect);
    }

    fn draw_textbox(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        value: &str,
        placeholder: &str,
        focused: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = if focused {
            mix_rgb(c(p.inset), c(p.accent), 18)
        } else {
            c(p.inset)
        };
        let bd = if focused {
            c(p.accent)
        } else if hovered {
            mix_rgb(c(p.line), c(p.accent), 110)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, bd);

        let inner = Rect::from_xywh(rect.left + 6, rect.top, rect.width() - 12, rect.height());
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        if value.is_empty() && !focused {
            let fitted = fit_text_ellipsis(Weight::Regular, 12, placeholder, inner.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                inner.left,
                ty,
                &fitted,
                c(p.muted),
                inner,
            );
        } else {
            let live_val = if focused {
                self.ime.shown(value)
            } else {
                String::from(value)
            };
            let shown = if focused {
                fit_text_tail(Weight::Regular, 12, &live_val, inner.width() - 3)
            } else {
                fit_text_ellipsis(Weight::Regular, 12, &live_val, inner.width())
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                inner.left,
                ty,
                &shown,
                c(p.text),
                inner,
            );
            if focused {
                let cx = inner.left + fonts::text_width(Weight::Regular, 12, &shown) + 1;
                if cx < rect.right - 3 {
                    surf.fill_rect(Rect::from_xywh(cx, rect.top + 4, 1, rect.height() - 8), c(p.accent));
                }
            }
        }
    }

    // ========================================================================
    // Full Frame Renderer
    // ========================================================================

    pub fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        let kpis = self.doc.kpis();

        let title = match self.doc.selected_invoice() {
            Some(inv) => format!(
                "InvoiceCraft — {} ({}){}",
                inv.number,
                inv.client_name,
                if self.doc.dirty { " *" } else { "" }
            ),
            None => String::from("InvoiceCraft"),
        };

        let mut surf = client.surface_mut(win);
        widgets::draw_window_frame(&mut surf, &self.font, &title, win.active, true);

        // Background base
        let body = Rect::new(0, layout::TITLEBAR_H, WIN_W, WIN_H);
        surf.fill_rect(body, c(p.surface));

        self.draw_toolbar(&mut surf, &p);
        self.draw_kpi_ribbon(&mut surf, &p, &kpis);
        self.draw_invoice_list(&mut surf, &p);
        self.draw_editor_pane(&mut surf, &p);
        self.draw_a4_preview(&mut surf, &p);
        self.draw_status_bar(&mut surf, &p, &kpis);

        drop(surf);
        let _ = client.commit_full(win);
        if publish {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        let sel = self.doc.selected_invoice();
        let has_sel = sel.is_some();

        self.draw_pill_btn(
            surf,
            layout::new_inv_rect(),
            "+ New",
            true,
            false,
            true,
            self.hover == Some(UiTarget::NewInvoice),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::dup_inv_rect(),
            "Dup",
            has_sel,
            false,
            false,
            self.hover == Some(UiTarget::DupInvoice),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::del_inv_rect(),
            "Del",
            has_sel,
            false,
            false,
            self.hover == Some(UiTarget::DelInvoice),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::undo_rect(),
            "Undo",
            self.doc.can_undo(),
            false,
            false,
            self.hover == Some(UiTarget::Undo),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::redo_rect(),
            "Redo",
            self.doc.can_redo(),
            false,
            false,
            self.hover == Some(UiTarget::Redo),
            p,
        );

        // Separator
        surf.fill_rect(Rect::from_xywh(238, 40, 1, 20), c(p.line));

        self.draw_pill_btn(
            surf,
            layout::save_json_rect(),
            "Save",
            true,
            false,
            false,
            self.hover == Some(UiTarget::SaveJson),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::load_json_rect(),
            "Load",
            true,
            false,
            false,
            self.hover == Some(UiTarget::LoadJson),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            has_sel,
            false,
            true,
            self.hover == Some(UiTarget::ExportPdf),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::export_csv_rect(),
            "CSV",
            true,
            false,
            false,
            self.hover == Some(UiTarget::ExportCsv),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::export_md_rect(),
            "MD",
            has_sel,
            false,
            false,
            self.hover == Some(UiTarget::ExportMd),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::reload_demo_rect(),
            "Demo",
            true,
            false,
            false,
            self.hover == Some(UiTarget::ReloadDemo),
            p,
        );

        self.draw_textbox(
            surf,
            layout::search_rect(),
            &self.doc.search_query,
            "Search client / INV #...",
            self.doc.focus == FocusField::Search,
            self.hover == Some(UiTarget::SearchInput),
            p,
        );

        for (i, &dt) in DocType::ALL.iter().enumerate() {
            let active = sel.map(|inv| inv.doc_type == dt).unwrap_or(false);
            self.draw_pill_btn(
                surf,
                layout::doctype_rect(i),
                dt.short(),
                has_sel,
                active,
                false,
                self.hover == Some(UiTarget::DocTypeBtn(i)),
                p,
            );
        }
    }

    fn draw_kpi_card(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        accent: Color,
        title: &str,
        amount_str: &str,
        subtitle: &str,
        p: &gui_core::appearance::Palette,
    ) {
        let card_bg = mix_rgb(c(p.raised), accent, 14);
        surf.fill_rounded_rect(rect, 6, card_bg);
        surf.draw_rounded_outline(rect, 6, mix_rgb(c(p.line), accent, 90));
        // Left accent stripe
        surf.fill_rounded_rect(
            Rect::from_xywh(rect.left + 3, rect.top + 5, 3, rect.height() - 10),
            2,
            accent,
        );

        let top_clip = Rect::from_xywh(rect.left + 12, rect.top + 3, rect.width() - 18, 17);
        let title_fit = fit_text_ellipsis(Weight::Bold, 12, title, 78);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            top_clip.left,
            top_clip.top,
            &title_fit,
            c(p.muted),
            top_clip,
        );

        let sub_fit = fit_text_ellipsis(Weight::Regular, 12, subtitle, top_clip.width() - 78);
        let sub_w = fonts::text_width(Weight::Regular, 12, &sub_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            top_clip.right - sub_w,
            top_clip.top,
            &sub_fit,
            accent,
            top_clip,
        );

        let val_clip = Rect::from_xywh(rect.left + 12, rect.top + 21, rect.width() - 18, 20);
        let amt_fit = fit_text_ellipsis(Weight::Bold, 14, amount_str, val_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            val_clip.left,
            val_clip.top,
            &amt_fit,
            c(p.text),
            val_clip,
        );
    }

    fn draw_kpi_ribbon(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        kpis: &KpiSummary,
    ) {
        surf.fill_rect(KPI_BAR_RECT, mix_rgb(c(p.surface), c(p.bar), 120));
        surf.fill_rect(
            Rect::new(0, KPI_BAR_RECT.bottom - 1, WIN_W, KPI_BAR_RECT.bottom),
            c(p.line),
        );

        let eq = if kpis.mixed_currencies { " eq" } else { "" };
        let paid_s = format!("{}{eq}", format_money(kpis.paid_total, kpis.currency, false));
        let pend_s = format!("{}{eq}", format_money(kpis.pending_total, kpis.currency, false));
        let over_s = format!("{}{eq}", format_money(kpis.overdue_total, kpis.currency, false));

        self.draw_kpi_card(
            surf,
            layout::kpi_paid_rect(),
            Color::rgb(16, 185, 129),
            "Total Paid",
            &paid_s,
            &format!("{} paid", kpis.paid_count),
            p,
        );
        self.draw_kpi_card(
            surf,
            layout::kpi_pending_rect(),
            Color::rgb(14, 165, 233),
            "Pending",
            &pend_s,
            &format!("{} sent / {} drf", kpis.sent_count, kpis.draft_count),
            p,
        );
        self.draw_kpi_card(
            surf,
            layout::kpi_overdue_rect(),
            Color::rgb(239, 68, 68),
            "Overdue",
            &over_s,
            &format!("{} overdue", kpis.overdue_count),
            p,
        );

        // Top row right: Status Filter pills
        for (i, &sf) in StatusFilter::ALL_MODES.iter().enumerate() {
            self.draw_pill_btn(
                surf,
                layout::filter_status_rect(i),
                sf.label(),
                true,
                self.doc.status_filter == sf,
                false,
                self.hover == Some(UiTarget::FilterStatus(i)),
                p,
            );
        }

        // Bottom row right: Currency selector + Status cycle button
        let sel = self.doc.selected_invoice();
        let has_sel = sel.is_some();
        for (i, &cur) in Currency::ALL.iter().enumerate() {
            let active = sel.map(|inv| inv.currency == cur).unwrap_or(false);
            self.draw_pill_btn(
                surf,
                layout::currency_rect(i),
                cur.code(),
                has_sel,
                active,
                false,
                self.hover == Some(UiTarget::CurrencyBtn(i)),
                p,
            );
        }

        let cyc_rect = layout::cycle_status_rect();
        if let Some(inv) = sel {
            let badge = Color::from_xrgb_u32(inv.status.badge_rgb());
            let hovered = self.hover == Some(UiTarget::CycleStatus);
            let bg = if hovered {
                mix_rgb(badge, Color::rgb(255, 255, 255), 35)
            } else {
                mix_rgb(c(p.raised), badge, 150)
            };
            surf.fill_rounded_rect(cyc_rect, 5, bg);
            surf.draw_rounded_outline(cyc_rect, 5, badge);
            let lbl = format!("Status: {} >", inv.status.name());
            let fit = fit_text_ellipsis(Weight::Bold, 12, &lbl, cyc_rect.width() - 8);
            let tw = fonts::text_width(Weight::Bold, 12, &fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                cyc_rect.left + (cyc_rect.width() - tw) / 2,
                cyc_rect.top + (cyc_rect.height() - FONT_H) / 2,
                &fit,
                Color::rgb(255, 255, 255),
                cyc_rect,
            );
        } else {
            self.draw_pill_btn(surf, cyc_rect, "Status: --", false, false, false, false, p);
        }
    }

    fn draw_invoice_list(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LIST_PANE_RECT, mix_rgb(c(p.surface), c(p.inset), 90));
        surf.fill_rect(
            Rect::new(
                LIST_PANE_RECT.right - 1,
                LIST_PANE_RECT.top,
                LIST_PANE_RECT.right,
                LIST_PANE_RECT.bottom,
            ),
            c(p.line),
        );

        let filtered = self.doc.filtered_invoice_ids();
        let vis = self.doc.visible_invoice_ids();
        let hdr_txt = format!("Invoices ({})", filtered.len());
        let hdr_clip = Rect::from_xywh(8, 128, 128, 18);
        let hdr_fit = fit_text_ellipsis(Weight::Bold, 12, &hdr_txt, hdr_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr_clip.left,
            hdr_clip.top,
            &hdr_fit,
            c(p.text),
            hdr_clip,
        );

        self.draw_pill_btn(
            surf,
            layout::inv_scroll_up_rect(),
            "^",
            self.doc.inv_scroll > 0,
            false,
            false,
            self.hover == Some(UiTarget::InvScrollUp),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::inv_scroll_dn_rect(),
            "v",
            self.doc.inv_scroll + MAX_VISIBLE_INVOICES < filtered.len(),
            false,
            false,
            self.hover == Some(UiTarget::InvScrollDn),
            p,
        );

        if vis.is_empty() {
            let empty_clip = Rect::from_xywh(10, 170, 174, 40);
            let msg = fit_text_ellipsis(Weight::Regular, 12, "No matching invoices", empty_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                empty_clip.left,
                empty_clip.top,
                &msg,
                c(p.muted),
                empty_clip,
            );
            return;
        }

        for (slot, &inv_id) in vis.iter().take(MAX_VISIBLE_INVOICES).enumerate() {
            let Some(inv) = self.doc.invoice_by_id(inv_id) else {
                continue;
            };
            let rect = layout::inv_slot_rect(slot);
            let selected = self.doc.selected_invoice_id == Some(inv.id);
            let hovered = self.hover == Some(UiTarget::InvSlot(slot));
            let st_col = Color::from_xrgb_u32(inv.status.badge_rgb());

            let bg = if selected {
                mix_rgb(c(p.raised), c(p.accent), 42)
            } else if hovered {
                mix_rgb(c(p.raised), c(p.accent), 18)
            } else {
                c(p.raised)
            };
            let bd = if selected {
                c(p.accent)
            } else if hovered {
                mix_rgb(c(p.line), c(p.accent), 100)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(rect, 6, bg);
            surf.draw_rounded_outline(rect, 6, bd);
            if selected {
                surf.fill_rounded_rect(
                    Rect::from_xywh(rect.left + 2, rect.top + 6, 3, rect.height() - 12),
                    2,
                    c(p.accent),
                );
            }

            // Row 1: Number (left) + Status badge (right)
            let badge_w = 48;
            let badge_rect = Rect::from_xywh(rect.right - badge_w - 6, rect.top + 5, badge_w, 16);
            surf.fill_rounded_rect(badge_rect, 4, mix_rgb(bg, st_col, 190));
            let st_fit = fit_text_ellipsis(Weight::Bold, 12, inv.status.name(), badge_rect.width() - 4);
            let st_tw = fonts::text_width(Weight::Bold, 12, &st_fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                badge_rect.left + (badge_rect.width() - st_tw) / 2,
                badge_rect.top,
                &st_fit,
                Color::rgb(255, 255, 255),
                badge_rect,
            );

            let num_clip = Rect::from_xywh(rect.left + 9, rect.top + 5, rect.width() - badge_w - 18, 17);
            let num_fit = fit_text_ellipsis(Weight::Bold, 12, &inv.number, num_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                num_clip.left,
                num_clip.top,
                &num_fit,
                c(p.text),
                num_clip,
            );

            // Row 2: Client Name
            let cli_clip = Rect::from_xywh(rect.left + 9, rect.top + 23, rect.width() - 16, 17);
            let cli_fit = fit_text_ellipsis(Weight::Regular, 12, &inv.client_name, cli_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                cli_clip.left,
                cli_clip.top,
                &cli_fit,
                c(p.muted),
                cli_clip,
            );

            // Row 3: DocType / Due (left) + Grand Total (right)
            let tot_s = format_money(inv.totals().grand_total, inv.currency, false);
            let tot_fit = fit_text_ellipsis(Weight::Bold, 12, &tot_s, 98);
            let tot_w = fonts::text_width(Weight::Bold, 12, &tot_fit);
            let bot_clip = Rect::from_xywh(rect.left + 9, rect.top + 42, rect.width() - 16, 17);
            let sub_meta = format!("{} {}", inv.doc_type.short(), inv.due_date.get(5..).unwrap_or(&inv.due_date));
            let meta_fit = fit_text_ellipsis(
                Weight::Regular,
                12,
                &sub_meta,
                (bot_clip.width() - tot_w - 6).max(20),
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                bot_clip.left,
                bot_clip.top,
                &meta_fit,
                c(p.muted),
                bot_clip,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                bot_clip.right - tot_w,
                bot_clip.top,
                &tot_fit,
                c(p.text),
                bot_clip,
            );
        }
    }

    fn draw_editor_pane(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(EDITOR_PANE_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(
                EDITOR_PANE_RECT.right - 1,
                EDITOR_PANE_RECT.top,
                EDITOR_PANE_RECT.right,
                EDITOR_PANE_RECT.bottom,
            ),
            c(p.line),
        );

        let sel = self.doc.selected_invoice();
        let Some(inv) = sel else {
            let empty_clip = Rect::from_xywh(210, 160, 320, 24);
            let msg = fit_text_ellipsis(
                Weight::Regular,
                14,
                "Click '+ New' to create an invoice or quote.",
                empty_clip.width(),
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                14,
                empty_clip.left,
                empty_clip.top,
                &msg,
                c(p.muted),
                empty_clip,
            );
            return;
        };

        // Pane Header
        let hdr_clip = Rect::from_xywh(202, 126, 338, 18);
        let left_h = format!("{}  {}", inv.doc_type.upper(), inv.number);
        let left_fit = fit_text_ellipsis(Weight::Bold, 12, &left_h, 210);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            hdr_clip.left,
            hdr_clip.top,
            &left_fit,
            c(p.accent),
            hdr_clip,
        );
        let issue_s = format!("Issue: {}", inv.issue_date);
        let issue_fit = fit_text_ellipsis(Weight::Regular, 12, &issue_s, 122);
        let issue_w = fonts::text_width(Weight::Regular, 12, &issue_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            hdr_clip.right - issue_w,
            hdr_clip.top,
            &issue_fit,
            c(p.muted),
            hdr_clip,
        );

        // Metadata captions & textboxes
        let draw_cap = |surf: &mut SurfaceMut<'_>, x: i32, y: i32, w: i32, text: &str| {
            let r = Rect::from_xywh(x, y, w, 14);
            let f = fit_text_ellipsis(Weight::Bold, 12, text, w);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, x, y, &f, c(p.muted), r);
        };
        draw_cap(surf, 202, 145, 190, "Client Name");
        draw_cap(surf, 414, 145, 120, "Due Date");
        self.draw_textbox(
            surf,
            layout::edit_client_rect(),
            &inv.client_name,
            "Client company name",
            self.doc.focus == FocusField::ClientName,
            self.hover == Some(UiTarget::EditClient),
            p,
        );
        self.draw_textbox(
            surf,
            layout::edit_due_rect(),
            &inv.due_date,
            "YYYY-MM-DD",
            self.doc.focus == FocusField::DueDate,
            self.hover == Some(UiTarget::EditDue),
            p,
        );

        draw_cap(surf, 202, 183, 160, "Payment Terms");
        draw_cap(surf, 374, 183, 160, "Client Email");
        self.draw_textbox(
            surf,
            layout::edit_terms_rect(),
            &inv.terms,
            "Net 15 - Wire",
            self.doc.focus == FocusField::Terms,
            self.hover == Some(UiTarget::EditTerms),
            p,
        );
        self.draw_textbox(
            surf,
            layout::edit_email_rect(),
            &inv.client_email,
            "billing@client.com",
            self.doc.focus == FocusField::ClientEmail,
            self.hover == Some(UiTarget::EditEmail),
            p,
        );

        let notes_lbl_r = Rect::from_xywh(202, 226, 42, 18);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            202,
            226,
            "Notes",
            c(p.muted),
            notes_lbl_r,
        );
        self.draw_textbox(
            surf,
            layout::edit_notes_rect(),
            &inv.notes,
            "Payment instructions or memo...",
            self.doc.focus == FocusField::Notes,
            self.hover == Some(UiTarget::EditNotes),
            p,
        );

        // Line Items Header & CRUD
        let li_hdr = format!("Line Items ({})", inv.items.len());
        let li_clip = Rect::from_xywh(202, 255, 98, 18);
        let li_fit = fit_text_ellipsis(Weight::Bold, 12, &li_hdr, li_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            li_clip.left,
            li_clip.top,
            &li_fit,
            c(p.text),
            li_clip,
        );

        let has_item = self.doc.selected_item().is_some();
        self.draw_pill_btn(
            surf,
            layout::add_item_rect(),
            "+ Item",
            true,
            false,
            true,
            self.hover == Some(UiTarget::AddItem),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::dup_item_rect(),
            "Dup",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::DupItem),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::del_item_rect(),
            "Del",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::DelItem),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::item_scroll_up_rect(),
            "^",
            self.doc.item_scroll > 0,
            false,
            false,
            self.hover == Some(UiTarget::ItemScrollUp),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::item_scroll_dn_rect(),
            "v",
            self.doc.item_scroll + MAX_VISIBLE_ITEMS < inv.items.len(),
            false,
            false,
            self.hover == Some(UiTarget::ItemScrollDn),
            p,
        );

        // Line Item Rows (up to 4 visible)
        for slot in 0..MAX_VISIBLE_ITEMS {
            let row_rect = layout::item_slot_rect(slot);
            let abs_i = self.doc.item_scroll + slot;
            if let Some(item) = inv.items.get(abs_i) {
                let is_sel = self.doc.selected_item_idx == abs_i;
                let hovered = self.hover == Some(UiTarget::ItemSlot(slot));
                let bg = if is_sel {
                    mix_rgb(c(p.raised), c(p.accent), 38)
                } else if hovered {
                    mix_rgb(c(p.inset), c(p.accent), 22)
                } else {
                    c(p.inset)
                };
                let bd = if is_sel { c(p.accent) } else { c(p.line) };
                surf.fill_rounded_rect(row_rect, 4, bg);
                surf.draw_rounded_outline(row_rect, 4, bd);

                let ty = row_rect.top + (row_rect.height() - FONT_H) / 2;
                let amt_s = format_money(item.line_total(), inv.currency, false);
                let amt_fit = fit_text_ellipsis(Weight::Bold, 12, &amt_s, 86);
                let amt_w = fonts::text_width(Weight::Bold, 12, &amt_fit);
                let qty_s = format!("x{}", item.qty);
                let qty_w = fonts::text_width(Weight::Regular, 12, &qty_s);

                let right_amt_x = row_rect.right - 6 - amt_w;
                let qty_x = right_amt_x - 8 - qty_w;
                let desc_w = (qty_x - (row_rect.left + 8) - 6).max(30);
                let desc_s = format!("{}. {}", abs_i + 1, item.description);
                let desc_fit = fit_text_ellipsis(Weight::Regular, 12, &desc_s, desc_w);

                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    row_rect.left + 8,
                    ty,
                    &desc_fit,
                    c(p.text),
                    Rect::from_xywh(row_rect.left + 6, row_rect.top, desc_w + 4, row_rect.height()),
                );
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    qty_x,
                    ty,
                    &qty_s,
                    c(p.muted),
                    row_rect,
                );
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    right_amt_x,
                    ty,
                    &amt_fit,
                    c(p.text),
                    row_rect,
                );
            } else {
                surf.fill_rounded_rect(row_rect, 4, mix_rgb(c(p.surface), c(p.inset), 80));
                surf.draw_rounded_outline(row_rect, 4, mix_rgb(c(p.surface), c(p.line), 110));
            }
        }

        // Selected Line Item Inline Editor Card
        let ed_box = layout::item_editor_box_rect();
        surf.fill_rounded_rect(ed_box, 6, c(p.raised));
        surf.draw_rounded_outline(ed_box, 6, c(p.line));
        let sel_item_hdr = if has_item {
            format!("Edit Line Item #{}", self.doc.selected_item_idx + 1)
        } else {
            String::from("No Line Item Selected (click + Item)")
        };
        draw_cap(surf, 208, 389, 320, &sel_item_hdr);

        let desc_val = self
            .doc
            .selected_item()
            .map(|it| it.description.as_str())
            .unwrap_or("");
        self.draw_textbox(
            surf,
            layout::item_desc_rect(),
            desc_val,
            "Line item description...",
            self.doc.focus == FocusField::ItemDesc,
            self.hover == Some(UiTarget::ItemDesc),
            p,
        );

        let qty_cap = Rect::from_xywh(208, 436, 26, 18);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 208, 436, "Qty", c(p.muted), qty_cap);
        self.draw_pill_btn(
            surf,
            layout::item_qty_dec_rect(),
            "-",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::ItemQtyDec),
            p,
        );
        self.draw_textbox(
            surf,
            layout::item_qty_val_rect(),
            &self.doc.qty_buf,
            "1",
            self.doc.focus == FocusField::ItemQty,
            self.hover == Some(UiTarget::ItemQtyVal),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::item_qty_inc_rect(),
            "+",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::ItemQtyInc),
            p,
        );

        let unit_cap = Rect::from_xywh(328, 436, 30, 18);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            328,
            436,
            "Unit",
            c(p.muted),
            unit_cap,
        );
        self.draw_pill_btn(
            surf,
            layout::item_price_dec_rect(),
            "-",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::ItemPriceDec),
            p,
        );
        self.draw_textbox(
            surf,
            layout::item_price_val_rect(),
            &self.doc.price_buf,
            "0.00",
            self.doc.focus == FocusField::ItemPrice,
            self.hover == Some(UiTarget::ItemPriceVal),
            p,
        );
        self.draw_pill_btn(
            surf,
            layout::item_price_inc_rect(),
            "+",
            has_item,
            false,
            false,
            self.hover == Some(UiTarget::ItemPriceInc),
            p,
        );

        // VAT/Tax & Discount Presets + Live Totals
        let totals = inv.totals();
        let tax_lbl_r = Rect::from_xywh(202, 475, 58, 18);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            202,
            475,
            "VAT/Tax",
            c(p.muted),
            tax_lbl_r,
        );
        for (i, &bps) in TAX_PRESETS_BPS.iter().enumerate() {
            let lbl = format_bps(bps);
            self.draw_pill_btn(
                surf,
                layout::tax_preset_rect(i),
                &lbl,
                true,
                inv.tax_bps == bps,
                false,
                self.hover == Some(UiTarget::TaxPreset(i)),
                p,
            );
        }
        let sub_clip = Rect::from_xywh(406, 475, 134, 18);
        let sub_s = format!("Sub {}", format_money(totals.subtotal, inv.currency, false));
        let sub_fit = fit_text_ellipsis(Weight::Regular, 12, &sub_s, sub_clip.width());
        let sub_w = fonts::text_width(Weight::Regular, 12, &sub_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sub_clip.right - sub_w,
            sub_clip.top,
            &sub_fit,
            c(p.muted),
            sub_clip,
        );

        let disc_lbl_r = Rect::from_xywh(202, 501, 58, 18);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            202,
            501,
            "Discount",
            c(p.muted),
            disc_lbl_r,
        );
        for (i, &bps) in DISCOUNT_PRESETS_BPS.iter().enumerate() {
            let lbl = format_bps(bps);
            self.draw_pill_btn(
                surf,
                layout::disc_preset_rect(i),
                &lbl,
                true,
                inv.discount_bps == bps,
                false,
                self.hover == Some(UiTarget::DiscPreset(i)),
                p,
            );
        }
        let tax_clip = Rect::from_xywh(406, 501, 134, 18);
        let tax_s = format!("Tax {}", format_money(totals.tax_amount, inv.currency, false));
        let tax_fit = fit_text_ellipsis(Weight::Regular, 12, &tax_s, tax_clip.width());
        let tax_w = fonts::text_width(Weight::Regular, 12, &tax_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            tax_clip.right - tax_w,
            tax_clip.top,
            &tax_fit,
            c(p.muted),
            tax_clip,
        );

        // Grand Total Readout Strip
        let tot_r = layout::total_readout_rect();
        let tot_bg = mix_rgb(c(p.raised), c(p.accent), 36);
        surf.fill_rounded_rect(tot_r, 5, tot_bg);
        surf.draw_rounded_outline(tot_r, 5, c(p.accent));
        let left_tot = if totals.discount_amount > 0 {
            format!(
                "GRAND TOTAL (Disc -{})",
                format_money(totals.discount_amount, inv.currency, false)
            )
        } else {
            String::from("GRAND TOTAL DUE")
        };
        let grand_s = format_money(totals.grand_total, inv.currency, false);
        let grand_fit = fit_text_ellipsis(Weight::Bold, 14, &grand_s, 136);
        let grand_w = fonts::text_width(Weight::Bold, 14, &grand_fit);
        let left_fit = fit_text_ellipsis(
            Weight::Bold,
            12,
            &left_tot,
            (tot_r.width() - grand_w - 20).max(40),
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tot_r.left + 8,
            tot_r.top + (tot_r.height() - FONT_H) / 2,
            &left_fit,
            c(p.text),
            tot_r,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            tot_r.right - 8 - grand_w,
            tot_r.top + (tot_r.height() - FONT_H) / 2,
            &grand_fit,
            c(p.accent),
            tot_r,
        );
    }

    /// Render the bright, crisp live WYSIWYG A4 Invoice Paper Preview Card inside dark-glass canvas.
    fn draw_a4_preview(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Dark-glass mat background
        surf.fill_rect(PREVIEW_PANE_RECT, mix_rgb(c(p.inset), Color::rgb(6, 10, 18), 110));

        // Subtle multi-step paper shadow
        let shadow2 = Rect::from_xywh(
            PAPER_RECT.left + 4,
            PAPER_RECT.top + 5,
            PAPER_RECT.width(),
            PAPER_RECT.height(),
        );
        surf.fill_rounded_rect(shadow2, 5, Color::rgb(6, 9, 16));
        let shadow1 = Rect::from_xywh(
            PAPER_RECT.left + 2,
            PAPER_RECT.top + 3,
            PAPER_RECT.width(),
            PAPER_RECT.height(),
        );
        surf.fill_rounded_rect(shadow1, 5, Color::rgb(12, 18, 30));

        // Bright crisp white A4 sheet
        let white = Color::rgb(255, 255, 255);
        let navy = Color::rgb(22, 34, 58);
        let accent = Color::rgb(37, 99, 235);
        let ink = Color::rgb(15, 23, 42);
        let slate = Color::rgb(71, 85, 105);
        let muted = Color::rgb(100, 116, 139);
        let hairline = Color::rgb(226, 232, 240);
        let tint_row = Color::rgb(248, 250, 252);
        let hdr_tbl = Color::rgb(241, 245, 249);
        let sel_row = Color::rgb(239, 246, 255);

        surf.fill_rounded_rect(PAPER_RECT, 4, white);
        surf.draw_rounded_outline(PAPER_RECT, 4, Color::rgb(203, 213, 225));

        let Some(inv) = self.doc.selected_invoice() else {
            let fit = fit_text_ellipsis(Weight::Regular, 12, "No invoice selected", 260);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                PAPER_RECT.left + 24,
                PAPER_RECT.top + 48,
                &fit,
                slate,
                PAPER_RECT,
            );
            return;
        };

        let px = PAPER_RECT.left;
        let py = PAPER_RECT.top;
        let pw = PAPER_RECT.width();

        // 1. Corporate Navy Banner
        let banner = Rect::from_xywh(px + 1, py + 1, pw - 2, 48);
        surf.fill_rect(banner, navy);
        surf.fill_rect(Rect::from_xywh(px + 1, py + 49, pw - 2, 3), accent);

        let brand_clip = Rect::from_xywh(px + 10, py + 8, 178, 18);
        let brand_fit = fit_text_ellipsis(Weight::Bold, 12, &self.doc.seller.company, brand_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            brand_clip.left,
            brand_clip.top,
            &brand_fit,
            white,
            brand_clip,
        );

        let mail_clip = Rect::from_xywh(px + 10, py + 26, 178, 16);
        let mail_fit = fit_text_ellipsis(Weight::Regular, 12, &self.doc.seller.email, mail_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            mail_clip.left,
            mail_clip.top,
            &mail_fit,
            Color::rgb(203, 213, 225),
            mail_clip,
        );

        let dt_txt = inv.doc_type.upper();
        let dt_w = fonts::text_width(Weight::Bold, 14, dt_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            px + pw - 10 - dt_w,
            py + 7,
            dt_txt,
            white,
            banner,
        );
        let num_fit = fit_text_ellipsis(Weight::Bold, 12, &inv.number, 108);
        let num_w = fonts::text_width(Weight::Bold, 12, &num_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            px + pw - 10 - num_w,
            py + 26,
            &num_fit,
            Color::rgb(147, 197, 253),
            banner,
        );

        // 2. Bill-To & Status / Dates block (py + 58 .. py + 108)
        let bill_y = py + 58;
        let bill_clip = Rect::from_xywh(px + 10, bill_y, 178, 52);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            bill_clip.left,
            bill_y,
            "BILL TO",
            accent,
            bill_clip,
        );
        let cn_fit = fit_text_ellipsis(Weight::Bold, 12, &inv.client_name, bill_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            bill_clip.left,
            bill_y + 16,
            &cn_fit,
            ink,
            bill_clip,
        );
        let ce_fit = fit_text_ellipsis(Weight::Regular, 12, &inv.client_email, bill_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            bill_clip.left,
            bill_y + 32,
            &ce_fit,
            slate,
            bill_clip,
        );

        // Status Stamp + Issue/Due Dates on Right
        let st_col = Color::from_xrgb_u32(inv.status.badge_rgb());
        let st_r = Rect::from_xywh(px + pw - 74, bill_y, 64, 17);
        surf.fill_rounded_rect(st_r, 4, st_col);
        let st_txt = inv.status.upper();
        let st_tw = fonts::text_width(Weight::Bold, 12, st_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            st_r.left + (st_r.width() - st_tw) / 2,
            st_r.top + 1,
            st_txt,
            white,
            st_r,
        );

        let date_clip = Rect::from_xywh(px + 190, bill_y + 20, pw - 200, 32);
        let iss_s = format!("Iss {}", inv.issue_date);
        let iss_fit = fit_text_ellipsis(Weight::Regular, 12, &iss_s, date_clip.width());
        let iss_w = fonts::text_width(Weight::Regular, 12, &iss_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            date_clip.right - iss_w,
            bill_y + 20,
            &iss_fit,
            muted,
            date_clip,
        );
        let due_s = format!("Due {}", inv.due_date);
        let due_fit = fit_text_ellipsis(Weight::Bold, 12, &due_s, date_clip.width());
        let due_w = fonts::text_width(Weight::Bold, 12, &due_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            date_clip.right - due_w,
            bill_y + 35,
            &due_fit,
            ink,
            date_clip,
        );

        // Divider
        let tbl_y = py + 114;
        surf.fill_rect(Rect::from_xywh(px + 10, tbl_y - 4, pw - 20, 1), hairline);

        // 3. Line-Item Table (tbl_y .. tbl_y + 144)
        let tbl_x = px + 10;
        let tbl_w = pw - 20;
        let hdr_r = Rect::from_xywh(tbl_x, tbl_y, tbl_w, 19);
        surf.fill_rect(hdr_r, hdr_tbl);
        surf.draw_rect_outline(hdr_r, hairline, 1);

        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tbl_x + 4, tbl_y + 2, "DESCRIPTION", navy, hdr_r);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tbl_x + 158, tbl_y + 2, "QTY", navy, hdr_r);
        let amt_hdr_w = fonts::text_width(Weight::Bold, 12, "AMOUNT");
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tbl_x + tbl_w - 4 - amt_hdr_w,
            tbl_y + 2,
            "AMOUNT",
            navy,
            hdr_r,
        );

        let max_paper_rows = 6usize;
        let row_h = 20;
        let mut ry = tbl_y + 19;
        for (i, item) in inv.items.iter().take(max_paper_rows).enumerate() {
            let row_r = Rect::from_xywh(tbl_x, ry, tbl_w, row_h);
            let bg = if i == self.doc.selected_item_idx {
                sel_row
            } else if i % 2 == 1 {
                tint_row
            } else {
                white
            };
            surf.fill_rect(row_r, bg);
            surf.fill_rect(Rect::from_xywh(tbl_x, ry + row_h - 1, tbl_w, 1), hairline);

            let desc_clip = Rect::from_xywh(tbl_x + 4, ry + 2, 150, row_h - 2);
            let desc_fit = fit_text_ellipsis(Weight::Regular, 12, &item.description, desc_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                desc_clip.left,
                ry + 2,
                &desc_fit,
                ink,
                desc_clip,
            );

            let q_s = format!("{}", item.qty);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                tbl_x + 162,
                ry + 2,
                &q_s,
                slate,
                row_r,
            );

            let a_s = format_money(item.line_total(), inv.currency, false);
            let a_fit = fit_text_ellipsis(Weight::Bold, 12, &a_s, 96);
            let a_w = fonts::text_width(Weight::Bold, 12, &a_fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                tbl_x + tbl_w - 4 - a_w,
                ry + 2,
                &a_fit,
                ink,
                row_r,
            );
            ry += row_h;
        }

        if inv.items.len() > max_paper_rows {
            let extra = inv.items.len() - max_paper_rows;
            let more = format!("+ {extra} more item(s) in PDF export");
            let more_clip = Rect::from_xywh(tbl_x + 4, ry + 2, tbl_w - 8, 16);
            let more_fit = fit_text_ellipsis(Weight::Regular, 12, &more, more_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                more_clip.left,
                more_clip.top,
                &more_fit,
                muted,
                more_clip,
            );
        }

        // 4. Financial Totals Breakdown (right-aligned card at py + 266 .. py + 344)
        let totals = inv.totals();
        let sum_x = px + 116;
        let sum_y = py + 266;
        let sum_w = pw - 126;
        let sum_r = Rect::from_xywh(sum_x, sum_y, sum_w, 78);
        surf.fill_rounded_rect(sum_r, 4, tint_row);
        surf.draw_rounded_outline(sum_r, 4, hairline);

        let draw_sum_row = |surf: &mut SurfaceMut<'_>, y: i32, lbl: &str, val: &str, col: Color| {
            let clip = Rect::from_xywh(sum_x + 6, y, sum_w - 12, 16);
            let v_fit = fit_text_ellipsis(Weight::Regular, 12, val, 92);
            let v_w = fonts::text_width(Weight::Regular, 12, &v_fit);
            let l_fit = fit_text_ellipsis(Weight::Regular, 12, lbl, (clip.width() - v_w - 4).max(20));
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, clip.left, y, &l_fit, slate, clip);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                clip.right - v_w,
                y,
                &v_fit,
                col,
                clip,
            );
        };

        draw_sum_row(
            surf,
            sum_y + 4,
            "Subtotal",
            &format_money(totals.subtotal, inv.currency, false),
            ink,
        );
        let disc_lbl = format!("Disc ({})", format_bps(inv.discount_bps));
        let disc_val = if totals.discount_amount > 0 {
            format!("-{}", format_money(totals.discount_amount, inv.currency, false))
        } else {
            format_money(0, inv.currency, false)
        };
        draw_sum_row(surf, sum_y + 20, &disc_lbl, &disc_val, slate);
        let tax_lbl = format!("VAT ({})", format_bps(inv.tax_bps));
        draw_sum_row(
            surf,
            sum_y + 36,
            &tax_lbl,
            &format_money(totals.tax_amount, inv.currency, false),
            ink,
        );

        let tot_bar = Rect::from_xywh(sum_x, sum_y + 54, sum_w, 24);
        surf.fill_rounded_rect(tot_bar, 4, navy);
        let gt_s = format_money(totals.grand_total, inv.currency, false);
        let gt_fit = fit_text_ellipsis(Weight::Bold, 12, &gt_s, 112);
        let gt_w = fonts::text_width(Weight::Bold, 12, &gt_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tot_bar.left + 7,
            tot_bar.top + 4,
            "TOTAL",
            white,
            tot_bar,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tot_bar.right - 7 - gt_w,
            tot_bar.top + 4,
            &gt_fit,
            Color::rgb(147, 197, 253),
            tot_bar,
        );

        // Currency indicator badge on left of totals
        let cur_r = Rect::from_xywh(px + 10, sum_y + 4, 96, 44);
        surf.fill_rounded_rect(cur_r, 4, tint_row);
        surf.draw_rounded_outline(cur_r, 4, hairline);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, cur_r.left + 6, cur_r.top + 5, "CURRENCY", muted, cur_r);
        let cur_line = format!("{} ({})", inv.currency.code(), inv.currency.symbol());
        let cur_fit = fit_text_ellipsis(Weight::Bold, 12, &cur_line, cur_r.width() - 12);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, cur_r.left + 6, cur_r.top + 22, &cur_fit, navy, cur_r);

        // 5. Terms, Notes & Corporate Footer (py + 352 .. py + 414)
        let ft_y = py + 350;
        surf.fill_rect(Rect::from_xywh(px + 10, ft_y, pw - 20, 1), hairline);
        let terms_clip = Rect::from_xywh(px + 10, ft_y + 4, pw - 20, 15);
        let terms_s = format!("Terms: {}", inv.terms);
        let terms_fit = fit_text_ellipsis(Weight::Bold, 12, &terms_s, terms_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            terms_clip.left,
            terms_clip.top,
            &terms_fit,
            slate,
            terms_clip,
        );

        let note_lines = wrap_text_lines(Weight::Regular, 12, &inv.notes, pw - 20, 2);
        for (li, line) in note_lines.iter().enumerate() {
            let nr = Rect::from_xywh(px + 10, ft_y + 20 + li as i32 * 14, pw - 20, 15);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, nr.left, nr.top, line, muted, nr);
        }

        let foot_clip = Rect::from_xywh(px + 10, py + PAPER_RECT.height() - 17, pw - 20, 15);
        let foot_s = format!("Tax ID: {} | {}", self.doc.seller.tax_id, self.doc.seller.bank_info);
        let foot_fit = fit_text_ellipsis(Weight::Regular, 12, &foot_s, foot_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            foot_clip.left,
            foot_clip.top,
            &foot_fit,
            muted,
            foot_clip,
        );
    }

    fn draw_status_bar(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        kpis: &KpiSummary,
    ) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let num = self
            .doc
            .selected_invoice()
            .map(|i| i.number.as_str())
            .unwrap_or("--");
        let line = format!(
            "{num}  |  {} docs  |  Ctrl+N New  Ctrl+P PDF  Ctrl+S Save  Ctrl+Z/Y  |  {}",
            kpis.total_count, self.doc.status
        );
        let fitted = fit_text_ellipsis(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2,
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
        "InvoiceCraft",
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
                    let ts = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("invoicecraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts,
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
                        let ts = now_ms();
                        let delta = if p.wheel > 0 { -1 } else { 1 };
                        if LIST_PANE_RECT.contains_point(p.x, p.y) {
                            app.doc.scroll_invoices(delta);
                            app.doc.sem_log.log_human(
                                ts,
                                NID_INV_LIST_SCROLL,
                                "wheel.scroll",
                                "Invoices List",
                                &format!("offset={}", app.doc.inv_scroll),
                            );
                            redraw = true;
                            user_interaction = true;
                        } else if EDITOR_PANE_RECT.contains_point(p.x, p.y) {
                            app.doc.scroll_items(delta);
                            app.doc.sem_log.log_human(
                                ts,
                                NID_ITEM_LIST_SCROLL,
                                "wheel.scroll",
                                "Line Items List",
                                &format!("offset={}", app.doc.item_scroll),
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
