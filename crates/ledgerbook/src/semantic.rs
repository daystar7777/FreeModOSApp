//! LedgerBook — OS-Native Semantic UI tree builder (`<= 96` nodes, `35-80` interactive controls
//! with strictly non-overlapping `Rect`s across all 3 views) and `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{LedgerDocument, MAX_VISIBLE_BILL_ROWS, MAX_VISIBLE_TX_ROWS};
use crate::layout::{self, STATUS_RECT};
use crate::model::{
    format_money, format_money_signed, Category, ChartMode, Currency, FocusField, TxType, ViewTab,
    ACCOUNT_COUNT, ENVELOPE_COUNT, TREND_MONTHS,
};

// Stable unique non-zero semantic node IDs
pub const NID_TAB_BASE: u32 = 10; // 10..=12 (Overview, Ledger, Recurring)
pub const NID_CUR_BASE: u32 = 14; // 14..=16 (USD, KRW, EUR)
pub const NID_UNDO: u32 = 18;
pub const NID_REDO: u32 = 19;
pub const NID_SAVE_JSON: u32 = 20;
pub const NID_LOAD_JSON: u32 = 21;
pub const NID_EXPORT_CSV: u32 = 22;
pub const NID_IMPORT_BANK: u32 = 23;
pub const NID_EXPORT_PDF: u32 = 24;
pub const NID_RELOAD_DEMO: u32 = 25;

// Tab 1: Overview & Budget
pub const NID_OV_KPI_BASE: u32 = 30; // 30..=33
pub const NID_OV_QUICK_ADD: u32 = 34;
pub const NID_OV_ENV_BASE: u32 = 35; // 35..=40 (6 envelopes)
pub const NID_OV_ENV_DEC_BASE: u32 = 42; // 42..=47 (-$50)
pub const NID_OV_ENV_INC_BASE: u32 = 48; // 48..=53 (+$50)
pub const NID_OV_ACCT_BASE: u32 = 54; // 54..=57 (4 accounts)
pub const NID_OV_CHART_TOGGLE: u32 = 58;
pub const NID_OV_CAT_BASE: u32 = 60; // 60..=65 (6 categories)
pub const NID_OV_TREND_BASE: u32 = 66; // 66..=71 (6 months)
pub const NID_OV_QUICK_ACT_BASE: u32 = 72; // 72..=75 (4 quick actions)

// Tab 2: Transactions Ledger
pub const NID_LED_SEARCH: u32 = 100;
pub const NID_LED_ACCT_FLT_BASE: u32 = 101; // 101..=105
pub const NID_LED_TYPE_FLT_BASE: u32 = 106; // 106..=109
pub const NID_LED_ADD_TX: u32 = 110;
pub const NID_LED_DUP_TX: u32 = 111;
pub const NID_LED_DEL_TX: u32 = 112;
pub const NID_LED_RESET_FLT: u32 = 113;
pub const NID_LED_CAT_FLT_BASE: u32 = 114; // 114..=121
pub const NID_LED_UNREC_TOGGLE: u32 = 122;
pub const NID_LED_SCROLL_UP: u32 = 123;
pub const NID_LED_SCROLL_DN: u32 = 124;
pub const NID_LED_SUMMARY_LBL: u32 = 125;
pub const NID_LED_TX_ROW_BASE: u32 = 130; // 130..=139
pub const NID_LED_TX_REC_BASE: u32 = 140; // 140..=149
pub const NID_LED_INSP_DATE: u32 = 150;
pub const NID_LED_INSP_AMT: u32 = 151;
pub const NID_LED_INSP_PAYEE: u32 = 152;
pub const NID_LED_INSP_MEMO: u32 = 153;
pub const NID_LED_INSP_TYPE_BASE: u32 = 154; // 154..=156
pub const NID_LED_INSP_ACCT_BASE: u32 = 158; // 158..=161
pub const NID_LED_INSP_CAT: u32 = 162;
pub const NID_LED_INSP_DEST: u32 = 163;
pub const NID_LED_INSP_REC: u32 = 164;

// Tab 3: Subscriptions & Recurring
pub const NID_REC_KPI_BASE: u32 = 200; // 200..=202
pub const NID_REC_POST_ALL: u32 = 203;
pub const NID_REC_RESET_CYCLE: u32 = 204;
pub const NID_REC_ADD_BILL: u32 = 205;
pub const NID_REC_DEL_BILL: u32 = 206;
pub const NID_REC_SCROLL_UP: u32 = 207;
pub const NID_REC_SCROLL_DN: u32 = 208;
pub const NID_REC_ROW_BASE: u32 = 210; // 210..=217
pub const NID_REC_ACTIVE_BASE: u32 = 220; // 220..=227
pub const NID_REC_POST1_BASE: u32 = 230; // 230..=237
pub const NID_REC_INSP_NAME: u32 = 240;
pub const NID_REC_INSP_AMT: u32 = 241;
pub const NID_REC_INSP_DAY: u32 = 242;
pub const NID_REC_INSP_ACCT_BASE: u32 = 244; // 244..=247
pub const NID_REC_INSP_CAT_BASE: u32 = 248; // 248..=253
pub const NID_REC_INSP_ACTIVE: u32 = 254;
pub const NID_REC_INSP_POSTED: u32 = 255;

