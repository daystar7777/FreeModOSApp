//! InvoiceCraft — Core stateful workspace engine: invoice & line-item CRUD,
//! sequential numbering, client/status filtering, 24-level Undo/Redo, KPI
//! reporting, and `FsBackend`-abstracted export/persistence operations.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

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

use crate::export::{
    export_invoice_markdown, export_invoice_pdf, export_ledger_csv, numbered_pdf_path,
    parse_workspace_json, serialize_workspace_json, WorkspaceData, DEFAULT_CSV_PATH,
    DEFAULT_JSON_PATH, DEFAULT_MD_PATH, DEFAULT_PDF_PATH,
};
use crate::model::{
    compute_kpis, format_bps, format_money, format_money_plain, parse_money_input,
    parse_qty_input, Currency, DocType, FocusField, Invoice, InvoiceStatus, KpiSummary, LineItem,
    SellerProfile, StatusFilter,
};
use crate::showcase::build_showcase;

pub const MAX_UNDO: usize = 24;
pub const MAX_VISIBLE_INVOICES: usize = 6;
pub const MAX_VISIBLE_ITEMS: usize = 4;

#[derive(Debug, Clone)]
struct UndoSnapshot {
    invoices: Vec<Invoice>,
    selected_invoice_id: Option<u32>,
    selected_item_idx: usize,
    next_invoice_id: u32,
    next_item_id: u32,
    next_seq: u32,
}

/// Complete InvoiceCraft application document state (pure integer, compiles on host & FreeModOS).
pub struct InvoiceDocument {
    pub seller: SellerProfile,
    pub invoices: Vec<Invoice>,
    pub selected_invoice_id: Option<u32>,
    pub selected_item_idx: usize,
    pub next_invoice_id: u32,
    pub next_item_id: u32,
    pub next_seq: u32,

    pub status_filter: StatusFilter,
    pub search_query: String,
    pub inv_scroll: usize,
    pub item_scroll: usize,
    pub focus: FocusField,

    /// Editable inline numeric buffers synced to the selected line item's Qty and Unit Price.
    pub qty_buf: String,
    pub price_buf: String,

    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl InvoiceDocument {
    pub fn new() -> Self {
        let (seller, invoices, next_inv_id, next_item_id, next_seq) = build_showcase();
        let selected_invoice_id = invoices.first().map(|inv| inv.id);
        let mut doc = Self {
            seller,
            invoices,
            selected_invoice_id,
            selected_item_idx: 0,
            next_invoice_id: next_inv_id,
            next_item_id,
            next_seq,
            status_filter: StatusFilter::All,
            search_query: String::new(),
            inv_scroll: 0,
            item_scroll: 0,
            focus: FocusField::None,
            qty_buf: String::new(),
            price_buf: String::new(),
            dirty: false,
            status: String::from(
                "Ready — 5 client invoices loaded (INV-2026-041..045). Click PDF to export A4.",
            ),
            sem_log: SemanticLogger::new("invoicecraft"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.sync_item_buffers();
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "invoicecraft",
            &format!("invoices={} next_seq={}", doc.invoices.len(), doc.next_seq),
        );
        doc
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        let (seller, invoices, next_inv_id, next_item_id, next_seq) = build_showcase();
        self.seller = seller;
        self.invoices = invoices;
        self.selected_invoice_id = self.invoices.first().map(|inv| inv.id);
        self.selected_item_idx = 0;
        self.next_invoice_id = next_inv_id;
        self.next_item_id = next_item_id;
        self.next_seq = next_seq;
        self.status_filter = StatusFilter::All;
        self.search_query.clear();
        self.inv_scroll = 0;
        self.item_scroll = 0;
        self.focus = FocusField::None;
        self.dirty = false;
        self.sync_item_buffers();
        self.status = String::from("Reloaded 5-invoice executive showcase (INV-2026-041..045)");
    }

    // ------------------------------------------------------------------------
    // Undo / Redo (24 levels)
    // ------------------------------------------------------------------------

    fn capture_snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            invoices: self.invoices.clone(),
            selected_invoice_id: self.selected_invoice_id,
            selected_item_idx: self.selected_item_idx,
            next_invoice_id: self.next_invoice_id,
            next_item_id: self.next_item_id,
            next_seq: self.next_seq,
        }
    }

