//! InvoiceCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! freelancer & solo-business invoice, quote & receipt studio (Wave / Invoice Ninja style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::InvoiceDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{zlib_decompress, FsBackend, MemoryFs};

    use crate::engine::{InvoiceDocument, MAX_UNDO};
    use crate::export::{
        numbered_pdf_path, parse_workspace_json, serialize_workspace_json, WorkspaceData,
        DEFAULT_CSV_PATH, DEFAULT_JSON_PATH, DEFAULT_MD_PATH, DEFAULT_PDF_PATH,
    };
    use crate::layout::{hit_ui, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        apply_bps_round, compute_kpis, convert_currency, format_bps, format_money,
        format_money_plain, parse_money_input, parse_qty_input, Currency, DocType, Invoice,
        InvoiceStatus, LineItem, StatusFilter,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_A4_PREVIEW,
        NID_ADD_ITEM, NID_APP_CTL, NID_CURRENCY_BASE, NID_CYCLE_STATUS, NID_DEL_INV, NID_DEL_ITEM,
        NID_DISC_BASE, NID_DOCTYPE_BASE, NID_DUP_INV, NID_DUP_ITEM, NID_EDIT_CLIENT, NID_EDIT_DUE,
        NID_EDIT_NOTES, NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF, NID_FILTER_STATUS_BASE,
        NID_INV_LIST_SCROLL, NID_INV_SLOT_BASE, NID_ITEM_DESC, NID_ITEM_LIST_SCROLL,
        NID_ITEM_PRICE_INC, NID_ITEM_PRICE_VAL, NID_ITEM_QTY_INC, NID_ITEM_QTY_VAL,
        NID_ITEM_SLOT_BASE, NID_LOAD_JSON, NID_NEW_INV, NID_REDO, NID_SAVE_JSON, NID_SEARCH,
        NID_TAX_BASE, NID_UNDO,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    #[test]
    fn showcase_initializes_5_invoices_spanning_all_statuses_and_currencies() {
        let doc = InvoiceDocument::new();
        assert_eq!(doc.invoices.len(), 5);
        assert_eq!(doc.invoices[0].number, "INV-2026-041");
        assert_eq!(doc.invoices[1].number, "INV-2026-042");
        assert_eq!(doc.invoices[2].number, "INV-2026-043");
        assert_eq!(doc.invoices[3].number, "INV-2026-044");
        assert_eq!(doc.invoices[4].number, "INV-2026-045");
        assert_eq!(doc.next_seq, 46);

        assert!(doc.invoices.iter().any(|i| i.status == InvoiceStatus::Paid));
        assert!(doc.invoices.iter().any(|i| i.status == InvoiceStatus::Sent));
        assert!(doc.invoices.iter().any(|i| i.status == InvoiceStatus::Draft));
        assert!(doc.invoices.iter().any(|i| i.status == InvoiceStatus::Overdue));

        assert!(doc.invoices.iter().any(|i| i.currency == Currency::Usd));
        assert!(doc.invoices.iter().any(|i| i.currency == Currency::Eur));
        assert!(doc.invoices.iter().any(|i| i.currency == Currency::Krw));

        // Verify INV-2026-041 exact integer accounting:
        // $2,800.00 + 14*$145.00 ($2,030.00) + 4*$125.00 ($500.00) = $5,330.00 (533_000 cents)
        // Discount 5% = 26_650 cents ($266.50) -> Taxable = 506_350 cents ($5,063.50)
        // Tax 10% = 50_635 cents ($506.35) -> Grand Total = 556_985 cents ($5,569.85)
        let t = doc.invoices[0].totals();
        assert_eq!(t.subtotal, 533_000);
        assert_eq!(t.discount_amount, 26_650);
        assert_eq!(t.taxable_base, 506_350);
        assert_eq!(t.tax_amount, 50_635);
        assert_eq!(t.grand_total, 556_985);
        assert_eq!(format_money(t.grand_total, Currency::Usd, false), "$5,569.85");
    }

    #[test]
    fn exact_bps_rounding_and_multi_currency_accounting_krw_usd_eur() {
        // Half-up rounding boundary tests in basis points (10_000 = 100%)
        assert_eq!(apply_bps_round(999, 500), 50); // 999 * 500 = 499_500 -> +5000 = 504_500 / 10000 = 50
        assert_eq!(apply_bps_round(333, 1000), 33); // 33.3 -> 33
        assert_eq!(apply_bps_round(335, 1000), 34); // 33.5 -> 34 (half up)
        assert_eq!(apply_bps_round(1_234_567, 2000), 246_913); // 246913.4 -> 246913
        assert_eq!(apply_bps_round(1_234_568, 2000), 246_914); // 246913.6 -> 246914
        assert_eq!(apply_bps_round(0, 2000), 0);
        assert_eq!(apply_bps_round(100_000, 0), 0);

        // KRW invoice with odd won amount & 5% discount + 10% VAT
        let krw_inv = Invoice {
            id: 99,
            number: String::from("INV-2026-099"),
            doc_type: DocType::Invoice,
            status: InvoiceStatus::Sent,
            currency: Currency::Krw,
            client_name: String::from("Seoul Labs"),
            client_email: String::from("ap@seoul.kr"),
            client_address: String::from("Seoul"),
            issue_date: String::from("2026-03-01"),
            due_date: String::from("2026-03-15"),
            terms: String::from("Net 14"),
            notes: String::new(),
            discount_bps: 500, // 5%
            tax_bps: 1000,     // 10%
            items: vec![
                LineItem { id: 1, description: String::from("A"), qty: 3, unit_price: 33_333 },
            ],
        };
        let kt = krw_inv.totals();
        assert_eq!(kt.subtotal, 99_999);
        assert_eq!(kt.discount_amount, 5_000); // 99999 * 5% = 4999.95 -> 5000
        assert_eq!(kt.taxable_base, 94_999);
        assert_eq!(kt.tax_amount, 9_500); // 94999 * 10% = 9499.9 -> 9500
        assert_eq!(kt.grand_total, 104_499);
        assert_eq!(format_money(kt.grand_total, Currency::Krw, false), "\u{20A9}104,499");
        assert_eq!(format_money(kt.grand_total, Currency::Krw, true), "KRW 104,499");

        // EUR invoice with 10% discount + 20% VAT
        let eur_inv = Invoice {
            currency: Currency::Eur,
            discount_bps: 1000,
            tax_bps: 2000,
            items: vec![LineItem { id: 2, description: String::from("EU"), qty: 1, unit_price: 19_995 }],
            ..krw_inv.clone()
        };
        let et = eur_inv.totals();
        assert_eq!(et.subtotal, 19_995);
        assert_eq!(et.discount_amount, 2_000); // 1999.5 -> 2000
        assert_eq!(et.taxable_base, 17_995);
        assert_eq!(et.tax_amount, 3_599); // 17995 * 20% = 3599.0
        assert_eq!(et.grand_total, 21_594);
        assert_eq!(format_money(et.grand_total, Currency::Eur, false), "\u{20AC}215.94");
        assert_eq!(format_money(et.grand_total, Currency::Eur, true), "EUR 215.94");

        // Money & Qty pure-integer input parsing
        assert_eq!(parse_money_input("145.50", Currency::Usd), Some(14_550));
        assert_eq!(parse_money_input("$1,250.5", Currency::Usd), Some(125_050));
        assert_eq!(parse_money_input("1,800,000", Currency::Krw), Some(1_800_000));
        assert_eq!(parse_money_input("EUR 320.09", Currency::Eur), Some(32_009));
        assert_eq!(parse_money_input("abc", Currency::Usd), None);
        assert_eq!(parse_qty_input("14"), Some(14));
        assert_eq!(parse_qty_input("0"), Some(1));
        assert_eq!(format_money_plain(14_550, Currency::Usd), "145.50");
        assert_eq!(format_money_plain(1_800_000, Currency::Krw), "1800000");
        assert_eq!(format_bps(1000), "10%");
        assert_eq!(format_bps(550), "5.5%");

        // Identity currency conversion
        assert_eq!(convert_currency(556_985, Currency::Usd, Currency::Usd), 556_985);
        assert_eq!(convert_currency(10_000, Currency::Eur, Currency::Usd), 10_800);
        assert_eq!(convert_currency(135_000, Currency::Krw, Currency::Usd), 10_000);
    }

    #[test]
    fn kpi_aggregation_tracks_status_transitions_accurately() {
        let mut doc = InvoiceDocument::new();
        let k0 = doc.kpis();
        assert_eq!(k0.total_count, 5);
        assert_eq!(k0.paid_count, 2); // 041 & 045
        assert_eq!(k0.sent_count, 1); // 042
        assert_eq!(k0.draft_count, 1); // 043
        assert_eq!(k0.overdue_count, 1); // 044
        assert!(k0.mixed_currencies);
        // Paid invoices (041 + 045) are both USD: 556_985 + 165_000 = 721_985
        assert_eq!(k0.paid_total, 556_985 + 165_000);
        // Pending (Sent 042) is USD: 455_000 * 1.10 = 500_500
        assert_eq!(k0.pending_total, 500_500);
        // Overdue (044) is KRW 3,960,000 -> converted to USD cents (3960000 * 100 / 1350 = 293_333)
        assert_eq!(k0.overdue_total, convert_currency(3_960_000, Currency::Krw, Currency::Usd));

        // Transition INV-2026-042 from Sent -> Paid
        assert!(doc.select_invoice(2));
        assert!(doc.cycle_selected_status());
        let k1 = doc.kpis();
        assert_eq!(k1.paid_count, 3);
        assert_eq!(k1.sent_count, 0);
        assert_eq!(k1.pending_total, 0);
        assert_eq!(k1.paid_total, 556_985 + 165_000 + 500_500);

        // Single-currency exact KPI check (zero conversion)
        let usd_only: alloc::vec::Vec<Invoice> = doc
            .invoices
            .iter()
            .filter(|i| i.currency == Currency::Usd)
            .cloned()
            .collect();
        let ku = compute_kpis(&usd_only, Currency::Usd);
        assert!(!ku.mixed_currencies);
        assert_eq!(ku.paid_total, 556_985 + 165_000 + 500_500);
    }

    #[test]
    fn invoice_and_line_item_crud_sequential_numbering_and_24_level_undo_redo() {
        let mut doc = InvoiceDocument::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // New invoice auto-numbers INV-2026-046
        let new_id = doc.new_invoice(DocType::Invoice);
        assert_eq!(doc.invoices.len(), 6);
        assert_eq!(doc.selected_invoice().unwrap().number, "INV-2026-046");
        assert_eq!(doc.selected_invoice().unwrap().id, new_id);

        // Switch doc type to Quote -> prefix updates to QTE-2026-046
        assert!(doc.set_selected_doc_type(DocType::Quote));
        assert_eq!(doc.selected_invoice().unwrap().number, "QTE-2026-046");

        // Add, duplicate, adjust qty & unit price, delete line item
        assert!(doc.add_line_item());
        assert_eq!(doc.selected_invoice().unwrap().items.len(), 2);
        assert!(doc.adjust_selected_item_qty(3));
        assert_eq!(doc.selected_item().unwrap().qty, 4);
        assert!(doc.set_selected_item_price_str("200.00"));
        assert_eq!(doc.selected_item().unwrap().unit_price, 20_000);
        assert!(doc.duplicate_selected_item());
        assert_eq!(doc.selected_invoice().unwrap().items.len(), 3);
        assert!(doc.delete_selected_item());
        assert_eq!(doc.selected_invoice().unwrap().items.len(), 2);

        // Duplicate & delete invoice
        let dup_id = doc.duplicate_selected_invoice().unwrap();
        assert_eq!(doc.invoices.len(), 7);
        assert_eq!(doc.selected_invoice().unwrap().number, "QTE-2026-047");
        assert_eq!(doc.selected_invoice().unwrap().id, dup_id);
        assert!(doc.delete_selected_invoice());
        assert_eq!(doc.invoices.len(), 6);

        // Undo & Redo roundtrip
        assert!(doc.undo());
        assert_eq!(doc.invoices.len(), 7);
        assert!(doc.redo());
        assert_eq!(doc.invoices.len(), 6);

        // Verify 24-level undo cap doesn't panic and maintains exact history depth
        for _ in 0..30 {
            doc.adjust_selected_item_qty(1);
        }
        let mut undo_steps = 0;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO);
    }

    #[test]
    fn filters_search_and_hit_testing_work_accurately() {
        let mut doc = InvoiceDocument::new();
        doc.set_status_filter(StatusFilter::Overdue);
        assert_eq!(doc.filtered_invoice_ids().len(), 1);
        assert_eq!(doc.selected_invoice().unwrap().number, "INV-2026-044");

        doc.set_status_filter(StatusFilter::All);
        doc.set_search_query("nordic");
        assert_eq!(doc.filtered_invoice_ids().len(), 1);
        assert_eq!(doc.selected_invoice().unwrap().number, "INV-2026-043");

        doc.set_search_query("");
        assert_eq!(doc.filtered_invoice_ids().len(), 5);

        // Hit-test sample controls
        let r = crate::layout::export_pdf_rect();
        assert_eq!(hit_ui(r.left + 4, r.top + 4, &doc), Some(UiTarget::ExportPdf));
        let slot0 = crate::layout::inv_slot_rect(0);
        assert_eq!(hit_ui(slot0.left + 4, slot0.top + 4, &doc), Some(UiTarget::InvSlot(0)));
    }

    #[test]
    fn exports_a4_pdf_csv_markdown_and_lossless_inv_json_roundtrip_via_memory_fs() {
        let mut doc = InvoiceDocument::new();
        let mut fs = MemoryFs::new();

        // 1. A4 PDF 1.4 export (both numbered & default paths)
        let pdf_path = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert_eq!(pdf_path, numbered_pdf_path("INV-2026-041"));
        assert_eq!(pdf_path, "/home/invoice_INV-2026-041.pdf");
        let pdf_named = fs.read_file(&pdf_path, 1024 * 1024).unwrap();
        let pdf_def = fs.read_file(DEFAULT_PDF_PATH, 1024 * 1024).unwrap();
        assert_eq!(pdf_named, pdf_def);
        assert!(pdf_named.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_named.ends_with(b"%%EOF\n"));
        assert!(pdf_named.len() > 1_200, "A4 PDF should contain full invoice stream");

        // Also test PDF export on KRW invoice to confirm zero non-ASCII corruption
        assert!(doc.select_invoice(4));
        let krw_pdf_path = doc.export_pdf_to_fs(&mut fs).unwrap();
        assert_eq!(krw_pdf_path, "/home/invoice_INV-2026-044.pdf");
        let krw_pdf = fs.read_file(&krw_pdf_path, 1024 * 1024).unwrap();
        assert!(krw_pdf.starts_with(b"%PDF-1.4\n"));
        assert!(krw_pdf.ends_with(b"%%EOF\n"));

        // 2. Accounting Ledger CSV export (RFC 4180)
        doc.export_csv_to_fs(&mut fs).unwrap();
        let csv_raw = fs.read_file(DEFAULT_CSV_PATH, 1024 * 1024).unwrap();
        let csv_str = core::str::from_utf8(&csv_raw).unwrap();
        let lines: alloc::vec::Vec<&str> = csv_str.lines().collect();
        assert_eq!(lines.len(), 6, "header + 5 invoices");
        assert!(lines[0].starts_with("Number,Type,Status,Client,"));
        assert!(csv_str.contains("INV-2026-041,Invoice,Paid,Acme Robotics Inc."));
        assert!(csv_str.contains("5569.85"));
        assert!(csv_str.contains("INV-2026-044,Invoice,Overdue,Hanbit Mobility Co."));
        assert!(csv_str.contains("3960000"));

        // 3. Markdown export
        assert!(doc.select_invoice(1));
        doc.export_markdown_to_fs(&mut fs).unwrap();
        let md_raw = fs.read_file(DEFAULT_MD_PATH, 1024 * 1024).unwrap();
        let md_str = core::str::from_utf8(&md_raw).unwrap();
        assert!(md_str.contains("# INVOICE INV-2026-041"));
        assert!(md_str.contains("| # | Description | Qty | Unit Price | Line Total |"));
        assert!(md_str.contains("$5,569.85"));

        // 4. Lossless `.inv.json` round-trip (including quotes/escapes)
        doc.set_notes("Remit via \"Wire\" \\ Ref #42");
        doc.save_json_to_fs(&mut fs).unwrap();
        let json_raw = fs.read_file(DEFAULT_JSON_PATH, 1024 * 1024).unwrap();
        let json_str = core::str::from_utf8(&json_raw).unwrap();
        let parsed = parse_workspace_json(json_str).unwrap();
        let expected = WorkspaceData {
            seller: doc.seller.clone(),
            next_seq: doc.next_seq,
            selected_invoice_id: doc.selected_invoice_id,
            invoices: doc.invoices.clone(),
        };
        assert_eq!(parsed, expected);
        assert_eq!(serialize_workspace_json(&parsed), json_str);

        // Mutate state, then load back from MemoryFs
        doc.delete_selected_invoice();
        assert_eq!(doc.invoices.len(), 4);
        doc.load_json_from_fs(&fs).unwrap();
        assert_eq!(doc.invoices.len(), 5);
        assert_eq!(doc.selected_invoice().unwrap().notes, "Remit via \"Wire\" \\ Ref #42");
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_semantic_act_mutations() {
        let mut doc = InvoiceDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= 96, "node count {} exceeds 96", tree.len());
        let ctl = tree.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "InvoiceCraft Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(tree.find(NID_INV_LIST_SCROLL).unwrap().role, Role::ScrollArea);
        assert_ne!(tree.find(NID_INV_LIST_SCROLL).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(NID_INV_SLOT_BASE).unwrap().parent_id,
            NID_INV_LIST_SCROLL
        );
        assert_eq!(tree.find(NID_ITEM_LIST_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(
            tree.find(NID_ITEM_SLOT_BASE).unwrap().parent_id,
            NID_ITEM_LIST_SCROLL
        );
        assert_eq!(tree.find(NID_ITEM_QTY_VAL).unwrap().role, Role::Slider);
        assert_ne!(tree.find(NID_ITEM_QTY_VAL).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(tree.find(NID_ITEM_PRICE_VAL).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_A4_PREVIEW).unwrap().role, Role::Document);

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        println!("SEMANTIC_COUNTS total={} interactive={}", tree.len(), interactive);
        assert!(
            (35..=80).contains(&interactive),
            "expected 35..=80 interactive semantic nodes, got {interactive}"
        );

        // Zero pairwise overlap across ALL semantic nodes!
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "Semantic nodes {} ('{}' {:?}) and {} ('{}' {:?}) overlap!",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }

        // Drive end-to-end state mutations purely via handle_semantic_act
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEW_INV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.invoices.len(), 6);
        assert_eq!(doc.selected_invoice().unwrap().number, "INV-2026-046");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EDIT_CLIENT,
                SemanticAction::SetValue("Hyperion Systems")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().client_name, "Hyperion Systems");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EDIT_DUE,
                SemanticAction::SetValue("2026-05-01")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EDIT_NOTES,
                SemanticAction::SetValue("PO-8841 approved")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DOCTYPE_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().doc_type, DocType::Quote);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_ITEM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_ITEM_DESC,
                SemanticAction::SetValue("Firmware Audit")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_QTY_VAL, SemanticAction::SetValue("5")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_QTY_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_item().unwrap().qty, 6);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_ITEM_PRICE_VAL,
                SemanticAction::SetValue("300.00")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_PRICE_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_item().unwrap().unit_price, 32_500);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAX_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().tax_bps, 2000);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DISC_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().discount_bps, 500);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CURRENCY_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().currency, Currency::Krw);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().status, InvoiceStatus::Sent);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUP_ITEM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_ITEM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUP_INV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_INV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Exports & save/load via semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Filter, search & list-slot selection via semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FILTER_STATUS_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INV_SLOT_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEARCH, SemanticAction::SetValue("Acme")),
            SemanticOutcome::Ok
        );

        // Verify updated tree still passes every invariant including zero overlap & v3
        let tree2 = build_semantic_tree(&doc);
        tree2.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree2.fingerprint());
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_logger_and_schema_sync() {
        let mut doc = InvoiceDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty());
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        // Adjust on Qty & Price sliders
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_QTY_VAL, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_item().unwrap().qty, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_PRICE_VAL, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_item().unwrap().unit_price, 282_500);

        // Scroll on Invoices List, Line Items List, and A4 Preview Document
        doc.new_invoice(DocType::Invoice);
        doc.new_invoice(DocType::Quote);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INV_LIST_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inv_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INV_LIST_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert!(doc.inv_scroll >= 1);

        doc.add_line_item();
        doc.add_line_item();
        doc.add_line_item();
        doc.add_line_item();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_LIST_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.item_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ITEM_LIST_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.item_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_A4_PREVIEW, SemanticAction::Scroll("prev")),
            SemanticOutcome::Ok
        );

        // SetValue fallback + full COMMANDS catalog on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("invoice.new quote")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_invoice().unwrap().doc_type, DocType::Quote);

        for cmd in [
            "invoice.type receipt",
            "invoice.status paid",
            "invoice.currency eur",
            "invoice.tax 20%",
            "invoice.discount 5%",
            "client.set name=\"Nordic AI\" email=ap@nordic.ai due=2026-06-01 terms=\"Net 30\" notes=\"Wire OK\"",
            "item.add desc=\"Security Review\" qty=3 price=450.00",
            "item.select 0",
            "item.set desc=\"Core Consulting\" qty=2 price=250.00",
            "item.dup",
            "item.delete",
            "invoice.dup",
            "invoice.delete",
            "undo",
            "redo",
            "invoice.select INV-2026-041",
            "filter paid",
            "filter all",
            "search Acme",
            "search clear",
            "save",
            "load",
            "export.pdf",
            "export.csv",
            "export.md",
            "demo",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {}",
                cmd
            );
        }

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus", "invoice.currency btc", "invoice.type memo", "filter bogus"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // Logged dispatch + bounded/redacted semantic logger contract
        let pre_tree = build_semantic_tree(&doc);
        let mut log = SemanticLogger::new("invoicecraft");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue("invoice.status sent")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().target, "InvoiceCraft Control");
        assert_logger_bounded_and_redacted(&mut doc.sem_log);

        // Verify schema_json <= 8 KiB, valid, contains every verb, and matches semantic.schema.json
        let fresh = InvoiceDocument::new();
        let js = schema_json(&fresh);
        assert!(js.len() <= SCHEMA_JSON_MAX, "schema too large: {}B", js.len());
        assert!(js.contains("\"app_id\":\"invoicecraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "semantic.schema.json must match schema_json()");
    }

    #[test]
    fn pdf_flate_stream_contains_clean_ascii_invoice_layout_with_zero_question_marks() {
        let mut doc = InvoiceDocument::new();
        // Verify every single preloaded invoice (USD, EUR, KRW) renders a valid decompressible
        // PDF 1.4 content stream containing its number, client, and grand total without '?' glitches.
        for inv_id in 1..=5u32 {
            assert!(doc.select_invoice(inv_id));
            let inv = doc.selected_invoice().unwrap().clone();
            let pdf = crate::export::export_invoice_pdf(&doc.seller, &inv);
            assert!(pdf.starts_with(b"%PDF-1.4\n"));
            assert!(pdf.ends_with(b"%%EOF\n"));

            // Locate FlateDecode stream inside PDF and decompress to verify drawn text operators
            let marker = b"stream\n";
            let start = pdf
                .windows(marker.len())
                .position(|w| w == marker)
                .expect("PDF content stream start")
                + marker.len();
            let end_marker = b"\nendstream";
            let end = pdf[start..]
                .windows(end_marker.len())
                .position(|w| w == end_marker)
                .expect("PDF content stream end")
                + start;
            let raw_stream = zlib_decompress(&pdf[start..end], 512 * 1024).unwrap();
            let text = core::str::from_utf8(&raw_stream).unwrap();

            assert!(text.contains(&inv.number), "PDF missing {}", inv.number);
            assert!(text.contains(&inv.client_name), "PDF missing client {}", inv.client_name);
            assert!(text.contains("GRAND TOTAL"), "PDF missing GRAND TOTAL");
            assert!(
                !text.contains('?'),
                "PDF stream for {} contained '?' replacement glyph:\n{}",
                inv.number,
                text
            );
        }
    }

    #[test]
    fn csv_rfc4180_escaping_and_empty_workspace_reload_recovery() {
        let mut doc = InvoiceDocument::new();
        doc.set_client_name("Acme, \"Global\" Robotics");
        doc.set_notes("Wire transfer, ref #42");
        let csv = crate::export::export_ledger_csv(&doc.invoices);
        assert!(csv.contains("\"Acme, \"\"Global\"\" Robotics\""));
        assert!(csv.contains("\"Wire transfer, ref #42\""));

        // Deleting all invoices leaves app safe with valid semantic tree; reload recovers showcase
        while doc.delete_selected_invoice() {}
        assert!(doc.invoices.is_empty());
        assert!(doc.selected_invoice().is_none());
        let empty_tree = build_semantic_tree(&doc);
        empty_tree.assert_valid_v3(WIN_W, WIN_H);

        doc.reload_showcase();
        assert_eq!(doc.invoices.len(), 5);
        assert_eq!(doc.selected_invoice().unwrap().number, "INV-2026-041");

        // Verify Alt+F4 close helper constant works as expected
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
        assert!(!app_semantic::is_alt_f4(app_semantic::VK_F4, 0));
    }
}