pub const NID_STATUS: u32 = 300;

/// Build the bounded (`<= 96` nodes, `35..=80` interactive controls, zero overlap) semantic tree.
pub fn build_semantic_tree(doc: &LedgerDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let cur = doc.currency;

    // 1. Persistent Top Toolbar (14 interactive controls)
    let tab_labels = [
        String::from("1. Overview & Budget"),
        format!("2. Ledger ({})", doc.transactions.len()),
        format!("3. Recurring ({})", doc.recurring.len()),
    ];
    for (i, lbl) in tab_labels.iter().enumerate() {
        tree.tab(
            NID_TAB_BASE + i as u32,
            layout::tab_rect(i),
            lbl,
            doc.tab.index() == i,
            false,
        );
    }
    for (i, c) in Currency::ALL.iter().copied().enumerate() {
        tree.button(
            NID_CUR_BASE + i as u32,
            layout::currency_rect(i),
            &format!("Currency: {}", c.button_label()),
            true,
            doc.currency == c,
        );
    }
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SAVE_JSON, layout::save_rect(), "Save .ledger.json (Ctrl+S)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_rect(), "Load .ledger.json", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Bank CSV", true, false);
    tree.button(NID_IMPORT_BANK, layout::import_bank_rect(), "Import Bank CSV/OFX/QIF", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Statement PDF", true, false);
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Reload Dec 2026 Demo", true, false);

    match doc.tab {
        ViewTab::Overview => build_overview_nodes(doc, cur, &mut tree),
        ViewTab::Ledger => build_ledger_nodes(doc, cur, &mut tree),
        ViewTab::Recurring => build_recurring_nodes(doc, cur, &mut tree),
    }

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);
    tree
}

fn build_overview_nodes(doc: &LedgerDocument, cur: Currency, tree: &mut SemanticTree) {
    let m = doc.compute_metrics();

    // 4 KPI Cards
    let kpis = [
        ("Net Worth", format_money(m.net_worth_cents, cur)),
        ("Monthly Income", format_money_signed(m.monthly_income_cents, cur)),
        ("Monthly Expense", format_money(-m.monthly_expense_cents, cur)),
        ("Savings Rate", format!("{}% (Ready {})", m.savings_rate_pct, format_money(m.ready_to_assign_cents, cur))),
    ];
    for (i, (lbl, val)) in kpis.iter().enumerate() {
        tree.list_item(
            NID_OV_KPI_BASE + i as u32,
            layout::ov_kpi_rect(i),
            lbl,
            val,
            false,
        );
    }

    // Budget Envelopes (1 quick add + 6 * 3 = 19 interactive)
    tree.button(NID_OV_QUICK_ADD, layout::ov_env_quick_add_rect(), "Add New Transaction", true, false);
    for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
        let state_tag = if env.over_budget {
            format!("OVER +{}", format_money(-env.remaining_cents, cur))
        } else {
            format!("{}% ({} left)", env.fill_pct, format_money(env.remaining_cents, cur))
        };
        let val = format!(
            "{} / {} | {}",
            format_money(env.spent_cents, cur),
            format_money(env.budgeted_cents, cur),
            state_tag
        );
        tree.list_item(
            NID_OV_ENV_BASE + i as u32,
            layout::ov_env_row_rect(i),
            &format!("Envelope: {}", env.category.name()),
            &val,
            doc.selected_envelope == i,
        );
        tree.button(
            NID_OV_ENV_DEC_BASE + i as u32,
            layout::ov_env_dec_rect(i),
            &format!("Decrease {} Budget (-$50)", env.category.name()),
            env.budgeted_cents >= 5_000,
            false,
        );
        tree.button(
            NID_OV_ENV_INC_BASE + i as u32,
            layout::ov_env_inc_rect(i),
            &format!("Increase {} Budget (+$50)", env.category.name()),
            true,
            false,
        );
    }

    // 4 Accounts
    for (i, acct) in doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
        let bal = m.account_balances.get(i).copied().unwrap_or(acct.opening_cents);
        tree.list_item(
            NID_OV_ACCT_BASE + i as u32,
            layout::ov_account_card_rect(i),
            &format!("Account: {}", acct.name),
            &format!("{} ({})", format_money(bal, cur), acct.kind.short()),
            false,
        );
    }

    // Category Breakdown Toggle + 6 Category Items
    let mode_lbl = match doc.chart_mode {
        ChartMode::Donut => "Chart Mode: Donut (Switch to Bars)",
        ChartMode::Bars => "Chart Mode: Bars (Switch to Donut)",
    };
    tree.button(NID_OV_CHART_TOGGLE, layout::ov_chart_toggle_rect(), mode_lbl, true, false);
    let total_env_spent: i64 = m.envelopes.iter().map(|e| e.spent_cents).sum();
    for (i, env) in m.envelopes.iter().take(ENVELOPE_COUNT).enumerate() {
        let share = crate::model::pct_i32(env.spent_cents, total_env_spent);
        tree.list_item(
            NID_OV_CAT_BASE + i as u32,
            layout::ov_cat_row_rect(i),
            &format!("Breakdown: {}", env.category.name()),
            &format!("{} ({}%)", format_money(env.spent_cents, cur), share),
            doc.selected_envelope == i,
        );
    }

    // 6-Month Trend Columns
    for (i, mt) in m.trend.iter().take(TREND_MONTHS).enumerate() {
        let val = format!(
            "Inc {} / Exp {}",
            format_money(mt.income_cents, cur),
            format_money(mt.expense_cents, cur)
        );
        tree.list_item(
            NID_OV_TREND_BASE + i as u32,
            layout::ov_trend_month_rect(i),
            &format!("Trend Month: {}", mt.label),
            &val,
            doc.selected_trend_month == i,
        );
    }

    // 4 Quick Action Buttons
    let (due_n, _) = doc.recurring_due_summary();
    let quick_labels = [
        String::from("Quick: Add Transaction"),
        format!("Quick: Post Due Bills ({due_n})"),
        String::from("Quick: Export Monthly PDF"),
        String::from("Quick: Review Unreconciled"),
    ];
    for (i, lbl) in quick_labels.iter().enumerate() {
        tree.button(NID_OV_QUICK_ACT_BASE + i as u32, layout::ov_quick_action_rect(i), lbl, true, false);
    }
}

