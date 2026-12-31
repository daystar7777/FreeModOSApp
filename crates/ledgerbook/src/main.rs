//! LedgerBook — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! personal & small-business envelope budgeting and double-entry ledger studio.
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
        let doc = engine::LedgerDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{LedgerDocument, MAX_UNDO};
    use crate::export::{
        deserialize_ledger_json, export_csv, export_monthly_statement_pdf, parse_bank_auto,
        parse_csv_transactions, parse_ofx, parse_qif, serialize_ledger_json, DEFAULT_CSV_PATH,
        DEFAULT_JSON_PATH, DEFAULT_PDF_PATH,
    };
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        clockwise_deg_from_top, format_money, format_money_ascii, parse_amount_in_currency,
        parse_decimal_cents, Category, ChartMode, Currency, TxType, ViewTab,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL, NID_CUR_BASE,
        NID_EXPORT_CSV, NID_EXPORT_PDF, NID_IMPORT_BANK, NID_LED_ADD_TX, NID_LED_DEL_TX,
        NID_LED_INSP_AMT, NID_LED_INSP_PAYEE, NID_LED_INSP_REC, NID_LED_RESET_FLT, NID_LED_SEARCH,
        NID_LED_TX_REC_BASE, NID_LED_TX_ROW_BASE, NID_LED_TX_SCROLL, NID_LOAD_JSON,
        NID_OV_CHART_CANVAS, NID_OV_CHART_TOGGLE, NID_OV_ENV_BASE, NID_OV_ENV_INC_BASE,
        NID_REC_BILL_SCROLL, NID_REC_POST_ALL, NID_REC_RESET_CYCLE, NID_REC_ROW_BASE, NID_REDO,
        NID_SAVE_JSON, NID_TAB_BASE, NID_UNDO,
    };
    use crate::showcase::{ACCT_BUSINESS, ACCT_CHECKING, ACCT_CREDIT, ACCT_SAVINGS};

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    fn assert_tree_strict_invariants(doc: &LedgerDocument) -> (usize, usize) {
        let tree = build_semantic_tree(doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let nodes = tree.nodes();
        let interactive = nodes
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive),
            "tab {:?} expected 35..=80 interactive controls, got {interactive} (total={})",
            doc.tab,
            nodes.len()
        );
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "tab {:?} semantic overlap between #{} '{}' ({:?}) and #{} '{}' ({:?})",
                    doc.tab,
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }
        (nodes.len(), interactive)
    }

    #[test]
    fn showcase_initializes_december_2026_with_4_accounts_6_envelopes_14_tx() {
        let doc = LedgerDocument::new();
        assert_eq!(doc.title, "December 2026 Personal & Studio Budget");
        assert_eq!(doc.accounts.len(), 4);
        assert_eq!(doc.envelopes.len(), 6);
        assert_eq!(doc.transactions.len(), 14);
        assert_eq!(doc.recurring.len(), 6);
        assert_eq!(doc.tab, ViewTab::Overview);

        let m = doc.compute_metrics();
        // Verify exact double-entry balances
        assert_eq!(doc.account_balance_cents(ACCT_CHECKING), 575_500);  // $5,755.00
        assert_eq!(doc.account_balance_cents(ACCT_SAVINGS), 1_960_000); // $19,600.00
        assert_eq!(doc.account_balance_cents(ACCT_CREDIT), -144_600);   // -$1,446.00
        assert_eq!(doc.account_balance_cents(ACCT_BUSINESS), 936_700);  // $9,367.00
        assert_eq!(m.net_worth_cents, 3_327_600);                       // $33,276.00

        // Income, Expense, Net, Savings Rate
        assert_eq!(m.monthly_income_cents, 640_000);  // $6,400.00
        assert_eq!(m.monthly_expense_cents, 340_400); // $3,404.00
        assert_eq!(m.monthly_net_cents, 299_600);     // $2,996.00
        assert_eq!(m.savings_rate_pct, 47);           // 46.8% -> 47%
        assert_eq!(m.trend.len(), 6);
        assert_eq!(m.trend[5].label, "Dec");
        assert_eq!(m.trend[5].income_cents, 640_000);
        assert_eq!(m.trend[5].expense_cents, 340_400);
    }

    #[test]
    fn double_entry_trial_balance_invariant_holds_across_all_mutations() {
        let mut doc = LedgerDocument::new();
        let tb0 = doc.compute_trial_balance();
        assert!(tb0.balanced);
        assert_eq!(tb0.difference, 0);
        assert_eq!(tb0.opening_equity + tb0.net_income, tb0.net_worth);

        // Every single transaction's two postings must sum to 0
        for tx in &doc.transactions {
            let legs = tx.postings(&doc.accounts);
            assert_eq!(legs[0].amount_cents + legs[1].amount_cents, 0);
            assert!(legs[0].amount_cents > 0);
            assert!(legs[1].amount_cents < 0);
        }

        // Add Expense, switch to Income, switch to Transfer, Post Bills -> always balanced!
        let id = doc.add_transaction();
        assert!(doc.compute_trial_balance().balanced);

        doc.select_tx(id);
        doc.set_selected_tx_type(TxType::Transfer);
        doc.cycle_selected_tx_transfer_dest();
        let nw_before_xfer_edit = doc.compute_metrics().net_worth_cents;
        assert!(doc.apply_tx_amount_str("500.00"));
        // Transfer changes individual accounts but NEVER changes Net Worth!
        assert_eq!(doc.compute_metrics().net_worth_cents, nw_before_xfer_edit);
        assert!(doc.compute_trial_balance().balanced);

        doc.post_due_bills();
        assert!(doc.compute_trial_balance().balanced);
    }

    #[test]
    fn zero_based_envelope_math_and_over_budget_detection() {
        let mut doc = LedgerDocument::new();
        let m = doc.compute_metrics();
        assert_eq!(m.total_budgeted_cents, 526_000); // $5,260.00
        assert_eq!(m.ready_to_assign_cents, 114_000); // $6,400 - $5,260 = $1,140.00
        assert_eq!(m.over_budget_count, 2, "Food and Cloud/AI must start over budget");

        let food = &m.envelopes[1];
        assert_eq!(food.category, Category::Food);
        assert_eq!(food.budgeted_cents, 65_000);
        assert_eq!(food.spent_cents, 72_500);
        assert_eq!(food.remaining_cents, -7_500);
        assert!(food.over_budget);
        assert_eq!(food.fill_pct, 112);

        let cloud = &m.envelopes[2];
        assert_eq!(cloud.category, Category::CloudAi);
        assert_eq!(cloud.budgeted_cents, 40_000);
        assert_eq!(cloud.spent_cents, 48_300);
        assert!(cloud.over_budget);

        // Increase Food budget by +$100 -> Food is no longer over budget, Ready-to-Assign shrinks by $100
        doc.adjust_envelope_budget(1, 10_000);
        let m2 = doc.compute_metrics();
        assert!(!m2.envelopes[1].over_budget);
        assert_eq!(m2.over_budget_count, 1);
        assert_eq!(m2.ready_to_assign_cents, 104_000);
    }

    #[test]
    fn recurring_bill_posting_and_cycle_reset() {
        let mut doc = LedgerDocument::new();
        let (due_cnt, due_total) = doc.recurring_due_summary();
        assert_eq!(due_cnt, 4); // Bills 2, 3, 4, 5 are active & unposted
        assert_eq!(due_total, 14_900 + 4_200 + 6_500 + 3_400); // $290.00
        assert_eq!(doc.recurring_monthly_burn_cents(), 175_000 + due_total); // $2,040.00

        let nw_before = doc.compute_metrics().net_worth_cents;
        let tx_before = doc.transactions.len();
        let posted = doc.post_due_bills();
        assert_eq!(posted, 4);
        assert_eq!(doc.transactions.len(), tx_before + 4);
        assert_eq!(doc.compute_metrics().net_worth_cents, nw_before - due_total);
        assert_eq!(doc.recurring_due_summary(), (0, 0));

        // Second click is a safe no-op
        assert_eq!(doc.post_due_bills(), 0);

        // Undo reverses all 4 posted bills cleanly
        assert!(doc.undo());
        assert_eq!(doc.transactions.len(), tx_before);
        assert_eq!(doc.recurring_due_summary(), (4, due_total));
    }

    #[test]
    fn currency_formatting_and_integer_parsing_usd_krw_eur() {
        assert_eq!(format_money(123_456, Currency::Usd), "$1,234.56");
        assert_eq!(format_money(-42_000, Currency::Usd), "-$420.00");
        assert_eq!(format_money(10_000, Currency::Krw), "₩135,000");
        assert_eq!(format_money(10_000, Currency::Eur), "€92.00");
        assert_eq!(format_money_ascii(10_000, Currency::Krw), "KRW 135,000");
        assert_eq!(format_money_ascii(10_000, Currency::Eur), "EUR 92.00");

        assert_eq!(parse_decimal_cents("-1,248.50"), Some(-124_850));
        assert_eq!(parse_decimal_cents("($42.5)"), Some(-4_250));
        assert_eq!(parse_amount_in_currency("135,000", Currency::Krw), Some(10_000));
        assert_eq!(parse_amount_in_currency("92.00", Currency::Eur), Some(10_000));

        // Verify pure-integer donut clockwise angle at cardinal directions
        assert_eq!(clockwise_deg_from_top(0, -10), 0);
        assert_eq!(clockwise_deg_from_top(10, 0), 90);
        assert_eq!(clockwise_deg_from_top(0, 10), 180);
        assert_eq!(clockwise_deg_from_top(-10, 0), 270);
    }

    #[test]
    fn rfc4180_csv_export_and_import_roundtrip() {
        let mut doc = LedgerDocument::new();
        // Add a payee containing a comma & quotes to prove RFC 4180 escaping
        let id = doc.add_transaction();
        doc.select_tx(id);
        if let Some(tx) = doc.selected_tx_mut() {
            tx.payee = String::from("Acme, \"Studio\" Supply");
            tx.amount_cents = 12_345;
            tx.category = Category::CloudAi;
            tx.tx_type = TxType::Expense;
        }

        let csv = export_csv(&doc);
        assert!(csv.starts_with("Date,Account,Payee,Category,Amount,Type\r\n"));
        assert!(csv.contains("\"Acme, \"\"Studio\"\" Supply\""));

        let parsed = parse_csv_transactions(&csv).expect("CSV parse must succeed");
        assert_eq!(parsed.len(), doc.transactions.len());
        let last = parsed.last().unwrap();
        assert_eq!(last.payee, "Acme, \"Studio\" Supply");
        assert_eq!(last.amount_cents, 12_345);
        assert_eq!(last.category, Category::CloudAi);
        assert_eq!(last.tx_type, TxType::Expense);
    }

    #[test]
    fn ofx_and_qif_bank_statement_parsers() {
        let ofx_sample = "\
OFXHEADER:100
<OFX>
<BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKTRANLIST>
<STMTTRN>
<TRNTYPE>DEBIT
<DTPOSTED>20261219120000
<TRNAMT>-64.50
<FITID>2026121901
<NAME>AWS CloudFront Billing
<MEMO>CDN edge transfer
</STMTTRN>
<STMTTRN>
<TRNTYPE>CREDIT
<DTPOSTED>20261220093000
<TRNAMT>850.00
<NAME>Client Consulting Payout
</STMTTRN>
</BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1>
</OFX>";

        let (fmt1, ofx_txs) = parse_bank_auto(ofx_sample).expect("OFX auto-detect");
        assert_eq!(fmt1, "OFX");
        assert_eq!(ofx_txs.len(), 2);
        assert_eq!(ofx_txs[0].date, "2026-12-19");
        assert_eq!(ofx_txs[0].amount_cents, 6_450);
        assert_eq!(ofx_txs[0].tx_type, TxType::Expense);
        assert_eq!(ofx_txs[0].category, Category::CloudAi);
        assert_eq!(ofx_txs[1].date, "2026-12-20");
        assert_eq!(ofx_txs[1].amount_cents, 85_000);
        assert_eq!(ofx_txs[1].tx_type, TxType::Income);

        let qif_sample = "\
!Type:Bank
D12/21/2026
T-128.75
PTrader Joe's Downtown
LFood
MHoliday groceries
C*
^
D12/22'26
T-49.00
PGitHub Enterprise
LSubscriptions
^
";
        let (fmt2, qif_txs) = parse_bank_auto(qif_sample).expect("QIF auto-detect");
        assert_eq!(fmt2, "QIF");
        assert_eq!(qif_txs.len(), 2);
        assert_eq!(qif_txs[0].date, "2026-12-21");
        assert_eq!(qif_txs[0].amount_cents, 12_875);
        assert_eq!(qif_txs[0].payee, "Trader Joe's Downtown");
        assert_eq!(qif_txs[0].category, Category::Food);
        assert!(qif_txs[0].reconciled);
        assert_eq!(qif_txs[1].date, "2026-12-22");
        assert_eq!(qif_txs[1].amount_cents, 4_900);
        assert_eq!(qif_txs[1].category, Category::Subscriptions);

        // Also verify direct entrypoints
        assert_eq!(parse_ofx(ofx_sample).unwrap().len(), 2);
        assert_eq!(parse_qif(qif_sample).unwrap().len(), 2);
    }

    #[test]
    fn memory_fs_exports_pdf_csv_json_and_ofx_import() {
        let mut fs = MemoryFs::new();
        let mut doc = LedgerDocument::new();

        // 1. Export A4 Monthly Statement PDF 1.4
        doc.export_pdf_to_fs(&mut fs).expect("PDF write");
        let pdf = fs.read_file(DEFAULT_PDF_PATH, 1024 * 1024).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 1500, "PDF should contain full 2-page statement");
        // Verify pure-function output matches
        assert_eq!(pdf, export_monthly_statement_pdf(&doc));

        // 2. Export CSV
        doc.export_csv_to_fs(&mut fs).expect("CSV write");
        let csv_bytes = fs.read_file(DEFAULT_CSV_PATH, 256 * 1024).unwrap();
        let csv_str = core::str::from_utf8(&csv_bytes).unwrap();
        assert!(csv_str.contains("TechCraft Studio Payroll"));
        assert!(csv_str.contains("Parkview Lofts Rent"));

        // 3. Lossless `.ledger.json` save & reload roundtrip
        doc.set_currency(Currency::Krw);
        doc.adjust_envelope_budget(0, 15_000);
        doc.save_json_to_fs(&mut fs).expect("JSON save");
        let json_bytes = fs.read_file(DEFAULT_JSON_PATH, 256 * 1024).unwrap();
        let json_str = core::str::from_utf8(&json_bytes).unwrap();
        assert_eq!(json_str, serialize_ledger_json(&doc));
        let parsed = deserialize_ledger_json(json_str).expect("JSON parse");
        assert_eq!(parsed.currency, Currency::Krw);
        assert_eq!(parsed.transactions.len(), doc.transactions.len());
        assert_eq!(parsed.envelopes[0].budgeted_cents, 210_000);

        let mut doc2 = LedgerDocument::new();
        doc2.load_json_from_fs(&fs).expect("JSON load into fresh doc");
        assert_eq!(doc2.currency, Currency::Krw);
        assert_eq!(doc2.envelopes[0].budgeted_cents, 210_000);
        assert_eq!(doc2.transactions, doc.transactions);

        // 4. Import OFX from `/home/bank_import.ofx`
        fs.insert_file(
            "/home/bank_import.ofx",
            b"<OFX><STMTTRN><TRNTYPE>DEBIT\n<DTPOSTED>20261223\n<TRNAMT>-33.25\n<NAME>Blue Bottle Coffee\n</STMTTRN></OFX>",
        );
        let n = doc2.import_bank_from_fs(&fs).expect("OFX import from fs");
        assert_eq!(n, 1);
        assert_eq!(doc2.transactions.len(), 15);
        assert!(doc2.compute_trial_balance().balanced);
    }

    #[test]
    fn undo_redo_supports_24_levels() {
        let mut doc = LedgerDocument::new();
        let start_budget = doc.envelopes[0].budgeted_cents;
        for _ in 0..30 {
            doc.adjust_envelope_budget(0, 1_000);
        }
        assert_eq!(doc.envelopes[0].budgeted_cents, start_budget + 30_000);

        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "must retain exactly 24 undo levels");
        assert_eq!(doc.envelopes[0].budgeted_cents, start_budget + 6_000);

        let mut redone = 0usize;
        while doc.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);
        assert_eq!(doc.envelopes[0].budgeted_cents, start_budget + 30_000);
    }

    #[test]
    fn semantic_tree_zero_overlap_and_actions_across_all_3_tabs() {
        let mut fs = MemoryFs::new();
        let mut doc = LedgerDocument::new();

        // Tab 1: Overview & Budget
        let (n1, i1) = assert_tree_strict_invariants(&doc);
        assert_eq!((n1, i1), (61, 60));
        let t_ov = build_semantic_tree(&doc);
        assert_eq!(t_ov.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(t_ov.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
        assert_eq!(t_ov.find(NID_OV_ENV_BASE).unwrap().role, Role::Slider);
        assert_ne!(t_ov.find(NID_OV_ENV_BASE).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(t_ov.find(NID_OV_CHART_CANVAS).unwrap().role, Role::Canvas);

        // Mutate currency, chart mode, envelope budget, exports via semantic actions
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CUR_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.currency, Currency::Krw);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CUR_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.currency, Currency::Usd);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OV_CHART_TOGGLE, SemanticAction::Invoke), SemanticOutcome::Ok);
        let b0 = doc.envelopes[0].budgeted_cents;
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_OV_ENV_INC_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[0].budgeted_cents, b0 + 5_000);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[0].budgeted_cents, b0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[0].budgeted_cents, b0 + 5_000);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_BANK, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Tab 2: Transactions Ledger
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tab, ViewTab::Ledger);
        let (n2, i2) = assert_tree_strict_invariants(&doc);
        assert_eq!((n2, i2), (77, 75));
        let t_led = build_semantic_tree(&doc);
        assert_eq!(t_led.find(NID_LED_TX_SCROLL).unwrap().role, Role::ScrollArea);
        assert_ne!(t_led.find(NID_LED_TX_SCROLL).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(t_led.find(NID_LED_TX_ROW_BASE).unwrap().parent_id, NID_LED_TX_SCROLL);

        let cnt_before = doc.transactions.len();
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_ADD_TX, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.transactions.len(), cnt_before + 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_INSP_PAYEE, SemanticAction::SetValue("RustConf Ticket")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_INSP_AMT, SemanticAction::SetValue("350.00")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_INSP_REC, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(doc.selected_tx().unwrap().payee, "RustConf Ticket");
        assert_eq!(doc.selected_tx().unwrap().amount_cents, 35_000);
        assert!(doc.selected_tx().unwrap().reconciled);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_SEARCH, SemanticAction::SetValue("RustConf")), SemanticOutcome::Ok);
        assert_eq!(doc.filtered_tx_indices().len(), 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_TX_REC_BASE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.selected_tx().unwrap().reconciled);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_DEL_TX, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_RESET_FLT, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Tab 3: Subscriptions & Recurring
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.tab, ViewTab::Recurring);
        let (n3, i3) = assert_tree_strict_invariants(&doc);
        assert_eq!((n3, i3), (59, 58));
        let t_rec = build_semantic_tree(&doc);
        assert_eq!(t_rec.find(NID_REC_BILL_SCROLL).unwrap().role, Role::ScrollArea);
        assert_ne!(t_rec.find(NID_REC_BILL_SCROLL).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(t_rec.find(NID_REC_ROW_BASE).unwrap().parent_id, NID_REC_BILL_SCROLL);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REC_POST_ALL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.recurring_due_summary().0, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REC_RESET_CYCLE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.recurring_due_summary().0, 5); // 5 active bills now unposted
    }

    #[test]
    fn hit_testing_matches_every_interactive_semantic_rect_center() {
        let mut doc = LedgerDocument::new();
        for tab in ViewTab::ALL {
            doc.set_tab(tab);
            let tree = build_semantic_tree(&doc);
            for node in tree.nodes() {
                if (node.states & ST_INTERACTIVE) == 0 {
                    continue;
                }
                if node.id == NID_APP_CTL
                    || matches!(node.role, Role::ScrollArea | Role::Canvas)
                {
                    continue;
                }
                let cx = (node.rect.left + node.rect.right) / 2;
                let cy = (node.rect.top + node.rect.bottom) / 2;
                assert!(
                    crate::layout::hit_ui(cx, cy, &doc).is_some(),
                    "tab {:?} interactive node #{} '{}' center ({cx},{cy}) must hit a UiTarget",
                    tab,
                    node.id,
                    node.label
                );
            }
        }
    }

    #[test]
    fn semantic_v3_commands_setvalue_fallback_scroll_and_adjust() {
        let mut fs = MemoryFs::new();
        let mut doc = LedgerDocument::new();

        // 1. Adjust & SetValue on Budget Envelope Slider (`Role::Slider`) + Chart Canvas (`Role::Canvas`)
        let food_before = doc.envelopes[1].budgeted_cents;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OV_ENV_BASE + 1, SemanticAction::Adjust("+100")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.envelopes[1].budgeted_cents, food_before + 10_000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OV_ENV_BASE + 1, SemanticAction::SetValue("800.00")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.envelopes[1].budgeted_cents, 80_000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OV_CHART_CANVAS, SemanticAction::Command("bars")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.chart_mode, ChartMode::Bars);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OV_CHART_CANVAS, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );

        // 2. NID_APP_CTL Command + SetValue fallback across accounts/tx/budgets/categories/bills/reports/exports/meta
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("currency eur")), SemanticOutcome::Ok);
        assert_eq!(doc.currency, Currency::Eur);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("currency usd")), SemanticOutcome::Ok);
        assert_eq!(doc.currency, Currency::Usd);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("chart donut")), SemanticOutcome::Ok);
        assert_eq!(doc.chart_mode, ChartMode::Donut);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("account.balances")), SemanticOutcome::Ok);
        assert!(doc.status.contains("Accounts:"));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("account.filter checking")), SemanticOutcome::Ok);
        assert_eq!(doc.filter.account_id, Some(ACCT_CHECKING));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("category.filter food")), SemanticOutcome::Ok);
        assert_eq!(doc.filter.category, Some(Category::Food));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.filter.reset")), SemanticOutcome::Ok);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("budget.set cloud 600.00")), SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[2].budgeted_cents, 60_000);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("budget.adjust cloud +50")), SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[2].budgeted_cents, 65_000);

        // Transaction commands + ScrollArea scrolling
        let tx_count0 = doc.transactions.len();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command(
                    "tx.add payee=\"Cloud GPU\" amount=199.50 type=expense category=cloud account=business"
                )
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.transactions.len(), tx_count0 + 1);
        assert_eq!(doc.selected_tx().unwrap().payee, "Cloud GPU");
        assert_eq!(doc.selected_tx().unwrap().amount_cents, 19_950);
        assert_eq!(doc.selected_tx().unwrap().account_id, ACCT_BUSINESS);
        assert!(doc.compute_trial_balance().balanced);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("tx.edit memo=\"A100 node\" date=2026-12-23")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_tx().unwrap().memo, "A100 node");
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.reconcile on")), SemanticOutcome::Ok);
        assert!(doc.selected_tx().unwrap().reconciled);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LED_TX_SCROLL, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert!(doc.tx_scroll > 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.scroll top")), SemanticOutcome::Ok);
        assert_eq!(doc.tx_scroll, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.search \"Cloud GPU\"")), SemanticOutcome::Ok);
        assert_eq!(doc.filtered_tx_indices().len(), 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.filter type=expense unreconciled=off")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.filter.reset")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.duplicate")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tx.delete")), SemanticOutcome::Ok);

        // Recurring bill commands + ScrollArea
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tab recurring")), SemanticOutcome::Ok);
        for i in 0..4 {
            let cmd = alloc::format!("bill.add name=\"SaaS #{i}\" amount=19.00 day=15 category=subs");
            assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(&cmd)), SemanticOutcome::Ok);
        }
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REC_BILL_SCROLL, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert!(doc.bill_scroll > 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.scroll top")), SemanticOutcome::Ok);
        assert_eq!(doc.bill_scroll, 0);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.toggle active")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.toggle active")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.post selected")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.post all")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.reset_cycle")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bill.delete")), SemanticOutcome::Ok);

        // Reports, exports, undo/redo, meta commands
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("report.summary")), SemanticOutcome::Ok);
        assert!(doc.status.contains("Dr=Cr OK"));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("report.trial_balance")), SemanticOutcome::Ok);
        assert!(doc.status.contains("BALANCED"));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("report.trend Dec")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.csv")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export.pdf")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("import.bank")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("redo")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")), SemanticOutcome::Ok);
        assert!(doc.status.contains("report.trial_balance"));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")), SemanticOutcome::Ok);
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("demo")), SemanticOutcome::Ok);
        assert!(doc.compute_trial_balance().balanced);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "tab bogus", "currency btc", "budget.set nope 10", "tx.scroll sideways", "report.trend 99"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        assert_tree_strict_invariants(&doc);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut doc = LedgerDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty());
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("ledgerbook");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("budget.set food 750.00")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.envelopes[1].budgeted_cents, 75_000);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "LedgerBook Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = LedgerDocument::new();
        let json = schema_json(&doc);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
        assert!(json.contains("\"app_id\":\"ledgerbook\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {} in schema_json", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&LedgerDocument::new())"
        );
    }

    #[test]
    fn qif_and_csv_import_through_memory_fs_preserves_trial_balance() {
        let mut fs = MemoryFs::new();
        fs.insert_file(
            "/home/bank_import.qif",
            b"!Type:CCard\nD12/23/2026\nT-74.20\nPWhole Foods Market\nLFood\nC*\n^\n",
        );
        let mut doc = LedgerDocument::new();
        let before_cc = doc.account_balance_cents(ACCT_CREDIT);
        let added = doc.import_bank_from_fs(&fs).expect("QIF fs import");
        assert_eq!(added, 1);
        assert_eq!(doc.account_balance_cents(ACCT_CREDIT), before_cc - 7_420);
        assert!(doc.compute_trial_balance().balanced);

        // Also test recurring bill add, edit, single post, and delete
        doc.set_tab(ViewTab::Recurring);
        let bid = doc.add_recurring_bill();
        doc.select_bill(bid);
        assert!(doc.apply_bill_amount_str("55.00"));
        assert!(doc.apply_bill_day_str("20"));
        assert!(doc.post_single_bill(bid));
        assert!(doc.compute_trial_balance().balanced);
        assert!(doc.delete_selected_bill());
    }
}
