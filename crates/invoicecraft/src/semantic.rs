//! InvoiceCraft — OS-Native Semantic UI tree builder (`<= 96` nodes, 55–62 labeled
//! interactive controls with strictly non-overlapping in-bounds `Rect`s) and zero-coordinate
//! `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{InvoiceDocument, MAX_VISIBLE_INVOICES, MAX_VISIBLE_ITEMS};
use crate::layout::{self, PAPER_RECT, STATUS_RECT};
use crate::model::{
    format_bps, format_money, Currency, DocType, FocusField, StatusFilter, DISCOUNT_PRESETS_BPS,
    TAX_PRESETS_BPS,
};

// Stable unique non-zero semantic node IDs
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

pub const NID_INV_SCROLL_UP: u32 = 40;
pub const NID_INV_SCROLL_DN: u32 = 41;
pub const NID_INV_SLOT_BASE: u32 = 42; // 42..=47 (up to 6 visible invoices)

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
pub const NID_ITEM_SLOT_BASE: u32 = 60; // 60..=63 (up to 4 visible line items)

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

pub const NID_A4_PREVIEW: u32 = 80;
pub const NID_STATUS: u32 = 81;

/// Build the bounded (`<= 96` nodes, strictly disjoint in-bounds `Rect`s) semantic tree.
pub fn build_semantic_tree(doc: &InvoiceDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let kpis = doc.kpis();
    let sel = doc.selected_invoice();
    let has_sel = sel.is_some();

    // 1. Top Toolbar (15 interactive controls)
    tree.button(NID_NEW_INV, layout::new_inv_rect(), "New Invoice (Ctrl+N)", true, false);
    tree.button(NID_DUP_INV, layout::dup_inv_rect(), "Duplicate Invoice", has_sel, false);
    tree.button(NID_DEL_INV, layout::del_inv_rect(), "Delete Invoice", has_sel, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SAVE_JSON, layout::save_json_rect(), "Save Workspace (.inv.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_json_rect(), "Load Workspace (.inv.json)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 PDF Invoice (.pdf)", has_sel, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Accounting Ledger (.csv)", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown Invoice (.md)", has_sel, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Showcase Invoices", true, false);
    tree.textbox(
        NID_SEARCH,
        layout::search_rect(),
        "Search Invoices or Clients",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    for (i, &dt) in DocType::ALL.iter().enumerate() {
        let active = sel.map(|inv| inv.doc_type == dt).unwrap_or(false);
        tree.button(
            NID_DOCTYPE_BASE + i as u32,
            layout::doctype_rect(i),
            &format!("Document Type: {}", dt.name()),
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
            &format!("Filter Status: {}", sf.label()),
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
        .map(|inv| format!("Cycle Status: {} -> {}", inv.status.name(), inv.status.next().name()))
        .unwrap_or_else(|| String::from("Cycle Payment Status"));
    tree.button(NID_CYCLE_STATUS, layout::cycle_status_rect(), &st_lbl, has_sel, false);

    // 3. Left Invoice List Rail (2 scroll + up to 6 list items)
    let all_filtered = doc.filtered_invoice_ids();
    let vis_invs = doc.visible_invoice_ids();
    tree.button(
        NID_INV_SCROLL_UP,
        layout::inv_scroll_up_rect(),
        "Scroll Invoices Up",
        doc.inv_scroll > 0,
        false,
    );
    tree.button(
        NID_INV_SCROLL_DN,
        layout::inv_scroll_dn_rect(),
        "Scroll Invoices Down",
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
            tree.list_item(
                NID_INV_SLOT_BASE + slot as u32,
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

    tree.button(NID_ADD_ITEM, layout::add_item_rect(), "Add Line Item", has_sel, false);
    tree.button(NID_DUP_ITEM, layout::dup_item_rect(), "Duplicate Line Item", has_item, false);
    tree.button(NID_DEL_ITEM, layout::del_item_rect(), "Delete Line Item", has_item, false);
    tree.button(
        NID_ITEM_SCROLL_UP,
        layout::item_scroll_up_rect(),
        "Scroll Line Items Up",
        doc.item_scroll > 0,
        false,
    );
    tree.button(
        NID_ITEM_SCROLL_DN,
        layout::item_scroll_dn_rect(),
        "Scroll Line Items Down",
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
            tree.list_item(
                NID_ITEM_SLOT_BASE + slot as u32,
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
        "Line Item Description",
        item_desc_val,
        doc.focus == FocusField::ItemDesc,
    );
    tree.button(NID_ITEM_QTY_DEC, layout::item_qty_dec_rect(), "Decrease Quantity", has_item, false);
    tree.textbox(
        NID_ITEM_QTY_VAL,
        layout::item_qty_val_rect(),
        "Line Item Quantity",
        &doc.qty_buf,
        doc.focus == FocusField::ItemQty,
    );
    tree.button(NID_ITEM_QTY_INC, layout::item_qty_inc_rect(), "Increase Quantity", has_item, false);
    tree.button(NID_ITEM_PRICE_DEC, layout::item_price_dec_rect(), "Decrease Unit Price", has_item, false);
    tree.textbox(
        NID_ITEM_PRICE_VAL,
        layout::item_price_val_rect(),
        "Line Item Unit Price",
        &doc.price_buf,
        doc.focus == FocusField::ItemPrice,
    );
    tree.button(NID_ITEM_PRICE_INC, layout::item_price_inc_rect(), "Increase Unit Price", has_item, false);

    for (i, &bps) in TAX_PRESETS_BPS.iter().enumerate() {
        let active = sel.map(|inv| inv.tax_bps == bps).unwrap_or(false);
        tree.button(
            NID_TAX_BASE + i as u32,
            layout::tax_preset_rect(i),
            &format!("VAT / Tax {}", format_bps(bps)),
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

    // 5. Right A4 Live Preview & Status Bar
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
    tree.panel(NID_A4_PREVIEW, PAPER_RECT, &prev_lbl, &prev_val);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Execute a zero-coordinate `OP_SEMANTIC_ACT` against `InvoiceDocument`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut InvoiceDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
        NID_INV_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_invoices(-1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INV_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_invoices(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_INV_SLOT_BASE..NID_INV_SLOT_BASE + MAX_VISIBLE_INVOICES as u32).contains(&id) => {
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_ITEM_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_items(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ITEM_SLOT_BASE..NID_ITEM_SLOT_BASE + MAX_VISIBLE_ITEMS as u32).contains(&id) => {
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
        NID_KPI_PAID | NID_KPI_PENDING | NID_KPI_OVERDUE | NID_TOTAL_READOUT | NID_A4_PREVIEW
        | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