fn build_ledger_nodes(doc: &LedgerDocument, cur: Currency, tree: &mut SemanticTree) {
    // Filter Row 1 (14 interactive)
    tree.textbox(
        NID_LED_SEARCH,
        layout::led_search_rect(),
        "Search Transactions",
        &doc.filter.search,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_LED_ACCT_FLT_BASE,
        layout::led_acct_filter_rect(0),
        "Account Filter: All",
        true,
        doc.filter.account_id.is_none(),
    );
    for (i, a) in doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
        tree.button(
            NID_LED_ACCT_FLT_BASE + 1 + i as u32,
            layout::led_acct_filter_rect(i + 1),
            &format!("Account Filter: {}", a.name),
            true,
            doc.filter.account_id == Some(a.id),
        );
    }
    tree.button(
        NID_LED_TYPE_FLT_BASE,
        layout::led_type_filter_rect(0),
        "Type Filter: All",
        true,
        doc.filter.tx_type.is_none(),
    );
    for (i, t) in TxType::ALL.iter().copied().enumerate() {
        tree.button(
            NID_LED_TYPE_FLT_BASE + 1 + i as u32,
            layout::led_type_filter_rect(i + 1),
            &format!("Type Filter: {}", t.label()),
            true,
            doc.filter.tx_type == Some(t),
        );
    }
    tree.button(NID_LED_ADD_TX, layout::led_add_tx_rect(), "Add Transaction (Ctrl+N)", true, false);
    tree.button(NID_LED_DUP_TX, layout::led_dup_tx_rect(), "Duplicate Transaction", doc.selected_tx().is_some(), false);
    tree.button(NID_LED_DEL_TX, layout::led_del_tx_rect(), "Delete Transaction", doc.selected_tx().is_some(), false);
    tree.button(NID_LED_RESET_FLT, layout::led_reset_flt_rect(), "Reset Ledger Filters", true, false);

    // Filter Row 2 (11 interactive + 1 label)
    tree.button(
        NID_LED_CAT_FLT_BASE,
        layout::led_cat_filter_rect(0),
        "Category Filter: All",
        true,
        doc.filter.category.is_none(),
    );
    for (i, cat) in Category::ALL.iter().copied().enumerate() {
        tree.button(
            NID_LED_CAT_FLT_BASE + 1 + i as u32,
            layout::led_cat_filter_rect(i + 1),
            &format!("Category Filter: {}", cat.name()),
            true,
            doc.filter.category == Some(cat),
        );
    }
    tree.checkbox(
        NID_LED_UNREC_TOGGLE,
        layout::led_unrec_toggle_rect(),
        "Filter Unreconciled Only",
        doc.filter.unreconciled_only,
        true,
    );
    let total_filtered = doc.filtered_tx_indices().len();
    tree.button(NID_LED_SCROLL_UP, layout::led_scroll_up_rect(), "Scroll Ledger Up", doc.tx_scroll > 0, false);
    tree.button(
        NID_LED_SCROLL_DN,
        layout::led_scroll_dn_rect(),
        "Scroll Ledger Down",
        doc.tx_scroll + MAX_VISIBLE_TX_ROWS < total_filtered,
        false,
    );
    let tb = doc.compute_trial_balance();
    tree.label_val(
        NID_LED_SUMMARY_LBL,
        layout::led_summary_label_rect(),
        "Ledger Summary",
        &format!(
            "{}/{} shown | Dr=Cr {}",
            total_filtered,
            doc.transactions.len(),
            if tb.balanced { "OK" } else { "ERR" }
        ),
    );

    // Visible Register Rows (up to 10 * 2 = 20 interactive)
    let vis = doc.visible_tx_indices();
    for (slot, &ti) in vis.iter().enumerate() {
        let tx = &doc.transactions[ti];
        let signed = match tx.tx_type {
            TxType::Expense => -tx.amount_cents,
            TxType::Income | TxType::Transfer => tx.amount_cents,
        };
        let val = format!(
            "{} | {} | {}",
            tx.date,
            tx.category.short(),
            format_money_signed(signed, cur)
        );
        tree.list_item(
            NID_LED_TX_ROW_BASE + slot as u32,
            layout::led_tx_row_rect(slot),
            &format!("Tx #{}: {}", tx.id, tx.payee),
            &val,
            doc.selected_tx_id == Some(tx.id),
        );
        tree.checkbox(
            NID_LED_TX_REC_BASE + slot as u32,
            layout::led_tx_rec_rect(slot),
            &format!("Reconcile Tx #{}", tx.id),
            tx.reconciled,
            true,
        );
    }

    // Right Double-Entry Inspector (14 interactive)
    let (date_v, payee_v, memo_v, cur_ty, cur_acct, cur_cat, cur_dest, cur_rec, has_tx) =
        if let Some(tx) = doc.selected_tx() {
            (
                tx.date.as_str(),
                tx.payee.as_str(),
                tx.memo.as_str(),
                tx.tx_type,
                tx.account_id,
                tx.category,
                tx.transfer_to_id,
                tx.reconciled,
                true,
            )
        } else {
            ("", "", "", TxType::Expense, 0, Category::Food, 0, false, false)
        };

    tree.textbox(NID_LED_INSP_DATE, layout::led_insp_date_rect(), "Transaction Date", date_v, doc.focus == FocusField::TxDate);
    tree.textbox(NID_LED_INSP_AMT, layout::led_insp_amt_rect(), "Transaction Amount", &doc.tx_amount_buf, doc.focus == FocusField::TxAmount);
    tree.textbox(NID_LED_INSP_PAYEE, layout::led_insp_payee_rect(), "Transaction Payee", payee_v, doc.focus == FocusField::TxPayee);
    tree.textbox(NID_LED_INSP_MEMO, layout::led_insp_memo_rect(), "Transaction Memo", memo_v, doc.focus == FocusField::TxMemo);

    for (i, ty) in TxType::ALL.iter().copied().enumerate() {
        tree.button(
            NID_LED_INSP_TYPE_BASE + i as u32,
            layout::led_insp_type_rect(i),
            &format!("Set Type: {}", ty.label()),
            has_tx,
            has_tx && cur_ty == ty,
        );
    }
    for (i, a) in doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
        tree.button(
            NID_LED_INSP_ACCT_BASE + i as u32,
            layout::led_insp_acct_rect(i),
            &format!("Set Account: {}", a.name),
            has_tx,
            has_tx && cur_acct == a.id,
        );
    }
    tree.button(
        NID_LED_INSP_CAT,
        layout::led_insp_cat_rect(),
        &format!("Category: {} (Cycle)", cur_cat.name()),
        has_tx,
        false,
    );
    tree.button(
        NID_LED_INSP_DEST,
        layout::led_insp_dest_rect(),
        &format!("Transfer To: {}", doc.account_short(cur_dest)),
        has_tx,
        has_tx && cur_ty == TxType::Transfer,
    );
    tree.checkbox(
        NID_LED_INSP_REC,
        layout::led_insp_rec_rect(),
        "Transaction Reconciled",
        cur_rec,
        has_tx,
    );
}

