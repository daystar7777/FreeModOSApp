//! InvoiceCraft — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, strictly
//! non-overlapping in-bounds `Rect`s, reserved `NID_APP_CTL` `id=1`, `Role::ScrollArea`
//! containers with `parent_id`, `Role::Slider` steppers, declarative `COMMANDS` + `schema_json`)
//! and zero-coordinate `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, InvoiceDocument, MAX_VISIBLE_INVOICES, MAX_VISIBLE_ITEMS};
use crate::layout::{self, PAPER_RECT, STATUS_RECT};
use crate::model::{
    format_bps, format_money, Currency, DocType, FocusField, InvoiceStatus, StatusFilter,
    DISCOUNT_PRESETS_BPS, TAX_PRESETS_BPS,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` reserved)
pub const NID_NEW_INV: u32 = 10;
pub const NID_DUP_INV: u32 = 11;
pub const NID_DEL_INV: u32 = 12;
pub const NID_UNDO: u32 = 13;
pub const NID_REDO: u32 = 14;
pub const NID_SAVE_JSON: u32 = 15;
pub const NID_LOAD_JSON: u32 = 16;
pub const NID_EXPORT_PDF: u32 = 17;
pub const NID_EXPORT_CSV: u32 = 18;
pub const NID_EXPORT_MD: u32 = 19;
pub const NID_RELOAD_DEMO: u32 = 20;
pub const NID_SEARCH: u32 = 21;
pub const NID_DOCTYPE_BASE: u32 = 22; // 22..=24 (Invoice, Quote, Receipt)

pub const NID_KPI_PAID: u32 = 26;
pub const NID_KPI_PENDING: u32 = 27;
pub const NID_KPI_OVERDUE: u32 = 28;
pub const NID_FILTER_STATUS_BASE: u32 = 30; // 30..=34 (All, Draft, Sent, Paid, Overdue)
pub const NID_CURRENCY_BASE: u32 = 35; // 35..=37 (USD, EUR, KRW)
pub const NID_CYCLE_STATUS: u32 = 38;
pub const NID_INV_LIST_SCROLL: u32 = 39;

pub const NID_INV_SCROLL_UP: u32 = 40;
pub const NID_INV_SCROLL_DN: u32 = 41;
pub const NID_INV_SLOT_BASE: u32 = 42; // 42..=47 (up to 6 visible invoices, parent_id = NID_INV_LIST_SCROLL)

pub const NID_EDIT_CLIENT: u32 = 50;
pub const NID_EDIT_DUE: u32 = 51;
pub const NID_EDIT_TERMS: u32 = 52;
pub const NID_EDIT_EMAIL: u32 = 53;
pub const NID_EDIT_NOTES: u32 = 54;

pub const NID_ADD_ITEM: u32 = 55;
pub const NID_DUP_ITEM: u32 = 56;
pub const NID_DEL_ITEM: u32 = 57;
pub const NID_ITEM_SCROLL_UP: u32 = 58;
pub const NID_ITEM_SCROLL_DN: u32 = 59;
pub const NID_ITEM_SLOT_BASE: u32 = 60; // 60..=63 (up to 4 visible items, parent_id = NID_ITEM_LIST_SCROLL)

pub const NID_ITEM_DESC: u32 = 64;
pub const NID_ITEM_QTY_DEC: u32 = 65;
pub const NID_ITEM_QTY_VAL: u32 = 66;
pub const NID_ITEM_QTY_INC: u32 = 67;
pub const NID_ITEM_PRICE_DEC: u32 = 68;
pub const NID_ITEM_PRICE_VAL: u32 = 69;
pub const NID_ITEM_PRICE_INC: u32 = 70;

pub const NID_TAX_BASE: u32 = 71; // 71..=73 (0%, 10%, 20%)
pub const NID_DISC_BASE: u32 = 74; // 74..=76 (0%, 5%, 10%)
pub const NID_TOTAL_READOUT: u32 = 77;
pub const NID_ITEM_LIST_SCROLL: u32 = 78;

pub const NID_A4_PREVIEW: u32 = 80;
pub const NID_STATUS: u32 = 81;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "invoice.new",
        args: "[invoice|quote|receipt]",
        summary: "Create a new invoice, quote, or receipt",
    },
    CommandSpec {
        verb: "invoice.dup",
        args: "",
        summary: "Duplicate selected invoice",
    },
    CommandSpec {
        verb: "invoice.delete",
        args: "",
        summary: "Delete selected invoice",
    },
    CommandSpec {
        verb: "invoice.select",
        args: "<idx|number|next|prev>",
        summary: "Select invoice by index, number, or step",
    },
    CommandSpec {
        verb: "invoice.type",
        args: "<invoice|quote|receipt>",
        summary: "Switch document type and number prefix",
    },
    CommandSpec {
        verb: "invoice.status",
        args: "<draft|sent|paid|overdue|next>",
        summary: "Set or cycle payment status",
    },
    CommandSpec {
        verb: "invoice.currency",
        args: "<usd|eur|krw>",
        summary: "Set billing currency",
    },
    CommandSpec {
        verb: "invoice.tax",
        args: "<pct%|bps>",
        summary: "Set VAT/tax rate (e.g. 10%, 2000)",
    },
    CommandSpec {
        verb: "invoice.discount",
        args: "<pct%|bps>",
        summary: "Set discount rate (e.g. 5%, 500)",
    },
    CommandSpec {
        verb: "client.set",
        args: "[name=<N>] [email=<E>] [due=<D>] [terms=<T>] [notes=<S>]",
        summary: "Update invoice client and header fields",
    },
    CommandSpec {
        verb: "item.add",
        args: "[desc=<D>] [qty=<Q>] [price=<P>]",
        summary: "Add line item to active invoice",
    },
    CommandSpec {
        verb: "item.dup",
        args: "",
        summary: "Duplicate selected line item",
    },
    CommandSpec {
        verb: "item.delete",
        args: "",
        summary: "Delete selected line item",
    },
    CommandSpec {
        verb: "item.select",
        args: "<idx|next|prev>",
        summary: "Select line item by index",
    },
    CommandSpec {
        verb: "item.set",
        args: "[desc=<D>] [qty=<Q>] [price=<P>]",
        summary: "Update selected line item fields",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|draft|sent|paid|overdue>",
        summary: "Filter invoices by payment status",
    },
    CommandSpec {
        verb: "search",
        args: "<query|clear>",
        summary: "Filter invoices by number or client",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last workspace edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save workspace to .inv.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load workspace from .inv.json",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export A4 PDF 1.4 invoice",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export accounting ledger CSV",
    },
    CommandSpec {
        verb: "export.md",
        args: "",
        summary: "Export Markdown invoice",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload 5-invoice showcase",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Show Semantic v3 schema info",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh invoice and KPI summary",
    },
];

/// Merge entries emitted into a temporary logger back into the main document logger.
#[allow(dead_code)]
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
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
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for InvoiceCraft.
pub fn schema_json(doc: &InvoiceDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("invoicecraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= 96` nodes, strictly disjoint in-bounds `Rect`s) Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &InvoiceDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let kpis = doc.kpis();
    let sel = doc.selected_invoice();
    let has_sel = sel.is_some();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let ctl_summary = match sel {
        Some(inv) => format!(
            "{} | {} | {} | {} docs",
            inv.number,
            inv.status.name(),
            format_money(inv.totals().grand_total, inv.currency, false),
            doc.invoices.len()
        ),
        None => format!("Empty | {} docs", doc.invoices.len()),
    };
    tree.app_control(layout::app_control_rect(), "InvoiceCraft Control", &ctl_summary);

    // 1. Top Toolbar (15 interactive controls)
    tree.button(NID_NEW_INV, layout::new_inv_rect(), "New Invoice (Ctrl+N)", true, false);
    tree.button(NID_DUP_INV, layout::dup_inv_rect(), "Duplicate Invoice", has_sel, false);
    tree.button(NID_DEL_INV, layout::del_inv_rect(), "Delete Invoice", has_sel, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SAVE_JSON, layout::save_json_rect(), "Save (.inv.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_json_rect(), "Load (.inv.json)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 PDF", has_sel, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Ledger CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown", has_sel, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Showcase", true, false);
    tree.textbox(
        NID_SEARCH,
        layout::search_rect(),
        "Search Invoices",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    for (i, &dt) in DocType::ALL.iter().enumerate() {
        let active = sel.map(|inv| inv.doc_type == dt).unwrap_or(false);
        tree.button(
            NID_DOCTYPE_BASE + i as u32,
            layout::doctype_rect(i),
            &format!("Type: {}", dt.name()),
            has_sel,
            active,
        );
    }

    // 2. KPI Bar & Status/Currency Strip (3 readouts + 9 interactive)
    let eq_tag = if kpis.mixed_currencies { " eq." } else { "" };
    tree.label_val(
        NID_KPI_PAID,
        layout::kpi_paid_rect(),
        "Total Paid",
        &format!(
            "{}{} ({} paid)",
            format_money(kpis.paid_total, kpis.currency, false),
            eq_tag,
            kpis.paid_count
        ),
    );
    tree.label_val(
        NID_KPI_PENDING,
        layout::kpi_pending_rect(),
        "Pending",
        &format!(
            "{}{} ({} sent, {} draft)",
            format_money(kpis.pending_total, kpis.currency, false),
            eq_tag,
            kpis.sent_count,
            kpis.draft_count
        ),
    );
    tree.label_val(
        NID_KPI_OVERDUE,
        layout::kpi_overdue_rect(),
        "Overdue",
        &format!(
            "{}{} ({} overdue)",
            format_money(kpis.overdue_total, kpis.currency, false),
            eq_tag,
            kpis.overdue_count
        ),
    );

    for (i, &sf) in StatusFilter::ALL_MODES.iter().enumerate() {
        tree.button(
            NID_FILTER_STATUS_BASE + i as u32,
            layout::filter_status_rect(i),
            &format!("Filter: {}", sf.label()),
            true,
            doc.status_filter == sf,
        );
    }

    for (i, &cur) in Currency::ALL.iter().enumerate() {
        let active = sel.map(|inv| inv.currency == cur).unwrap_or(false);
        tree.button(
            NID_CURRENCY_BASE + i as u32,
            layout::currency_rect(i),
            &format!("Currency: {}", cur.code()),
            has_sel,
            active,
        );
    }

    let st_lbl = sel
        .map(|inv| format!("Status: {} -> {}", inv.status.name(), inv.status.next().name()))
        .unwrap_or_else(|| String::from("Cycle Status"));
    tree.button(NID_CYCLE_STATUS, layout::cycle_status_rect(), &st_lbl, has_sel, false);

    // 3. Left Invoice List Rail (ScrollArea parent + 2 scroll btns + up to 6 child list items)
    let all_filtered = doc.filtered_invoice_ids();
    let vis_invs = doc.visible_invoice_ids();
    let inv_scroll_val = format!(
        "{}-{}/{}",
        if all_filtered.is_empty() { 0 } else { doc.inv_scroll + 1 },
        (doc.inv_scroll + vis_invs.len()).min(all_filtered.len()),
        all_filtered.len()
    );
    tree.scrollarea(
        NID_INV_LIST_SCROLL,
        layout::inv_list_header_rect(),
        "Invoices List",
        &inv_scroll_val,
    );
    tree.button(
        NID_INV_SCROLL_UP,
        layout::inv_scroll_up_rect(),
        "Invoices Up",
        doc.inv_scroll > 0,
        false,
    );
    tree.button(
        NID_INV_SCROLL_DN,
        layout::inv_scroll_dn_rect(),
        "Invoices Down",
        doc.inv_scroll + MAX_VISIBLE_INVOICES < all_filtered.len(),
        false,
    );

    for (slot, &inv_id) in vis_invs.iter().take(MAX_VISIBLE_INVOICES).enumerate() {
        if let Some(inv) = doc.invoice_by_id(inv_id) {
            let lbl = format!("{} - {}", inv.number, inv.client_name);
            let val = format!(
                "{} | {} | {}",
                inv.status.name(),
                format_money(inv.totals().grand_total, inv.currency, false),
                inv.due_date
            );
            tree.list_item_in(
                NID_INV_SLOT_BASE + slot as u32,
                NID_INV_LIST_SCROLL,
                layout::inv_slot_rect(slot),
                &lbl,
                &val,
                doc.selected_invoice_id == Some(inv.id),
            );
        }
    }

    // 4. Center Invoice & Line-Item Editor
    let client_val = sel.map(|i| i.client_name.as_str()).unwrap_or("");
    let due_val = sel.map(|i| i.due_date.as_str()).unwrap_or("");
    let terms_val = sel.map(|i| i.terms.as_str()).unwrap_or("");
    let email_val = sel.map(|i| i.client_email.as_str()).unwrap_or("");
    let notes_val = sel.map(|i| i.notes.as_str()).unwrap_or("");

    tree.textbox(
        NID_EDIT_CLIENT,
        layout::edit_client_rect(),
        "Client Name",
        client_val,
        doc.focus == FocusField::ClientName,
    );
    tree.textbox(
        NID_EDIT_DUE,
        layout::edit_due_rect(),
        "Due Date",
        due_val,
        doc.focus == FocusField::DueDate,
    );
    tree.textbox(
        NID_EDIT_TERMS,
        layout::edit_terms_rect(),
        "Payment Terms",
        terms_val,
        doc.focus == FocusField::Terms,
    );
    tree.textbox(
        NID_EDIT_EMAIL,
        layout::edit_email_rect(),
        "Client Email",
        email_val,
        doc.focus == FocusField::ClientEmail,
    );
    tree.textbox(
        NID_EDIT_NOTES,
        layout::edit_notes_rect(),
        "Invoice Notes",
        notes_val,
        doc.focus == FocusField::Notes,
    );

    let item_count = sel.map(|i| i.items.len()).unwrap_or(0);
    let has_item = doc.selected_item().is_some();

    let item_scroll_val = format!(
        "{}-{}/{}",
        if item_count == 0 { 0 } else { doc.item_scroll + 1 },
        (doc.item_scroll + MAX_VISIBLE_ITEMS).min(item_count),
        item_count
    );
    tree.scrollarea(
        NID_ITEM_LIST_SCROLL,
        layout::item_list_header_rect(),
        "Line Items List",
        &item_scroll_val,
    );
    tree.button(NID_ADD_ITEM, layout::add_item_rect(), "Add Item", has_sel, false);
    tree.button(NID_DUP_ITEM, layout::dup_item_rect(), "Dup Item", has_item, false);
    tree.button(NID_DEL_ITEM, layout::del_item_rect(), "Del Item", has_item, false);
    tree.button(
        NID_ITEM_SCROLL_UP,
        layout::item_scroll_up_rect(),
        "Items Up",
        doc.item_scroll > 0,
        false,
    );
    tree.button(
        NID_ITEM_SCROLL_DN,
        layout::item_scroll_dn_rect(),
        "Items Down",
        doc.item_scroll + MAX_VISIBLE_ITEMS < item_count,
        false,
    );

    if let Some(inv) = sel {
        for (slot, (abs_i, item)) in inv
            .items
            .iter()
            .enumerate()
            .skip(doc.item_scroll)
            .take(MAX_VISIBLE_ITEMS)
            .enumerate()
        {
            let lbl = format!("Item {}: {}", abs_i + 1, item.description);
            let val = format!(
                "{} x {} = {}",
                item.qty,
                format_money(item.unit_price, inv.currency, false),
                format_money(item.line_total(), inv.currency, false)
            );
            tree.list_item_in(
                NID_ITEM_SLOT_BASE + slot as u32,
                NID_ITEM_LIST_SCROLL,
                layout::item_slot_rect(slot),
                &lbl,
                &val,
                doc.selected_item_idx == abs_i,
            );
        }
    }

    let item_desc_val = doc.selected_item().map(|it| it.description.as_str()).unwrap_or("");
    tree.textbox(
        NID_ITEM_DESC,
        layout::item_desc_rect(),
        "Item Description",
        item_desc_val,
        doc.focus == FocusField::ItemDesc,
    );
    tree.button(NID_ITEM_QTY_DEC, layout::item_qty_dec_rect(), "Dec Qty", has_item, false);
    tree.slider(
        NID_ITEM_QTY_VAL,
        layout::item_qty_val_rect(),
        "Item Quantity",
        &doc.qty_buf,
        has_item,
        doc.focus == FocusField::ItemQty,
    );
    tree.button(NID_ITEM_QTY_INC, layout::item_qty_inc_rect(), "Inc Qty", has_item, false);
    tree.button(NID_ITEM_PRICE_DEC, layout::item_price_dec_rect(), "Dec Price", has_item, false);
    tree.slider(
        NID_ITEM_PRICE_VAL,
        layout::item_price_val_rect(),
        "Item Unit Price",
        &doc.price_buf,
        has_item,
        doc.focus == FocusField::ItemPrice,
    );
    tree.button(NID_ITEM_PRICE_INC, layout::item_price_inc_rect(), "Inc Price", has_item, false);

    for (i, &bps) in TAX_PRESETS_BPS.iter().enumerate() {
        let active = sel.map(|inv| inv.tax_bps == bps).unwrap_or(false);
        tree.button(
            NID_TAX_BASE + i as u32,
            layout::tax_preset_rect(i),
            &format!("Tax {}", format_bps(bps)),
            has_sel,
            active,
        );
    }
    for (i, &bps) in DISCOUNT_PRESETS_BPS.iter().enumerate() {
        let active = sel.map(|inv| inv.discount_bps == bps).unwrap_or(false);
        tree.button(
            NID_DISC_BASE + i as u32,
            layout::disc_preset_rect(i),
            &format!("Discount {}", format_bps(bps)),
            has_sel,
            active,
        );
    }

    let total_val = match sel {
        Some(inv) => {
            let t = inv.totals();
            format!(
                "Sub {} | Disc -{} | Tax {} | Total {}",
                format_money(t.subtotal, inv.currency, false),
                format_money(t.discount_amount, inv.currency, false),
                format_money(t.tax_amount, inv.currency, false),
                format_money(t.grand_total, inv.currency, false)
            )
        }
        None => String::from("No active invoice"),
    };
    tree.label_val(NID_TOTAL_READOUT, layout::total_readout_rect(), "Grand Total", &total_val);

    // 5. Right A4 Live Preview Document (`Role::Document`, `CAP_SET_VALUE | CAP_SCROLL`) & Status Bar
    let (prev_lbl, prev_val) = match sel {
        Some(inv) => {
            let t = inv.totals();
            (
                format!("A4 Preview: {} {}", inv.doc_type.upper(), inv.number),
                format!(
                    "{} | {} | {} items | {}",
                    inv.client_name,
                    inv.status.upper(),
                    inv.items.len(),
                    format_money(t.grand_total, inv.currency, false)
                ),
            )
        }
        None => (String::from("A4 Preview"), String::from("Empty workspace")),
    };
    tree.document(NID_A4_PREVIEW, PAPER_RECT, &prev_lbl, &prev_val, false);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_rate_bps(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(pct_s) = s.strip_suffix('%') {
        let pct_s = pct_s.trim();
        if let Some((w, f)) = pct_s.split_once('.') {
            let whole = w.parse::<i32>().ok()?;
            let frac_bps = match f.len() {
                0 => 0,
                1 => f.parse::<i32>().ok()? * 10,
                2 => f.parse::<i32>().ok()?,
                _ => f[..2].parse::<i32>().ok()?,
            };
            return Some((whole * 100 + frac_bps).clamp(0, 10_000));
        }
        let whole = pct_s.parse::<i32>().ok()?;
        return Some((whole * 100).clamp(0, 10_000));
    }
    let n = s.parse::<i32>().ok()?;
    if n <= 100 {
        // Convenience: small integer `0..=100` treated as percent if <= 100 unless 0; wait:
        // 0 -> 0 bps, 10 -> 1000 bps (10%), 1000 -> 1000 bps (10%).
        Some((n * 100).clamp(0, 10_000))
    } else {
        Some(n.clamp(0, 10_000))
    }
}

fn parse_doctype_strict(s: &str) -> Option<DocType> {
    let a = s.trim();
    if verb_eq(a, "invoice") || verb_eq(a, "inv") {
        Some(DocType::Invoice)
    } else if verb_eq(a, "quote") || verb_eq(a, "qte") {
        Some(DocType::Quote)
    } else if verb_eq(a, "receipt") || verb_eq(a, "rcp") {
        Some(DocType::Receipt)
    } else {
        None
    }
}

fn parse_status_strict(s: &str) -> Option<InvoiceStatus> {
    let a = s.trim();
    if verb_eq(a, "draft") {
        Some(InvoiceStatus::Draft)
    } else if verb_eq(a, "sent") {
        Some(InvoiceStatus::Sent)
    } else if verb_eq(a, "paid") {
        Some(InvoiceStatus::Paid)
    } else if verb_eq(a, "overdue") {
        Some(InvoiceStatus::Overdue)
    } else {
        None
    }
}

fn parse_filter_strict(s: &str) -> Option<StatusFilter> {
    let a = s.trim();
    if verb_eq(a, "all") {
        Some(StatusFilter::All)
    } else if verb_eq(a, "draft") {
        Some(StatusFilter::Draft)
    } else if verb_eq(a, "sent") {
        Some(StatusFilter::Sent)
    } else if verb_eq(a, "paid") {
        Some(StatusFilter::Paid)
    } else if verb_eq(a, "overdue") {
        Some(StatusFilter::Overdue)
    } else {
        None
    }
}

fn parse_currency_strict(s: &str) -> Option<Currency> {
    let a = s.trim();
    if verb_eq(a, "usd") || a == "$" {
        Some(Currency::Usd)
    } else if verb_eq(a, "eur") || a == "\u{20AC}" {
        Some(Currency::Eur)
    } else if verb_eq(a, "krw") || a == "\u{20A9}" {
        Some(Currency::Krw)
    } else {
        None
    }
}

fn handle_inv_scroll(doc: &mut InvoiceDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = doc
        .filtered_invoice_ids()
        .len()
        .saturating_sub(MAX_VISIBLE_INVOICES);
    if verb_eq(s, "up") {
        doc.scroll_invoices(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_invoices(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_invoices(-(MAX_VISIBLE_INVOICES as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_invoices(MAX_VISIBLE_INVOICES as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.inv_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.inv_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, doc.inv_scroll as i32, 1, 0, max_s as i32) {
        doc.inv_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Invoices scroll {}/{}", doc.inv_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_item_scroll(doc: &mut InvoiceDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let len = doc.selected_invoice().map(|i| i.items.len()).unwrap_or(0);
    let max_s = len.saturating_sub(MAX_VISIBLE_ITEMS);
    if verb_eq(s, "up") {
        doc.scroll_items(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_items(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_items(-(MAX_VISIBLE_ITEMS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_items(MAX_VISIBLE_ITEMS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.item_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.item_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, doc.item_scroll as i32, 1, 0, max_s as i32) {
        doc.item_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Items scroll {}/{}", doc.item_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_qty_adjust(doc: &mut InvoiceDocument, raw: &str) -> SemanticOutcome {
    let Some(cur) = doc.selected_item().map(|i| i.qty) else {
        return SemanticOutcome::Unsupported;
    };
    let Some(next) = parse_adjust_delta(raw, cur, 1, 1, 9_999) else {
        return SemanticOutcome::Unsupported;
    };
    if doc.set_selected_item_qty_str(&format!("{next}")) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn handle_price_adjust(doc: &mut InvoiceDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || doc.selected_item().is_none() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "inc") {
        return if doc.adjust_selected_item_price(1) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(s, "dec") {
        return if doc.adjust_selected_item_price(-1) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if let Some(rest) = s.strip_prefix('+') {
        if let Ok(steps) = rest.trim().parse::<i64>() {
            return if doc.adjust_selected_item_price(steps) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
    }
    if let Some(rest) = s.strip_prefix('-') {
        if let Ok(steps) = rest.trim().parse::<i64>() {
            return if doc.adjust_selected_item_price(-steps) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
    }
    let val = s.strip_prefix('=').unwrap_or(s).trim();
    if doc.set_selected_item_price_str(val) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Execute a Semantic Control v3 command string against `InvoiceDocument` and `FsBackend`.
pub fn execute_command<F: FsBackend>(
    doc: &mut InvoiceDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "invoice.new") {
        let dt = if args.trim().is_empty() {
            DocType::Invoice
        } else {
            match parse_doctype_strict(args) {
                Some(d) => d,
                None => return SemanticOutcome::Unsupported,
            }
        };
        let id = doc.new_invoice(dt);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "invoice.new",
            dt.name(),
            &format!("id={id}"),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "invoice.dup") {
        if let Some(id) = doc.duplicate_selected_invoice() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.dup", "invoice", &format!("id={id}"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.delete") {
        if doc.delete_selected_invoice() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.delete", "invoice", "deleted");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.select") {
        let a = args.trim();
        let ids = doc.filtered_invoice_ids();
        if a.is_empty() || ids.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let target_id = if verb_eq(a, "next") {
            let pos = doc
                .selected_invoice_id
                .and_then(|cid| ids.iter().position(|&x| x == cid))
                .unwrap_or(0);
            ids[(pos + 1).min(ids.len() - 1)]
        } else if verb_eq(a, "prev") {
            let pos = doc
                .selected_invoice_id
                .and_then(|cid| ids.iter().position(|&x| x == cid))
                .unwrap_or(0);
            ids[pos.saturating_sub(1)]
        } else if let Ok(idx) = a.parse::<usize>() {
            match ids.get(idx) {
                Some(&id) => id,
                None => return SemanticOutcome::Unsupported,
            }
        } else if let Some(inv) = doc
            .invoices
            .iter()
            .find(|i| i.number.eq_ignore_ascii_case(a))
        {
            inv.id
        } else {
            return SemanticOutcome::Unsupported;
        };
        if doc.select_invoice(target_id) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.select", "invoice", a);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.type") {
        let Some(dt) = parse_doctype_strict(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_selected_doc_type(dt) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.type", "invoice", dt.name());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.status") {
        let a = args.trim();
        let ok = if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_selected_status()
        } else if let Some(st) = parse_status_strict(a) {
            doc.set_selected_status(st)
        } else {
            return SemanticOutcome::Unsupported;
        };
        if ok {
            let st_name = doc
                .selected_invoice()
                .map(|i| i.status.name())
                .unwrap_or("none");
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.status", "invoice", st_name);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.currency") {
        let Some(cur) = parse_currency_strict(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_selected_currency(cur) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "invoice.currency", "invoice", cur.code());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.tax") {
        let Some(bps) = parse_rate_bps(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_selected_tax_bps(bps) {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "invoice.tax",
                "invoice",
                &format_bps(bps),
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "invoice.discount") {
        let Some(bps) = parse_rate_bps(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_selected_discount_bps(bps) {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "invoice.discount",
                "invoice",
                &format_bps(bps),
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "client.set") {
        let name = parse_kv_arg(args, "name");
        let email = parse_kv_arg(args, "email");
        let due = parse_kv_arg(args, "due");
        let terms = parse_kv_arg(args, "terms");
        let notes = parse_kv_arg(args, "notes");
        if name.is_none()
            && email.is_none()
            && due.is_none()
            && terms.is_none()
            && notes.is_none()
        {
            return SemanticOutcome::Unsupported;
        }
        if doc.selected_invoice().is_none() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(v) = name {
            doc.set_client_name(v);
        }
        if let Some(v) = email {
            doc.set_client_email(v);
        }
        if let Some(v) = due {
            doc.set_due_date(v);
        }
        if let Some(v) = terms {
            doc.set_terms(v);
        }
        if let Some(v) = notes {
            doc.set_notes(v);
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "client.set", "invoice", "updated");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "item.add") {
        if !doc.add_line_item() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(d) = parse_kv_arg(args, "desc") {
            doc.set_selected_item_desc(d);
        }
        if let Some(q) = parse_kv_arg(args, "qty") {
            if !doc.set_selected_item_qty_str(q) {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(p) = parse_kv_arg(args, "price") {
            if !doc.set_selected_item_price_str(p) {
                return SemanticOutcome::Unsupported;
            }
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "item.add", "line_item", "added");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "item.dup") {
        if doc.duplicate_selected_item() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "item.dup", "line_item", "duplicated");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "item.delete") {
        if doc.delete_selected_item() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "item.delete", "line_item", "deleted");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "item.select") {
        let a = args.trim();
        let len = doc.selected_invoice().map(|i| i.items.len()).unwrap_or(0);
        if a.is_empty() || len == 0 {
            return SemanticOutcome::Unsupported;
        }
        let target = if verb_eq(a, "next") {
            (doc.selected_item_idx + 1).min(len - 1)
        } else if verb_eq(a, "prev") {
            doc.selected_item_idx.saturating_sub(1)
        } else if let Ok(idx) = a.parse::<usize>() {
            if idx < len {
                idx
            } else {
                return SemanticOutcome::Unsupported;
            }
        } else {
            return SemanticOutcome::Unsupported;
        };
        if doc.select_item(target) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "item.select", "line_item", a);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "item.set") {
        let desc = parse_kv_arg(args, "desc");
        let qty = parse_kv_arg(args, "qty");
        let price = parse_kv_arg(args, "price");
        if desc.is_none() && qty.is_none() && price.is_none() {
            return SemanticOutcome::Unsupported;
        }
        if doc.selected_item().is_none() {
            return SemanticOutcome::Unsupported;
        }
        if let Some(d) = desc {
            doc.set_selected_item_desc(d);
        }
        if let Some(q) = qty {
            if !doc.set_selected_item_qty_str(q) {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(p) = price {
            if !doc.set_selected_item_price_str(p) {
                return SemanticOutcome::Unsupported;
            }
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "item.set", "line_item", "updated");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let Some(sf) = parse_filter_strict(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_status_filter(sf);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "filter", "status", sf.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "search") {
        let a = args.trim();
        let q = parse_kv_arg(a, "q").unwrap_or(a);
        if q.is_empty() || verb_eq(q, "clear") {
            doc.set_search_query("");
        } else {
            doc.set_search_query(q);
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "search", "invoices", q);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        if doc.undo() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "undo", "workspace", &doc.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "redo") {
        if doc.redo() {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "redo", "workspace", &doc.status.clone());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "save") {
        if let Err(e) = doc.save_json_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "save", "workspace", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        if let Err(e) = doc.load_json_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "load", "workspace", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.pdf") || verb_eq(verb, "export_pdf") {
        if let Err(e) = doc.export_pdf_to_fs(fs) {
            doc.status = format!("PDF export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.pdf", "invoice", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.csv") || verb_eq(verb, "export_csv") {
        if let Err(e) = doc.export_csv_to_fs(fs) {
            doc.status = format!("CSV export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.csv", "ledger", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.md") || verb_eq(verb, "export_md") {
        if let Err(e) = doc.export_markdown_to_fs(fs) {
            doc.status = format!("Markdown export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.md", "invoice", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.reload_showcase();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "demo", "workspace", "showcase");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: invoice.* client.set item.* filter search undo redo save load export.{pdf,csv,md} demo",
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "help", "invoicecraft", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "invoicecraft",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let kpis = doc.kpis();
        let cur_inv = doc
            .selected_invoice()
            .map(|i| {
                format!(
                    "{} {} ({})",
                    i.number,
                    i.status.name(),
                    format_money(i.totals().grand_total, i.currency, false)
                )
            })
            .unwrap_or_else(|| String::from("none"));
        doc.status = format!(
            "{} | {} docs | Paid {} | Overdue {}",
            cur_inv,
            kpis.total_count,
            format_money(kpis.paid_total, kpis.currency, false),
            format_money(kpis.overdue_total, kpis.currency, false),
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "invoicecraft", &cur_inv);
        return SemanticOutcome::Ok;
    }

    doc.sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Execute a zero-coordinate `OP_SEMANTIC_ACT` against `InvoiceDocument`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut InvoiceDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_NEW_INV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.new_invoice(DocType::Invoice);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DUP_INV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.duplicate_selected_invoice().is_some() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_INV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.delete_selected_invoice() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.undo() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.redo() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_JSON => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.save_json_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_JSON => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.load_json_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PDF => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_CSV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.export_csv_to_fs(fs) {
                    doc.status = format!("CSV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MD => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if let Err(e) = doc.export_markdown_to_fs(fs) {
                    doc.status = format!("Markdown export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RELOAD_DEMO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.reload_showcase();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Search;
                doc.set_search_query(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_DOCTYPE_BASE..NID_DOCTYPE_BASE + DocType::ALL.len() as u32).contains(&id) => {
            let idx = (id - NID_DOCTYPE_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    if doc.set_selected_doc_type(DocType::from_index(idx)) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_FILTER_STATUS_BASE
            ..NID_FILTER_STATUS_BASE + StatusFilter::ALL_MODES.len() as u32)
            .contains(&id) =>
        {
            let idx = (id - NID_FILTER_STATUS_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    doc.set_status_filter(StatusFilter::ALL_MODES[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_CURRENCY_BASE..NID_CURRENCY_BASE + Currency::ALL.len() as u32).contains(&id) => {
            let idx = (id - NID_CURRENCY_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    if doc.set_selected_currency(Currency::from_index(idx)) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CYCLE_STATUS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                if doc.cycle_selected_status() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INV_LIST_SCROLL => match action {
            SemanticAction::Scroll(arg) => handle_inv_scroll(doc, arg),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INV_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_invoices(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_inv_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_INV_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_invoices(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_inv_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_INV_SLOT_BASE..NID_INV_SLOT_BASE + MAX_VISIBLE_INVOICES as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_inv_scroll(doc, arg);
            }
            let slot = (id - NID_INV_SLOT_BASE) as usize;
            let vis = doc.visible_invoice_ids();
            let Some(&inv_id) = vis.get(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.focus = FocusField::None;
                    doc.select_invoice(inv_id);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_EDIT_CLIENT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ClientName;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ClientName;
                if doc.set_client_name(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EDIT_DUE => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::DueDate;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::DueDate;
                if doc.set_due_date(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EDIT_TERMS => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Terms;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Terms;
                if doc.set_terms(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EDIT_EMAIL => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ClientEmail;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ClientEmail;
                if doc.set_client_email(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EDIT_NOTES => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Notes;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::Notes;
                if doc.set_notes(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_LIST_SCROLL => match action {
            SemanticAction::Scroll(arg) => handle_item_scroll(doc, arg),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_ITEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.add_line_item() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DUP_ITEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.duplicate_selected_item() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_ITEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.delete_selected_item() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_items(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_item_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_items(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_item_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ITEM_SLOT_BASE..NID_ITEM_SLOT_BASE + MAX_VISIBLE_ITEMS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_item_scroll(doc, arg);
            }
            let slot = (id - NID_ITEM_SLOT_BASE) as usize;
            let abs_idx = doc.item_scroll + slot;
            if doc.selected_invoice().map(|i| abs_idx >= i.items.len()).unwrap_or(true) {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.focus = FocusField::None;
                    doc.select_item(abs_idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_ITEM_DESC => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ItemDesc;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ItemDesc;
                if doc.set_selected_item_desc(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_QTY_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.adjust_selected_item_qty(-1) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_qty_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_QTY_VAL => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ItemQty;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ItemQty;
                if doc.set_selected_item_qty_str(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_qty_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_QTY_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.adjust_selected_item_qty(1) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_qty_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_PRICE_DEC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.adjust_selected_item_price(-1) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_price_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_PRICE_VAL => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ItemPrice;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ItemPrice;
                if doc.set_selected_item_price_str(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_price_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_PRICE_INC => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if doc.adjust_selected_item_price(1) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => handle_price_adjust(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TAX_BASE..NID_TAX_BASE + TAX_PRESETS_BPS.len() as u32).contains(&id) => {
            let idx = (id - NID_TAX_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    if doc.set_selected_tax_bps(TAX_PRESETS_BPS[idx]) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_DISC_BASE..NID_DISC_BASE + DISCOUNT_PRESETS_BPS.len() as u32).contains(&id) => {
            let idx = (id - NID_DISC_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    if doc.set_selected_discount_bps(DISCOUNT_PRESETS_BPS[idx]) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_A4_PREVIEW => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if verb_eq(s, "up") || verb_eq(s, "prev") {
                    execute_command(doc, fs, "invoice.select prev")
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    execute_command(doc, fs, "invoice.select next")
                } else {
                    handle_item_scroll(doc, s)
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_KPI_PAID | NID_KPI_PENDING | NID_KPI_OVERDUE | NID_TOTAL_READOUT | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