    fn restore_snapshot(&mut self, snap: UndoSnapshot) {
        self.invoices = snap.invoices;
        self.selected_invoice_id = snap.selected_invoice_id;
        self.selected_item_idx = snap.selected_item_idx;
        self.next_invoice_id = snap.next_invoice_id;
        self.next_item_id = snap.next_item_id;
        self.next_seq = snap.next_seq;
        self.clamp_selection();
        self.sync_item_buffers();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.capture_snapshot());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.capture_snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(prev);
        self.dirty = true;
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(next);
        self.dirty = true;
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    // ------------------------------------------------------------------------
    // Selection, Filtering, and KPI Queries
    // ------------------------------------------------------------------------

    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected_invoice_id?;
        self.invoices.iter().position(|inv| inv.id == id)
    }

    pub fn selected_invoice(&self) -> Option<&Invoice> {
        self.selected_index().and_then(|i| self.invoices.get(i))
    }

    pub fn selected_invoice_mut(&mut self) -> Option<&mut Invoice> {
        let idx = self.selected_index()?;
        self.invoices.get_mut(idx)
    }

    pub fn selected_item(&self) -> Option<&LineItem> {
        let inv = self.selected_invoice()?;
        inv.items.get(self.selected_item_idx)
    }

    /// KPI reporting currency follows the currently selected invoice (or USD if empty).
    pub fn report_currency(&self) -> Currency {
        self.selected_invoice()
            .map(|inv| inv.currency)
            .unwrap_or(Currency::Usd)
    }

    pub fn kpis(&self) -> KpiSummary {
        compute_kpis(&self.invoices, self.report_currency())
    }

    pub fn filtered_invoice_ids(&self) -> Vec<u32> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for inv in &self.invoices {
            if !self.status_filter.matches(inv.status) {
                continue;
            }
            if !q.is_empty() {
                let hay_num = inv.number.to_ascii_lowercase();
                let hay_cli = inv.client_name.to_ascii_lowercase();
                let hay_mail = inv.client_email.to_ascii_lowercase();
                if !hay_num.contains(&q) && !hay_cli.contains(&q) && !hay_mail.contains(&q) {
                    continue;
                }
            }
            out.push(inv.id);
        }
        out
    }

    pub fn visible_invoice_ids(&self) -> Vec<u32> {
        let all = self.filtered_invoice_ids();
        let max_scroll = all.len().saturating_sub(MAX_VISIBLE_INVOICES);
        let start = self.inv_scroll.min(max_scroll);
        all.into_iter()
            .skip(start)
            .take(MAX_VISIBLE_INVOICES)
            .collect()
    }

    pub fn invoice_by_id(&self, id: u32) -> Option<&Invoice> {
        self.invoices.iter().find(|inv| inv.id == id)
    }

    pub fn clamp_selection(&mut self) {
        if let Some(idx) = self.selected_index() {
            let item_len = self.invoices[idx].items.len();
            if item_len == 0 {
                self.selected_item_idx = 0;
                self.item_scroll = 0;
            } else {
                self.selected_item_idx = self.selected_item_idx.min(item_len - 1);
                let max_is = item_len.saturating_sub(MAX_VISIBLE_ITEMS);
                self.item_scroll = self.item_scroll.min(max_is);
            }
        } else if let Some(first) = self.invoices.first() {
            self.selected_invoice_id = Some(first.id);
            self.selected_item_idx = 0;
            self.item_scroll = 0;
        } else {
            self.selected_invoice_id = None;
            self.selected_item_idx = 0;
            self.item_scroll = 0;
        }
        let filtered_len = self.filtered_invoice_ids().len();
        let max_inv_scroll = filtered_len.saturating_sub(MAX_VISIBLE_INVOICES);
        self.inv_scroll = self.inv_scroll.min(max_inv_scroll);
    }

    pub fn ensure_visible_selection_after_filter(&mut self) {
        let filtered = self.filtered_invoice_ids();
        if filtered.is_empty() {
            self.inv_scroll = 0;
            return;
        }
        let cur_in_filtered = self
            .selected_invoice_id
            .map(|id| filtered.contains(&id))
            .unwrap_or(false);
        if !cur_in_filtered {
            self.selected_invoice_id = Some(filtered[0]);
            self.selected_item_idx = 0;
            self.item_scroll = 0;
            self.sync_item_buffers();
        }
        self.inv_scroll = self
            .inv_scroll
            .min(filtered.len().saturating_sub(MAX_VISIBLE_INVOICES));
    }

    pub fn sync_item_buffers(&mut self) {
        let vals = self.selected_invoice().and_then(|inv| {
            inv.items
                .get(self.selected_item_idx)
                .map(|it| (it.qty, it.unit_price, inv.currency))
        });
        if let Some((qty, price, cur)) = vals {
            self.qty_buf = format!("{qty}");
            self.price_buf = format_money_plain(price, cur);
        } else {
            self.qty_buf.clear();
            self.price_buf.clear();
        }
    }

    pub fn select_invoice(&mut self, id: u32) -> bool {
        if !self.invoices.iter().any(|inv| inv.id == id) {
            return false;
        }
        self.selected_invoice_id = Some(id);
        self.selected_item_idx = 0;
        self.item_scroll = 0;
        self.sync_item_buffers();
        if let Some(inv) = self.selected_invoice() {
            self.status = format!(
                "Selected {} ({} — {})",
                inv.number,
                inv.client_name,
                format_money(inv.totals().grand_total, inv.currency, false)
            );
        }
        true
    }

    pub fn select_item(&mut self, item_idx: usize) -> bool {
        let Some(inv) = self.selected_invoice() else {
            return false;
        };
        if item_idx >= inv.items.len() {
            return false;
        }
        self.selected_item_idx = item_idx;
        if item_idx < self.item_scroll {
            self.item_scroll = item_idx;
        } else if item_idx >= self.item_scroll + MAX_VISIBLE_ITEMS {
            self.item_scroll = item_idx + 1 - MAX_VISIBLE_ITEMS;
        }
        self.sync_item_buffers();
        true
    }

    pub fn scroll_invoices(&mut self, delta: i32) {
        let max_s = self
            .filtered_invoice_ids()
            .len()
            .saturating_sub(MAX_VISIBLE_INVOICES);
        if delta < 0 {
            self.inv_scroll = self.inv_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.inv_scroll = (self.inv_scroll + delta as usize).min(max_s);
        }
    }

    pub fn scroll_items(&mut self, delta: i32) {
        let len = self.selected_invoice().map(|i| i.items.len()).unwrap_or(0);
        let max_s = len.saturating_sub(MAX_VISIBLE_ITEMS);
        if delta < 0 {
            self.item_scroll = self
                .item_scroll
                .saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.item_scroll = (self.item_scroll + delta as usize).min(max_s);
        }
    }

    pub fn set_status_filter(&mut self, filter: StatusFilter) {
        self.status_filter = filter;
        self.inv_scroll = 0;
        self.ensure_visible_selection_after_filter();
        let n = self.filtered_invoice_ids().len();
        self.status = format!("Filter: {} ({n} matching)", filter.label());
    }

    pub fn set_search_query(&mut self, q: &str) {
        self.search_query = String::from(q);
        self.inv_scroll = 0;
        self.ensure_visible_selection_after_filter();
        let n = self.filtered_invoice_ids().len();
        self.status = if self.search_query.is_empty() {
            format!("Search cleared ({n} invoices)")
        } else {
            format!("Search '{}' ({n} matching)", self.search_query)
        };
    }

    // ------------------------------------------------------------------------
    // Invoice CRUD & Document Properties
    // ------------------------------------------------------------------------

    pub fn new_invoice(&mut self, doc_type: DocType) -> u32 {
        self.push_undo();
        let id = self.next_invoice_id;
        self.next_invoice_id += 1;
        let item_id = self.next_item_id;
        self.next_item_id += 1;
        let seq = self.next_seq;
        self.next_seq += 1;

        let cur = self.report_currency();
        let default_price = match cur {
            Currency::Krw => 500_000,
            Currency::Usd | Currency::Eur => 15_000,
        };
        let number = format!("{}-2026-{:03}", doc_type.prefix(), seq);
        let inv = Invoice {
            id,
            number: number.clone(),
            doc_type,
            status: InvoiceStatus::Draft,
            currency: cur,
            client_name: String::from("New Client Corp."),
            client_email: String::from("billing@client.com"),
            client_address: String::from("100 Enterprise Plaza"),
            issue_date: String::from("2026-03-25"),
            due_date: String::from("2026-04-09"),
            terms: String::from("Net 15 - Wire / ACH"),
            notes: String::from("Thank you for your business."),
            discount_bps: 0,
            tax_bps: 1000,
            items: vec![LineItem {
                id: item_id,
                description: String::from("Consulting & Design Services"),
                qty: 1,
                unit_price: default_price,
            }],
        };
        self.invoices.push(inv);
        self.status_filter = StatusFilter::All;
        self.search_query.clear();
        self.selected_invoice_id = Some(id);
        self.selected_item_idx = 0;
        self.item_scroll = 0;
        let len = self.filtered_invoice_ids().len();
        self.inv_scroll = len.saturating_sub(MAX_VISIBLE_INVOICES);
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Created {} ({})", number, doc_type.name());
        id
    }

    pub fn duplicate_selected_invoice(&mut self) -> Option<u32> {
        let src = self.selected_invoice()?.clone();
        self.push_undo();
        let id = self.next_invoice_id;
        self.next_invoice_id += 1;
        let seq = self.next_seq;
        self.next_seq += 1;

        let mut dup = src;
        dup.id = id;
        dup.number = format!("{}-2026-{:03}", dup.doc_type.prefix(), seq);
        dup.status = InvoiceStatus::Draft;
        for it in &mut dup.items {
            it.id = self.next_item_id;
            self.next_item_id += 1;
        }
        let num = dup.number.clone();
        self.invoices.push(dup);
        self.status_filter = StatusFilter::All;
        self.search_query.clear();
        self.selected_invoice_id = Some(id);
        self.selected_item_idx = 0;
        self.item_scroll = 0;
        let len = self.filtered_invoice_ids().len();
        self.inv_scroll = len.saturating_sub(MAX_VISIBLE_INVOICES);
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Duplicated invoice as {num} (Draft)");
        Some(id)
    }

    pub fn delete_selected_invoice(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        let removed = self.invoices.remove(idx);
        if self.invoices.is_empty() {
            self.selected_invoice_id = None;
        } else {
            let next_idx = idx.min(self.invoices.len() - 1);
            self.selected_invoice_id = Some(self.invoices[next_idx].id);
        }
        self.selected_item_idx = 0;
        self.item_scroll = 0;
        self.clamp_selection();
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Deleted {}", removed.number);
        true
    }

    pub fn set_selected_doc_type(&mut self, doc_type: DocType) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.invoices[idx].doc_type == doc_type {
            return true;
        }
        self.push_undo();
        self.invoices[idx].doc_type = doc_type;
        self.invoices[idx].sync_prefix_to_type();
        let num = self.invoices[idx].number.clone();
        self.dirty = true;
        self.status = format!("Document type: {} ({num})", doc_type.name());
        true
    }

    pub fn cycle_selected_status(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let next = self.invoices[idx].status.next();
        self.set_selected_status(next)
    }

    pub fn set_selected_status(&mut self, status: InvoiceStatus) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].status = status;
        let num = self.invoices[idx].number.clone();
        self.dirty = true;
        self.status = format!("{num} status -> {}", status.name());
        true
    }

    pub fn set_selected_currency(&mut self, currency: Currency) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.invoices[idx].currency == currency {
            return true;
        }
        self.push_undo();
        self.invoices[idx].currency = currency;
        let num = self.invoices[idx].number.clone();
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("{num} currency -> {}", currency.code());
        true
    }

    pub fn set_selected_tax_bps(&mut self, tax_bps: i32) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let clamped = tax_bps.clamp(0, 10_000);
        self.push_undo();
        self.invoices[idx].tax_bps = clamped;
        let tot = self.invoices[idx].totals().grand_total;
        let cur = self.invoices[idx].currency;
        self.dirty = true;
        self.status = format!(
            "VAT/Tax -> {} (Total: {})",
            format_bps(clamped),
            format_money(tot, cur, false)
        );
        true
    }

    pub fn set_selected_discount_bps(&mut self, discount_bps: i32) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let clamped = discount_bps.clamp(0, 10_000);
        self.push_undo();
        self.invoices[idx].discount_bps = clamped;
        let tot = self.invoices[idx].totals().grand_total;
        let cur = self.invoices[idx].currency;
        self.dirty = true;
        self.status = format!(
            "Discount -> {} (Total: {})",
            format_bps(clamped),
            format_money(tot, cur, false)
        );
        true
    }

    pub fn set_client_name(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].client_name = String::from(val);
        self.dirty = true;
        self.status = format!("Client updated: {val}");
        true
    }

    pub fn set_due_date(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].due_date = String::from(val);
        self.dirty = true;
        self.status = format!("Due date updated: {val}");
        true
    }

    pub fn set_terms(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].terms = String::from(val);
        self.dirty = true;
        self.status = format!("Payment terms updated: {val}");
        true
    }

    pub fn set_client_email(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].client_email = String::from(val);
        self.dirty = true;
        self.status = format!("Client email updated: {val}");
        true
    }

    pub fn set_notes(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].notes = String::from(val);
        self.dirty = true;
        self.status = String::from("Invoice notes updated");
        true
    }

    // ------------------------------------------------------------------------
    // Line-Item CRUD & Numeric Adjustments
    // ------------------------------------------------------------------------

    pub fn add_line_item(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        let id = self.next_item_id;
        self.next_item_id += 1;
        let cur = self.invoices[idx].currency;
        let price = match cur {
            Currency::Krw => 250_000,
            Currency::Usd | Currency::Eur => 12_500,
        };
        let n = self.invoices[idx].items.len() + 1;
        self.invoices[idx].items.push(LineItem {
            id,
            description: format!("Deliverable Item #{n}"),
            qty: 1,
            unit_price: price,
        });
        let new_i = self.invoices[idx].items.len() - 1;
        self.selected_item_idx = new_i;
        self.item_scroll = self.invoices[idx]
            .items
            .len()
            .saturating_sub(MAX_VISIBLE_ITEMS);
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Added line item #{n}");
        true
    }

    pub fn duplicate_selected_item(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        self.push_undo();
        let mut copy = self.invoices[idx].items[self.selected_item_idx].clone();
        copy.id = self.next_item_id;
        self.next_item_id += 1;
        let insert_at = self.selected_item_idx + 1;
        self.invoices[idx].items.insert(insert_at, copy);
        self.selected_item_idx = insert_at;
        if insert_at >= self.item_scroll + MAX_VISIBLE_ITEMS {
            self.item_scroll = insert_at + 1 - MAX_VISIBLE_ITEMS;
        }
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Duplicated line item #{}", insert_at + 1);
        true
    }

    pub fn delete_selected_item(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.invoices[idx].items.is_empty() || self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        self.push_undo();
        let removed = self.invoices[idx].items.remove(self.selected_item_idx);
        let len = self.invoices[idx].items.len();
        if len == 0 {
            self.selected_item_idx = 0;
            self.item_scroll = 0;
        } else {
            self.selected_item_idx = self.selected_item_idx.min(len - 1);
            self.item_scroll = self.item_scroll.min(len.saturating_sub(MAX_VISIBLE_ITEMS));
        }
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Deleted line item '{}'", removed.description);
        true
    }

    pub fn adjust_selected_item_qty(&mut self, delta: i32) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        let cur_qty = self.invoices[idx].items[self.selected_item_idx].qty;
        let next_qty = (cur_qty + delta).clamp(1, 9_999);
        if next_qty == cur_qty {
            return true;
        }
        self.push_undo();
        self.invoices[idx].items[self.selected_item_idx].qty = next_qty;
        self.sync_item_buffers();
        let tot = self.invoices[idx].totals().grand_total;
        let cur = self.invoices[idx].currency;
        self.dirty = true;
        self.status = format!(
            "Item qty -> {next_qty} (Total: {})",
            format_money(tot, cur, false)
        );
        true
    }

    pub fn set_selected_item_qty_str(&mut self, text: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        let Some(q) = parse_qty_input(text) else {
            return false;
        };
        self.push_undo();
        self.invoices[idx].items[self.selected_item_idx].qty = q;
        self.sync_item_buffers();
        self.dirty = true;
        self.status = format!("Item qty set to {q}");
        true
    }

    pub fn adjust_selected_item_price(&mut self, steps: i64) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        let cur = self.invoices[idx].currency;
        let delta = steps.saturating_mul(cur.price_step());
        let old = self.invoices[idx].items[self.selected_item_idx].unit_price;
        let next = old.saturating_add(delta).max(0);
        if next == old {
            return true;
        }
        self.push_undo();
        self.invoices[idx].items[self.selected_item_idx].unit_price = next;
        self.sync_item_buffers();
        let tot = self.invoices[idx].totals().grand_total;
        self.dirty = true;
        self.status = format!(
            "Unit price -> {} (Total: {})",
            format_money(next, cur, false),
            format_money(tot, cur, false)
        );
        true
    }

    pub fn set_selected_item_price_str(&mut self, text: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        let cur = self.invoices[idx].currency;
        let Some(minor) = parse_money_input(text, cur) else {
            return false;
        };
        let minor = minor.max(0);
        self.push_undo();
        self.invoices[idx].items[self.selected_item_idx].unit_price = minor;
        self.sync_item_buffers();
        let tot = self.invoices[idx].totals().grand_total;
        self.dirty = true;
        self.status = format!(
            "Unit price -> {} (Total: {})",
            format_money(minor, cur, false),
            format_money(tot, cur, false)
        );
        true
    }

    pub fn set_selected_item_desc(&mut self, text: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.selected_item_idx >= self.invoices[idx].items.len() {
            return false;
        }
        self.push_undo();
        self.invoices[idx].items[self.selected_item_idx].description = String::from(text);
        self.dirty = true;
        self.status = String::from("Line item description updated");
        true
    }

    /// Parse & apply live edited `qty_buf` (during keyboard typing).
    pub fn apply_qty_buf_live(&mut self) {
        if let Some(q) = parse_qty_input(&self.qty_buf) {
            if let Some(idx) = self.selected_index() {
                if self.selected_item_idx < self.invoices[idx].items.len() {
                    self.invoices[idx].items[self.selected_item_idx].qty = q;
                    self.dirty = true;
                }
            }
        }
    }

    /// Parse & apply live edited `price_buf` (during keyboard typing).
    pub fn apply_price_buf_live(&mut self) {
        let Some(idx) = self.selected_index() else {
            return;
        };
        let cur = self.invoices[idx].currency;
        if let Some(minor) = parse_money_input(&self.price_buf, cur) {
            if self.selected_item_idx < self.invoices[idx].items.len() {
                self.invoices[idx].items[self.selected_item_idx].unit_price = minor.max(0);
                self.dirty = true;
            }
        }
    }

    // ------------------------------------------------------------------------
    // Industry Exports & Lossless Persistence (via `studio_io::FsBackend`)
    // ------------------------------------------------------------------------

    pub fn save_json_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = now_ms();
        let data = WorkspaceData {
            seller: self.seller.clone(),
            next_seq: self.next_seq,
            selected_invoice_id: self.selected_invoice_id,
            invoices: self.invoices.clone(),
        };
        let payload = serialize_workspace_json(&data);
        match fs.write_file(DEFAULT_JSON_PATH, payload.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!(
                    "Saved {} invoices -> {DEFAULT_JSON_PATH} ({} B)",
                    self.invoices.len(),
                    payload.len()
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "workspace.save",
                    DEFAULT_JSON_PATH,
                    &format!("{} inv {}B", self.invoices.len(), payload.len()),
                );
                Ok(String::from(DEFAULT_JSON_PATH))
            }
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "workspace.save", DEFAULT_JSON_PATH, &e);
                Err(e)
            }
        }
    }

    pub fn load_json_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let ts = now_ms();
        let raw = match fs.read_file(DEFAULT_JSON_PATH, 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "workspace.load", DEFAULT_JSON_PATH, &e);
                return Err(e);
            }
        };
        let src = match core::str::from_utf8(&raw) {
            Ok(s) => s,
            Err(_) => {
                let err = String::from("Invalid UTF-8 in .inv.json");
                self.sem_log
                    .log_error(ts, 0, "workspace.load", DEFAULT_JSON_PATH, &err);
                return Err(err);
            }
        };
        let data = match parse_workspace_json(src) {
            Ok(d) => d,
            Err(e) => {
                let err = String::from(e);
                self.sem_log
                    .log_error(ts, 0, "workspace.load", DEFAULT_JSON_PATH, &err);
                return Err(err);
            }
        };
        self.push_undo();
        self.seller = data.seller;
        self.invoices = data.invoices;
        self.next_seq = data.next_seq;
        let max_inv_id = self.invoices.iter().map(|i| i.id).max().unwrap_or(0);
        let max_item_id = self
            .invoices
            .iter()
            .flat_map(|i| i.items.iter().map(|it| it.id))
            .max()
            .unwrap_or(0);
        self.next_invoice_id = max_inv_id + 1;
        self.next_item_id = max_item_id + 1;
        self.selected_invoice_id = data
            .selected_invoice_id
            .filter(|id| self.invoices.iter().any(|i| i.id == *id))
            .or_else(|| self.invoices.first().map(|i| i.id));
        self.selected_item_idx = 0;
        self.status_filter = StatusFilter::All;
        self.search_query.clear();
        self.inv_scroll = 0;
        self.item_scroll = 0;
        self.clamp_selection();
        self.sync_item_buffers();
        self.dirty = false;
        self.status = format!(
            "Loaded {} invoices from {DEFAULT_JSON_PATH}",
            self.invoices.len()
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "workspace.load",
            DEFAULT_JSON_PATH,
            &format!("{} inv {}B", self.invoices.len(), raw.len()),
        );
        Ok(())
    }

    pub fn export_pdf_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = now_ms();
        let inv = match self.selected_invoice() {
            Some(i) => i.clone(),
            None => {
                let err = String::from("No active invoice");
                self.sem_log
                    .log_error(ts, 0, "export.pdf", DEFAULT_PDF_PATH, &err);
                return Err(err);
            }
        };
        let bytes = export_invoice_pdf(&self.seller, &inv);
        let named = numbered_pdf_path(&inv.number);
        if let Err(e) = fs.write_file(&named, &bytes) {
            self.sem_log.log_error(ts, 0, "export.pdf", &named, &e);
            return Err(e);
        }
        if let Err(e) = fs.write_file(DEFAULT_PDF_PATH, &bytes) {
            self.sem_log
                .log_error(ts, 0, "export.pdf", DEFAULT_PDF_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported A4 PDF -> {named} ({} B)", bytes.len());
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.pdf",
            &named,
            &format!("{} {}B", inv.number, bytes.len()),
        );
        Ok(named)
    }

    pub fn export_csv_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let ts = now_ms();
        let csv = export_ledger_csv(&self.invoices);
        match fs.write_file(DEFAULT_CSV_PATH, csv.as_bytes()) {
            Ok(()) => {
                self.status = format!(
                    "Exported ledger CSV -> {DEFAULT_CSV_PATH} ({} invoices)",
                    self.invoices.len()
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "export.csv",
                    DEFAULT_CSV_PATH,
                    &format!("{} inv {}B", self.invoices.len(), csv.len()),
                );
                Ok(String::from(DEFAULT_CSV_PATH))
            }
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "export.csv", DEFAULT_CSV_PATH, &e);
                Err(e)
            }
        }
    }

    pub fn export_markdown_to_fs<F: FsBackend>(
        &mut self,
        fs: &mut F,
    ) -> Result<String, String> {
        let ts = now_ms();
        let inv = match self.selected_invoice() {
            Some(i) => i.clone(),
            None => {
                let err = String::from("No active invoice");
                self.sem_log
                    .log_error(ts, 0, "export.md", DEFAULT_MD_PATH, &err);
                return Err(err);
            }
        };
        let md = export_invoice_markdown(&self.seller, &inv);
        match fs.write_file(DEFAULT_MD_PATH, md.as_bytes()) {
            Ok(()) => {
                self.status = format!(
                    "Exported Markdown -> {DEFAULT_MD_PATH} ({} B)",
                    md.len()
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "export.md",
                    DEFAULT_MD_PATH,
                    &format!("{} {}B", inv.number, md.len()),
                );
                Ok(String::from(DEFAULT_MD_PATH))
            }
            Err(e) => {
                self.sem_log
                    .log_error(ts, 0, "export.md", DEFAULT_MD_PATH, &e);
                Err(e)
            }
        }
    }
}