fn build_recurring_nodes(doc: &LedgerDocument, cur: Currency, tree: &mut SemanticTree) {
    let monthly = doc.recurring_monthly_burn_cents();
    let annual = monthly.saturating_mul(12);
    let (due_cnt, due_total) = doc.recurring_due_summary();

    // 3 KPI Summary Cards + 4 Action Buttons
    tree.list_item(NID_REC_KPI_BASE, layout::rec_kpi_rect(0), "Monthly Recurring Burn", &format_money(monthly, cur), false);
    tree.list_item(NID_REC_KPI_BASE + 1, layout::rec_kpi_rect(1), "Annualized Burn", &format_money(annual, cur), false);
    tree.list_item(
        NID_REC_KPI_BASE + 2,
        layout::rec_kpi_rect(2),
        "Due This Month",
        &format!("{due_cnt} bills ({})", format_money(due_total, cur)),
        false,
    );

    tree.button(
        NID_REC_POST_ALL,
        layout::rec_post_all_rect(),
        &format!("Post Due Bills ({due_cnt})"),
        due_cnt > 0,
        false,
    );
    tree.button(NID_REC_RESET_CYCLE, layout::rec_reset_cycle_rect(), "Reset Monthly Cycle", true, false);
    tree.button(NID_REC_ADD_BILL, layout::rec_add_bill_rect(), "Add Recurring Bill", true, false);
    tree.button(NID_REC_DEL_BILL, layout::rec_del_bill_rect(), "Delete Selected Bill", doc.selected_bill().is_some(), false);

    // Scroll + Visible Bill Rows
    tree.button(NID_REC_SCROLL_UP, layout::rec_scroll_up_rect(), "Scroll Bills Up", doc.bill_scroll > 0, false);
    tree.button(
        NID_REC_SCROLL_DN,
        layout::rec_scroll_dn_rect(),
        "Scroll Bills Down",
        doc.bill_scroll + MAX_VISIBLE_BILL_ROWS < doc.recurring.len(),
        false,
    );

    let vis = doc.visible_bill_indices();
    for (slot, &bi) in vis.iter().enumerate() {
        let b = &doc.recurring[bi];
        let state = if !b.active {
            "PAUSED"
        } else if b.posted_this_month {
            "POSTED"
        } else {
            "DUE"
        };
        let val = format!(
            "Day {:02} | {} | {} | {}",
            b.due_day,
            b.category.short(),
            format_money(b.amount_cents, cur),
            state
        );
        tree.list_item(
            NID_REC_ROW_BASE + slot as u32,
            layout::rec_bill_row_rect(slot),
            &format!("Bill: {}", b.name),
            &val,
            doc.selected_bill_id == Some(b.id),
        );
        tree.checkbox(
            NID_REC_ACTIVE_BASE + slot as u32,
            layout::rec_bill_active_rect(slot),
            &format!("Active: {}", b.name),
            b.active,
            true,
        );
        tree.button(
            NID_REC_POST1_BASE + slot as u32,
            layout::rec_bill_post1_rect(slot),
            &format!("Post Bill: {}", b.name),
            b.active && !b.posted_this_month,
            b.posted_this_month,
        );
    }

    // Right Recurring Inspector (15 interactive)
    let (b_name, b_acct, b_cat, b_active, b_posted, has_bill) = if let Some(b) = doc.selected_bill() {
        (b.name.as_str(), b.account_id, b.category, b.active, b.posted_this_month, true)
    } else {
        ("", 0, Category::Subscriptions, false, false, false)
    };

    tree.textbox(NID_REC_INSP_NAME, layout::rec_insp_name_rect(), "Bill Name", b_name, doc.focus == FocusField::BillName);
    tree.textbox(NID_REC_INSP_AMT, layout::rec_insp_amt_rect(), "Bill Amount", &doc.bill_amount_buf, doc.focus == FocusField::BillAmount);
    tree.textbox(NID_REC_INSP_DAY, layout::rec_insp_day_rect(), "Bill Due Day", &doc.bill_day_buf, doc.focus == FocusField::BillDay);

    for (i, a) in doc.accounts.iter().take(ACCOUNT_COUNT).enumerate() {
        tree.button(
            NID_REC_INSP_ACCT_BASE + i as u32,
            layout::rec_insp_acct_rect(i),
            &format!("Bill Account: {}", a.name),
            has_bill,
            has_bill && b_acct == a.id,
        );
    }
    for (i, cat) in Category::ENVELOPES.iter().copied().enumerate() {
        tree.button(
            NID_REC_INSP_CAT_BASE + i as u32,
            layout::rec_insp_cat_rect(i),
            &format!("Bill Category: {}", cat.name()),
            has_bill,
            has_bill && b_cat == cat,
        );
    }
    tree.checkbox(NID_REC_INSP_ACTIVE, layout::rec_insp_active_rect(), "Bill Active", b_active, has_bill);
    tree.checkbox(NID_REC_INSP_POSTED, layout::rec_insp_posted_rect(), "Posted This Month", b_posted, has_bill);
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `LedgerDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut LedgerDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke | SemanticAction::Select);

    // 1. Persistent Toolbar
    if (NID_TAB_BASE..NID_TAB_BASE + 3).contains(&node_id) {
        if is_click {
            let idx = (node_id - NID_TAB_BASE) as usize;
            doc.set_tab(ViewTab::from_index(idx));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if (NID_CUR_BASE..NID_CUR_BASE + 3).contains(&node_id) {
        if is_click {
            let idx = (node_id - NID_CUR_BASE) as usize;
            doc.set_currency(Currency::from_index(idx));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_UNDO if is_click => { doc.undo(); return SemanticOutcome::Ok; }
        NID_REDO if is_click => { doc.redo(); return SemanticOutcome::Ok; }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs(fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_IMPORT_BANK if is_click => {
            if let Err(e) = doc.import_bank_from_fs(fs) {
                doc.status = format!("Import: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            return SemanticOutcome::Ok;
        }
        _ => {}
    }

    // 2. View-specific actions
    match doc.tab {
        ViewTab::Overview => handle_overview_act(doc, fs, node_id, action, is_click),
        ViewTab::Ledger => handle_ledger_act(doc, node_id, action, is_click, is_toggle),
        ViewTab::Recurring => handle_recurring_act(doc, node_id, action, is_click, is_toggle),
    }
}

fn handle_overview_act(
    doc: &mut LedgerDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    _action: SemanticAction<'_>,
    is_click: bool,
) -> SemanticOutcome {
    if !is_click {
        return SemanticOutcome::Unsupported;
    }
    if (NID_OV_KPI_BASE..NID_OV_KPI_BASE + 4).contains(&node_id) {
        match node_id - NID_OV_KPI_BASE {
            0 => doc.jump_to_ledger_filtered(None, None, None, false),
            1 => doc.jump_to_ledger_filtered(None, None, Some(TxType::Income), false),
            2 => doc.jump_to_ledger_filtered(None, None, Some(TxType::Expense), false),
            _ => doc.set_tab(ViewTab::Recurring),
        }
        return SemanticOutcome::Ok;
    }
    if node_id == NID_OV_QUICK_ADD {
        doc.add_transaction();
        return SemanticOutcome::Ok;
    }
    if (NID_OV_ENV_BASE..NID_OV_ENV_BASE + ENVELOPE_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_ENV_BASE) as usize;
        if i < doc.envelopes.len() {
            doc.selected_envelope = i;
            let cat = doc.envelopes[i].category;
            doc.status = format!("Selected {} envelope", cat.name());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }
    if (NID_OV_ENV_DEC_BASE..NID_OV_ENV_DEC_BASE + ENVELOPE_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_ENV_DEC_BASE) as usize;
        doc.adjust_envelope_budget(i, -5_000);
        return SemanticOutcome::Ok;
    }
    if (NID_OV_ENV_INC_BASE..NID_OV_ENV_INC_BASE + ENVELOPE_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_ENV_INC_BASE) as usize;
        doc.adjust_envelope_budget(i, 5_000);
        return SemanticOutcome::Ok;
    }
    if (NID_OV_ACCT_BASE..NID_OV_ACCT_BASE + ACCOUNT_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_ACCT_BASE) as usize;
        if let Some(a) = doc.accounts.get(i) {
            let aid = a.id;
            let name = a.name.clone();
            doc.jump_to_ledger_filtered(Some(aid), None, None, false);
            doc.status = format!("Filtered ledger to {name}");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }
    if node_id == NID_OV_CHART_TOGGLE {
        doc.toggle_chart_mode();
        return SemanticOutcome::Ok;
    }
    if (NID_OV_CAT_BASE..NID_OV_CAT_BASE + ENVELOPE_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_CAT_BASE) as usize;
        let cat = Category::from_envelope_index(i);
        doc.selected_envelope = i;
        doc.jump_to_ledger_filtered(None, Some(cat), None, false);
        doc.status = format!("Filtered ledger to {} category", cat.name());
        return SemanticOutcome::Ok;
    }
    if (NID_OV_TREND_BASE..NID_OV_TREND_BASE + TREND_MONTHS as u32).contains(&node_id) {
        let i = (node_id - NID_OV_TREND_BASE) as usize;
        doc.selected_trend_month = i;
        let m = doc.compute_metrics();
        if let Some(mt) = m.trend.get(i) {
            let net = mt.income_cents - mt.expense_cents;
            doc.status = format!(
                "{}: Income {} | Expense {} | Net {}",
                mt.label,
                format_money(mt.income_cents, doc.currency),
                format_money(mt.expense_cents, doc.currency),
                format_money_signed(net, doc.currency)
            );
        }
        return SemanticOutcome::Ok;
    }
    if (NID_OV_QUICK_ACT_BASE..NID_OV_QUICK_ACT_BASE + 4).contains(&node_id) {
        match node_id - NID_OV_QUICK_ACT_BASE {
            0 => { doc.add_transaction(); }
            1 => { doc.post_due_bills(); }
            2 => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF export failed: {e}");
                }
            }
            _ => doc.jump_to_ledger_filtered(None, None, None, true),
        }
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::NotFound
}

fn handle_ledger_act(
    doc: &mut LedgerDocument,
    node_id: u32,
    action: SemanticAction<'_>,
    is_click: bool,
    is_toggle: bool,
) -> SemanticOutcome {
    match node_id {
        NID_LED_SEARCH => match action {
            SemanticAction::SetValue(v) => {
                doc.filter.search = String::from(v.trim());
                doc.tx_scroll = 0;
                doc.ensure_visible_tx_selection();
                doc.sync_editor_buffers();
                doc.status = format!("Search filter: '{}'", doc.filter.search);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_ADD_TX if is_click => { doc.add_transaction(); SemanticOutcome::Ok }
        NID_LED_DUP_TX if is_click => { doc.duplicate_selected_tx(); SemanticOutcome::Ok }
        NID_LED_DEL_TX if is_click => { doc.delete_selected_tx(); SemanticOutcome::Ok }
        NID_LED_RESET_FLT if is_click => { doc.reset_filters(); SemanticOutcome::Ok }
        NID_LED_UNREC_TOGGLE if is_toggle => {
            doc.filter.unreconciled_only = !doc.filter.unreconciled_only;
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            doc.status = if doc.filter.unreconciled_only {
                String::from("Showing unreconciled transactions only")
            } else {
                String::from("Showing all reconciliation states")
            };
            SemanticOutcome::Ok
        }
        NID_LED_SCROLL_UP if is_click => { doc.scroll_tx(-2); SemanticOutcome::Ok }
        NID_LED_SCROLL_DN if is_click => { doc.scroll_tx(2); SemanticOutcome::Ok }
        NID_LED_INSP_DATE => match action {
            SemanticAction::SetValue(v) => {
                if doc.selected_tx().is_some() {
                    doc.push_undo();
                    if let Some(tx) = doc.selected_tx_mut() {
                        tx.date = String::from(v.trim());
                    }
                    doc.status = format!("Updated date -> {}", v.trim());
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TxDate;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_INSP_AMT => match action {
            SemanticAction::SetValue(v) => {
                if doc.apply_tx_amount_str(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TxAmount;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_INSP_PAYEE => match action {
            SemanticAction::SetValue(v) => {
                if doc.selected_tx().is_some() {
                    doc.push_undo();
                    if let Some(tx) = doc.selected_tx_mut() {
                        tx.payee = String::from(v.trim());
                    }
                    doc.status = format!("Updated payee -> {}", v.trim());
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TxPayee;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_INSP_MEMO => match action {
            SemanticAction::SetValue(v) => {
                if doc.selected_tx().is_some() {
                    doc.push_undo();
                    if let Some(tx) = doc.selected_tx_mut() {
                        tx.memo = String::from(v.trim());
                    }
                    doc.status = String::from("Updated transaction memo");
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TxMemo;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_INSP_CAT if is_click => { doc.cycle_selected_tx_category(); SemanticOutcome::Ok }
        NID_LED_INSP_DEST if is_click => { doc.cycle_selected_tx_transfer_dest(); SemanticOutcome::Ok }
        NID_LED_INSP_REC if is_toggle => {
            if let Some(id) = doc.selected_tx_id {
                doc.toggle_tx_reconcile(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_LED_ACCT_FLT_BASE..NID_LED_ACCT_FLT_BASE + 5).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_ACCT_FLT_BASE) as usize;
            doc.filter.account_id = if idx == 0 {
                None
            } else {
                doc.accounts.get(idx - 1).map(|a| a.id)
            };
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            SemanticOutcome::Ok
        }
        _ if (NID_LED_TYPE_FLT_BASE..NID_LED_TYPE_FLT_BASE + 4).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_TYPE_FLT_BASE) as usize;
            doc.filter.tx_type = if idx == 0 { None } else { Some(TxType::from_index(idx - 1)) };
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            SemanticOutcome::Ok
        }
        _ if (NID_LED_CAT_FLT_BASE..NID_LED_CAT_FLT_BASE + 8).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_CAT_FLT_BASE) as usize;
            doc.filter.category = if idx == 0 { None } else { Category::ALL.get(idx - 1).copied() };
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            SemanticOutcome::Ok
        }
        _ if (NID_LED_TX_ROW_BASE..NID_LED_TX_ROW_BASE + MAX_VISIBLE_TX_ROWS as u32).contains(&node_id) && is_click => {
            let slot = (node_id - NID_LED_TX_ROW_BASE) as usize;
            let vis = doc.visible_tx_indices();
            if let Some(&ti) = vis.get(slot) {
                let id = doc.transactions[ti].id;
                doc.select_tx(id);
                doc.status = format!("Selected Tx #{id}: {}", doc.transactions[ti].payee);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_LED_TX_REC_BASE..NID_LED_TX_REC_BASE + MAX_VISIBLE_TX_ROWS as u32).contains(&node_id) && is_toggle => {
            let slot = (node_id - NID_LED_TX_REC_BASE) as usize;
            let vis = doc.visible_tx_indices();
            if let Some(&ti) = vis.get(slot) {
                let id = doc.transactions[ti].id;
                doc.toggle_tx_reconcile(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_LED_INSP_TYPE_BASE..NID_LED_INSP_TYPE_BASE + 3).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_INSP_TYPE_BASE) as usize;
            doc.set_selected_tx_type(TxType::from_index(idx));
            SemanticOutcome::Ok
        }
        _ if (NID_LED_INSP_ACCT_BASE..NID_LED_INSP_ACCT_BASE + ACCOUNT_COUNT as u32).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_INSP_ACCT_BASE) as usize;
            if let Some(a) = doc.accounts.get(idx) {
                let aid = a.id;
                doc.set_selected_tx_account(aid);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_recurring_act(
    doc: &mut LedgerDocument,
    node_id: u32,
    action: SemanticAction<'_>,
    is_click: bool,
    is_toggle: bool,
) -> SemanticOutcome {
    match node_id {
        _ if (NID_REC_KPI_BASE..NID_REC_KPI_BASE + 3).contains(&node_id) && is_click => {
            let monthly = doc.recurring_monthly_burn_cents();
            let (due_n, due_sum) = doc.recurring_due_summary();
            doc.status = format!(
                "Recurring Burn: {}/mo ({}/yr) · {} due ({})",
                format_money(monthly, doc.currency),
                format_money(monthly * 12, doc.currency),
                due_n,
                format_money(due_sum, doc.currency)
            );
            SemanticOutcome::Ok
        }
        NID_REC_POST_ALL if is_click => { doc.post_due_bills(); SemanticOutcome::Ok }
        NID_REC_RESET_CYCLE if is_click => { doc.reset_recurring_cycle(); SemanticOutcome::Ok }
        NID_REC_ADD_BILL if is_click => { doc.add_recurring_bill(); SemanticOutcome::Ok }
        NID_REC_DEL_BILL if is_click => { doc.delete_selected_bill(); SemanticOutcome::Ok }
        NID_REC_SCROLL_UP if is_click => { doc.scroll_bills(-2); SemanticOutcome::Ok }
        NID_REC_SCROLL_DN if is_click => { doc.scroll_bills(2); SemanticOutcome::Ok }
        NID_REC_INSP_NAME => match action {
            SemanticAction::SetValue(v) => {
                if doc.selected_bill().is_some() {
                    doc.push_undo();
                    if let Some(b) = doc.selected_bill_mut() {
                        b.name = String::from(v.trim());
                    }
                    doc.status = format!("Renamed bill -> {}", v.trim());
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BillName;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REC_INSP_AMT => match action {
            SemanticAction::SetValue(v) => {
                if doc.apply_bill_amount_str(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BillAmount;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REC_INSP_DAY => match action {
            SemanticAction::SetValue(v) => {
                if doc.apply_bill_day_str(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BillDay;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REC_INSP_ACTIVE if is_toggle => {
            if let Some(id) = doc.selected_bill_id {
                doc.toggle_bill_active(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_REC_INSP_POSTED if is_toggle => {
            if let Some(id) = doc.selected_bill_id {
                doc.toggle_bill_posted(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_REC_ROW_BASE..NID_REC_ROW_BASE + MAX_VISIBLE_BILL_ROWS as u32).contains(&node_id) && is_click => {
            let slot = (node_id - NID_REC_ROW_BASE) as usize;
            let vis = doc.visible_bill_indices();
            if let Some(&bi) = vis.get(slot) {
                let id = doc.recurring[bi].id;
                doc.select_bill(id);
                doc.status = format!("Selected recurring bill: {}", doc.recurring[bi].name);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_REC_ACTIVE_BASE..NID_REC_ACTIVE_BASE + MAX_VISIBLE_BILL_ROWS as u32).contains(&node_id) && is_toggle => {
            let slot = (node_id - NID_REC_ACTIVE_BASE) as usize;
            let vis = doc.visible_bill_indices();
            if let Some(&bi) = vis.get(slot) {
                let id = doc.recurring[bi].id;
                doc.toggle_bill_active(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_REC_POST1_BASE..NID_REC_POST1_BASE + MAX_VISIBLE_BILL_ROWS as u32).contains(&node_id) && is_click => {
            let slot = (node_id - NID_REC_POST1_BASE) as usize;
            let vis = doc.visible_bill_indices();
            if let Some(&bi) = vis.get(slot) {
                let id = doc.recurring[bi].id;
                doc.post_single_bill(id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_REC_INSP_ACCT_BASE..NID_REC_INSP_ACCT_BASE + ACCOUNT_COUNT as u32).contains(&node_id) && is_click => {
            let idx = (node_id - NID_REC_INSP_ACCT_BASE) as usize;
            if let Some(a) = doc.accounts.get(idx) {
                let aid = a.id;
                let name = a.name.clone();
                if doc.selected_bill().is_some() {
                    doc.push_undo();
                    if let Some(b) = doc.selected_bill_mut() {
                        b.account_id = aid;
                    }
                    doc.status = format!("Bill account -> {name}");
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ if (NID_REC_INSP_CAT_BASE..NID_REC_INSP_CAT_BASE + ENVELOPE_COUNT as u32).contains(&node_id) && is_click => {
            let idx = (node_id - NID_REC_INSP_CAT_BASE) as usize;
            let cat = Category::from_envelope_index(idx);
            if doc.selected_bill().is_some() {
                doc.push_undo();
                if let Some(b) = doc.selected_bill_mut() {
                    b.category = cat;
                }
                doc.status = format!("Bill category -> {}", cat.name());
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
