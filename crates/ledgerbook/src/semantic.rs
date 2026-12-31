//! LedgerBook — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, strictly
//! non-overlapping in-bounds `Rect`s across all 3 views, `NID_APP_CTL = 1`, `Role::Slider`
//! budget envelopes, `Role::Canvas` breakdown chart, `Role::ScrollArea` register & bills
//! containers with `parent_id` links, declarative `COMMANDS` + `schema_json`) and
//! `OP_SEMANTIC_ACT` router handling all 8 `SemanticAction` variants.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, LedgerDocument, MAX_VISIBLE_BILL_ROWS, MAX_VISIBLE_TX_ROWS};
use crate::layout::{self, STATUS_RECT};
use crate::model::{
    format_money, format_money_signed, parse_amount_in_currency, Category, ChartMode, Currency,
    FocusField, TxType, ViewTab, ACCOUNT_COUNT, ENVELOPE_COUNT, TREND_MONTHS,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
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
pub const NID_OV_ENV_BASE: u32 = 35; // 35..=40 (6 envelopes — Role::Slider)
pub const NID_OV_ENV_DEC_BASE: u32 = 42; // 42..=47 (-$50)
pub const NID_OV_ENV_INC_BASE: u32 = 48; // 48..=53 (+$50)
pub const NID_OV_ACCT_BASE: u32 = 54; // 54..=57 (4 accounts)
pub const NID_OV_CHART_TOGGLE: u32 = 58;
pub const NID_OV_CHART_CANVAS: u32 = 59; // Role::Canvas (Donut / Bars)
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
pub const NID_LED_TX_SCROLL: u32 = 126; // Role::ScrollArea parent of NID_LED_TX_ROW_BASE..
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
pub const NID_REC_BILL_SCROLL: u32 = 209; // Role::ScrollArea parent of NID_REC_ROW_BASE..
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

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<overview|ledger|recurring>",
        summary: "Switch active LedgerBook workspace tab",
    },
    CommandSpec {
        verb: "currency",
        args: "<usd|krw|eur>",
        summary: "Switch display & input currency",
    },
    CommandSpec {
        verb: "chart",
        args: "<donut|bars|toggle>",
        summary: "Switch category breakdown chart mode",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload Dec 2026 showcase budget",
    },
    CommandSpec {
        verb: "account.filter",
        args: "<all|checking|savings|credit|business|0..3>",
        summary: "Filter ledger transactions by account",
    },
    CommandSpec {
        verb: "account.balances",
        args: "",
        summary: "Report all account balances & net worth",
    },
    CommandSpec {
        verb: "budget.set",
        args: "<category> <AMOUNT>",
        summary: "Set monthly zero-based envelope budget",
    },
    CommandSpec {
        verb: "budget.adjust",
        args: "<category> <+N|-N|=N|inc|dec>",
        summary: "Adjust envelope budget in whole units",
    },
    CommandSpec {
        verb: "category.filter",
        args: "<all|housing|food|cloud|transport|subs|savings|income>",
        summary: "Filter ledger register by category",
    },
    CommandSpec {
        verb: "tx.add",
        args: "[payee=<P>] [amount=<A>] [type=<T>] [category=<C>] [account=<A>]",
        summary: "Add balanced double-entry transaction",
    },
    CommandSpec {
        verb: "tx.select",
        args: "<id|slot>",
        summary: "Select transaction by id or row slot",
    },
    CommandSpec {
        verb: "tx.edit",
        args: "[payee=<P>] [amount=<A>] [date=<D>] [memo=<M>] [type=<T>] [category=<C>]",
        summary: "Edit selected transaction fields",
    },
    CommandSpec {
        verb: "tx.reconcile",
        args: "[toggle|on|off]",
        summary: "Toggle or set reconciled status",
    },
    CommandSpec {
        verb: "tx.duplicate",
        args: "",
        summary: "Duplicate selected transaction",
    },
    CommandSpec {
        verb: "tx.delete",
        args: "",
        summary: "Delete selected transaction",
    },
    CommandSpec {
        verb: "tx.search",
        args: "[QUERY]",
        summary: "Search transactions by payee/memo/date",
    },
    CommandSpec {
        verb: "tx.filter",
        args: "[type=<all|exp|inc|xfer>] [unreconciled=<on|off>]",
        summary: "Filter ledger by type or reconciliation",
    },
    CommandSpec {
        verb: "tx.filter.reset",
        args: "",
        summary: "Reset all ledger filters",
    },
    CommandSpec {
        verb: "tx.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll transactions register",
    },
    CommandSpec {
        verb: "bill.add",
        args: "[name=<N>] [amount=<A>] [day=<1..28>] [category=<C>]",
        summary: "Add recurring subscription bill",
    },
    CommandSpec {
        verb: "bill.select",
        args: "<id|slot>",
        summary: "Select recurring bill",
    },
    CommandSpec {
        verb: "bill.post",
        args: "[all|selected]",
        summary: "Post due recurring bill(s) to ledger",
    },
    CommandSpec {
        verb: "bill.toggle",
        args: "[active|posted]",
        summary: "Toggle active or posted bill state",
    },
    CommandSpec {
        verb: "bill.reset_cycle",
        args: "",
        summary: "Reset monthly posted status for bills",
    },
    CommandSpec {
        verb: "bill.delete",
        args: "",
        summary: "Delete selected recurring bill",
    },
    CommandSpec {
        verb: "bill.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll recurring bills list",
    },
    CommandSpec {
        verb: "report.summary",
        args: "",
        summary: "Compute net worth, cashflow & budget KPIs",
    },
    CommandSpec {
        verb: "report.trial_balance",
        args: "",
        summary: "Verify double-entry Dr=Cr trial balance",
    },
    CommandSpec {
        verb: "report.trend",
        args: "[0..5|jul..dec]",
        summary: "Inspect 6-month income vs expense trend",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last ledger or budget change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone change",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save lossless .ledger.json file",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .ledger.json file",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export RFC 4180 bank CSV",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export A4 monthly statement PDF",
    },
    CommandSpec {
        verb: "import.bank",
        args: "",
        summary: "Import bank OFX/QIF/CSV statement",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List LedgerBook commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh financial summary & Dr=Cr status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LedgerBook.
pub fn schema_json(doc: &LedgerDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("ledgerbook", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

/// Build the bounded (`<= 96` nodes, strictly non-overlapping `Rect`s) Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &LedgerDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let cur = doc.currency;

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let tb = doc.compute_trial_balance();
    let tab_slug = match doc.tab {
        ViewTab::Overview => "overview",
        ViewTab::Ledger => "ledger",
        ViewTab::Recurring => "recurring",
    };
    let ctl_summary = format!(
        "tab={tab_slug} | {} | NW {} | {} tx | Dr=Cr {}",
        cur.code(),
        format_money(tb.net_worth, cur),
        doc.transactions.len(),
        if tb.balanced { "OK" } else { "ERR" }
    );
    tree.app_control(layout::app_control_rect(), "LedgerBook Control", &ctl_summary);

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
        (
            "Savings Rate",
            format!(
                "{}% (Ready {})",
                m.savings_rate_pct,
                format_money(m.ready_to_assign_cents, cur)
            ),
        ),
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

    // Budget Envelopes (1 quick add + 6 * 3 = 19 interactive; envelope rows expose Role::Slider)
    tree.button(
        NID_OV_QUICK_ADD,
        layout::ov_env_quick_add_rect(),
        "Add New Transaction",
        true,
        false,
    );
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
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_ADJUST
            | CAP_SET_VALUE
            | CAP_SELECT
            | CAP_INVOKE;
        if doc.selected_envelope == i {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_OV_ENV_BASE + i as u32,
            Role::Slider,
            st,
            layout::ov_env_row_rect(i),
            &format!("Envelope: {}", env.category.name()),
            &val,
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

    // Category Breakdown Toggle + Interactive Chart Canvas + 6 Category Items
    let mode_lbl = match doc.chart_mode {
        ChartMode::Donut => "Chart Mode: Donut (Switch to Bars)",
        ChartMode::Bars => "Chart Mode: Bars (Switch to Donut)",
    };
    tree.button(
        NID_OV_CHART_TOGGLE,
        layout::ov_chart_toggle_rect(),
        mode_lbl,
        true,
        false,
    );
    let total_env_spent: i64 = m.envelopes.iter().map(|e| e.spent_cents).sum();
    let chart_val = format!(
        "{} | Total {}",
        match doc.chart_mode {
            ChartMode::Donut => "Donut",
            ChartMode::Bars => "Bars",
        },
        format_money(total_env_spent, cur)
    );
    tree.canvas(
        NID_OV_CHART_CANVAS,
        layout::ov_donut_area_rect(),
        "Category Breakdown Chart",
        &chart_val,
        false,
    );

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
        tree.button(
            NID_OV_QUICK_ACT_BASE + i as u32,
            layout::ov_quick_action_rect(i),
            lbl,
            true,
            false,
        );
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

    // ScrollArea container for visible register rows (`parent_id = NID_LED_TX_SCROLL`)
    let vis = doc.visible_tx_indices();
    let scroll_val = if total_filtered == 0 {
        String::from("0/0")
    } else {
        let first = doc.tx_scroll + 1;
        let last = (doc.tx_scroll + vis.len()).min(total_filtered);
        format!("{first}-{last}/{total_filtered}")
    };
    tree.scrollarea(
        NID_LED_TX_SCROLL,
        layout::led_tx_scroll_rect(),
        "Transactions Register",
        &scroll_val,
    );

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
        tree.list_item_in(
            NID_LED_TX_ROW_BASE + slot as u32,
            NID_LED_TX_SCROLL,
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

    // ScrollArea + Scroll buttons + Visible Bill Rows (`parent_id = NID_REC_BILL_SCROLL`)
    tree.button(NID_REC_SCROLL_UP, layout::rec_scroll_up_rect(), "Scroll Bills Up", doc.bill_scroll > 0, false);
    tree.button(
        NID_REC_SCROLL_DN,
        layout::rec_scroll_dn_rect(),
        "Scroll Bills Down",
        doc.bill_scroll + MAX_VISIBLE_BILL_ROWS < doc.recurring.len(),
        false,
    );

    let vis = doc.visible_bill_indices();
    let bill_scroll_val = if doc.recurring.is_empty() {
        String::from("0/0")
    } else {
        let first = doc.bill_scroll + 1;
        let last = (doc.bill_scroll + vis.len()).min(doc.recurring.len());
        format!("{first}-{last}/{}", doc.recurring.len())
    };
    tree.scrollarea(
        NID_REC_BILL_SCROLL,
        layout::rec_bill_scroll_rect(),
        "Recurring Bills List",
        &bill_scroll_val,
    );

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
        tree.list_item_in(
            NID_REC_ROW_BASE + slot as u32,
            NID_REC_BILL_SCROLL,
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

fn strip_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn resolve_account_token(doc: &LedgerDocument, tok: &str) -> Option<u32> {
    let t = tok.trim();
    if let Ok(idx) = t.parse::<usize>() {
        if let Some(a) = doc.accounts.get(idx) {
            return Some(a.id);
        }
        if let Some(a) = doc.accounts.iter().find(|a| a.id == idx as u32) {
            return Some(a.id);
        }
    }
    let low = t.to_ascii_lowercase();
    doc.accounts
        .iter()
        .find(|a| {
            a.name.to_ascii_lowercase().contains(&low)
                || a.short_name.to_ascii_lowercase().contains(&low)
        })
        .map(|a| a.id)
}

fn resolve_envelope_index(tok: &str) -> Option<usize> {
    let t = tok.trim();
    if let Ok(idx) = t.parse::<usize>() {
        if idx < ENVELOPE_COUNT {
            return Some(idx);
        }
    }
    Category::from_name(t).and_then(|c| c.envelope_index())
}

fn apply_tx_scroll(doc: &mut LedgerDocument, arg: &str) -> SemanticOutcome {
    let total = doc.filtered_tx_indices().len();
    let max_scroll = total.saturating_sub(MAX_VISIBLE_TX_ROWS) as i32;
    let cur = doc.tx_scroll as i32;
    let low = arg.trim().to_ascii_lowercase();
    let target = match low.as_str() {
        "up" | "prev" | "dec" => cur - 2,
        "down" | "next" | "inc" => cur + 2,
        "page_up" | "pageup" => cur - (MAX_VISIBLE_TX_ROWS as i32),
        "page_down" | "pagedown" => cur + (MAX_VISIBLE_TX_ROWS as i32),
        "top" | "min" | "start" => 0,
        "bottom" | "max" | "end" => max_scroll,
        _ => match parse_adjust_delta(arg, cur, 1, 0, max_scroll) {
            Some(v) => v,
            None => return SemanticOutcome::Unsupported,
        },
    };
    doc.tx_scroll = target.clamp(0, max_scroll) as usize;
    doc.status = format!("Ledger register scrolled to offset {}", doc.tx_scroll);
    SemanticOutcome::Ok
}

fn apply_bill_scroll(doc: &mut LedgerDocument, arg: &str) -> SemanticOutcome {
    let max_scroll = doc.recurring.len().saturating_sub(MAX_VISIBLE_BILL_ROWS) as i32;
    let cur = doc.bill_scroll as i32;
    let low = arg.trim().to_ascii_lowercase();
    let target = match low.as_str() {
        "up" | "prev" | "dec" => cur - 2,
        "down" | "next" | "inc" => cur + 2,
        "page_up" | "pageup" => cur - (MAX_VISIBLE_BILL_ROWS as i32),
        "page_down" | "pagedown" => cur + (MAX_VISIBLE_BILL_ROWS as i32),
        "top" | "min" | "start" => 0,
        "bottom" | "max" | "end" => max_scroll,
        _ => match parse_adjust_delta(arg, cur, 1, 0, max_scroll) {
            Some(v) => v,
            None => return SemanticOutcome::Unsupported,
        },
    };
    doc.bill_scroll = target.clamp(0, max_scroll) as usize;
    doc.status = format!("Recurring bills scrolled to offset {}", doc.bill_scroll);
    SemanticOutcome::Ok
}

fn apply_envelope_adjust(doc: &mut LedgerDocument, idx: usize, arg: &str) -> SemanticOutcome {
    if idx >= doc.envelopes.len() {
        return SemanticOutcome::NotFound;
    }
    let cur_dollars = (doc.envelopes[idx].budgeted_cents / 100) as i32;
    let Some(next_dollars) = parse_adjust_delta(arg, cur_dollars, 50, 0, 100_000) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_envelope_budget(idx, (next_dollars as i64) * 100);
    SemanticOutcome::Ok
}

fn handle_command(
    doc: &mut LedgerDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let outcome = if verb_eq(verb, "tab") {
        match args.trim().to_ascii_lowercase().as_str() {
            "overview" | "budget" | "0" | "1" => {
                doc.set_tab(ViewTab::Overview);
                SemanticOutcome::Ok
            }
            "ledger" | "transactions" | "tx" | "2" => {
                doc.set_tab(ViewTab::Ledger);
                SemanticOutcome::Ok
            }
            "recurring" | "bills" | "subs" | "3" => {
                doc.set_tab(ViewTab::Recurring);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "currency") {
        let up = args.trim().to_ascii_uppercase();
        match up.as_str() {
            "USD" | "$" => {
                doc.set_currency(Currency::Usd);
                SemanticOutcome::Ok
            }
            "KRW" | "₩" => {
                doc.set_currency(Currency::Krw);
                SemanticOutcome::Ok
            }
            "EUR" | "€" => {
                doc.set_currency(Currency::Eur);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "chart") {
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "toggle" => {
                doc.toggle_chart_mode();
                SemanticOutcome::Ok
            }
            "donut" => {
                doc.chart_mode = ChartMode::Donut;
                doc.status = String::from("Category breakdown: Donut Ring + Shares");
                SemanticOutcome::Ok
            }
            "bars" | "bar" => {
                doc.chart_mode = ChartMode::Bars;
                doc.status = String::from("Category breakdown: Budget vs Actual Bars");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "demo") || verb_eq(verb, "reload") {
        doc.reload_showcase();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "account.filter") {
        let tok = args.trim();
        if tok.eq_ignore_ascii_case("all") || tok.is_empty() {
            doc.jump_to_ledger_filtered(None, doc.filter.category, doc.filter.tx_type, doc.filter.unreconciled_only);
            doc.status = String::from("Account filter: All accounts");
            SemanticOutcome::Ok
        } else if let Some(aid) = resolve_account_token(doc, tok) {
            let name = String::from(doc.account_name(aid));
            doc.jump_to_ledger_filtered(Some(aid), doc.filter.category, doc.filter.tx_type, doc.filter.unreconciled_only);
            doc.status = format!("Filtered ledger to {name}");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "account.balances") {
        let m = doc.compute_metrics();
        let mut parts = Vec::with_capacity(doc.accounts.len());
        for (i, a) in doc.accounts.iter().enumerate() {
            let bal = m.account_balances.get(i).copied().unwrap_or(a.opening_cents);
            parts.push(format!("{}: {}", a.short_name, format_money(bal, doc.currency)));
        }
        doc.status = format!(
            "Accounts: {} | NW {}",
            parts.join(", "),
            format_money(m.net_worth_cents, doc.currency)
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "budget.set") {
        let (cat_tok, amt_tok) = parse_command_line(args);
        let Some(idx) = resolve_envelope_index(cat_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let amt_s = parse_kv_arg(amt_tok, "amount").unwrap_or(amt_tok).trim();
        let Some(cents) = parse_amount_in_currency(amt_s, doc.currency) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_envelope_budget(idx, cents);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "budget.adjust") {
        let (cat_tok, delta_tok) = parse_command_line(args);
        let Some(idx) = resolve_envelope_index(cat_tok) else {
            return SemanticOutcome::Unsupported;
        };
        apply_envelope_adjust(doc, idx, delta_tok)
    } else if verb_eq(verb, "category.filter") {
        let tok = args.trim();
        if tok.eq_ignore_ascii_case("all") || tok.is_empty() {
            doc.jump_to_ledger_filtered(doc.filter.account_id, None, doc.filter.tx_type, doc.filter.unreconciled_only);
            doc.status = String::from("Category filter: All categories");
            SemanticOutcome::Ok
        } else if let Some(cat) = Category::from_name(tok) {
            doc.jump_to_ledger_filtered(doc.filter.account_id, Some(cat), doc.filter.tx_type, doc.filter.unreconciled_only);
            doc.status = format!("Filtered ledger to {} category", cat.name());
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "tx.add") {
        doc.add_transaction();
        if let Some(p) = parse_kv_arg(args, "payee") {
            if let Some(tx) = doc.selected_tx_mut() {
                tx.payee = String::from(p);
            }
        }
        if let Some(d) = parse_kv_arg(args, "date") {
            if let Some(tx) = doc.selected_tx_mut() {
                tx.date = String::from(d);
            }
        }
        if let Some(m) = parse_kv_arg(args, "memo") {
            if let Some(tx) = doc.selected_tx_mut() {
                tx.memo = String::from(m);
            }
        }
        if let Some(t) = parse_kv_arg(args, "type") {
            match TxType::from_name(t) {
                Some(ty) => doc.set_selected_tx_type(ty),
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(c) = parse_kv_arg(args, "category").or_else(|| parse_kv_arg(args, "cat")) {
            match Category::from_name(c) {
                Some(cat) => doc.set_selected_tx_category(cat),
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(a) = parse_kv_arg(args, "account").or_else(|| parse_kv_arg(args, "acct")) {
            match resolve_account_token(doc, a) {
                Some(aid) => doc.set_selected_tx_account(aid),
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(amt) = parse_kv_arg(args, "amount") {
            if !doc.apply_tx_amount_str(amt) {
                return SemanticOutcome::Unsupported;
            }
        }
        doc.sync_editor_buffers();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "tx.select") {
        let tok = strip_quotes(args);
        let Ok(num) = tok.parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        if doc.transactions.iter().any(|t| t.id == num) {
            doc.select_tx(num);
            doc.status = format!("Selected Tx #{num}");
            SemanticOutcome::Ok
        } else {
            let vis = doc.visible_tx_indices();
            if let Some(&ti) = vis.get(num as usize) {
                let id = doc.transactions[ti].id;
                doc.select_tx(id);
                doc.status = format!("Selected Tx #{id}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
    } else if verb_eq(verb, "tx.edit") {
        if doc.selected_tx().is_none() {
            return SemanticOutcome::NotFound;
        }
        let mut touched = false;
        if let Some(p) = parse_kv_arg(args, "payee") {
            doc.push_undo();
            if let Some(tx) = doc.selected_tx_mut() {
                tx.payee = String::from(p);
            }
            touched = true;
        }
        if let Some(d) = parse_kv_arg(args, "date") {
            doc.push_undo();
            if let Some(tx) = doc.selected_tx_mut() {
                tx.date = String::from(d);
            }
            touched = true;
        }
        if let Some(m) = parse_kv_arg(args, "memo") {
            doc.push_undo();
            if let Some(tx) = doc.selected_tx_mut() {
                tx.memo = String::from(m);
            }
            touched = true;
        }
        if let Some(amt) = parse_kv_arg(args, "amount") {
            if !doc.apply_tx_amount_str(amt) {
                return SemanticOutcome::Unsupported;
            }
            touched = true;
        }
        if let Some(t) = parse_kv_arg(args, "type") {
            match TxType::from_name(t) {
                Some(ty) => {
                    doc.set_selected_tx_type(ty);
                    touched = true;
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(c) = parse_kv_arg(args, "category").or_else(|| parse_kv_arg(args, "cat")) {
            match Category::from_name(c) {
                Some(cat) => {
                    doc.set_selected_tx_category(cat);
                    touched = true;
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(a) = parse_kv_arg(args, "account").or_else(|| parse_kv_arg(args, "acct")) {
            match resolve_account_token(doc, a) {
                Some(aid) => {
                    doc.set_selected_tx_account(aid);
                    touched = true;
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(dst) = parse_kv_arg(args, "dest") {
            match resolve_account_token(doc, dst) {
                Some(did) if doc.set_selected_tx_transfer_dest(did) => touched = true,
                _ => return SemanticOutcome::Unsupported,
            }
        }
        if touched {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "tx.reconcile") {
        let Some(id) = doc.selected_tx_id else {
            return SemanticOutcome::NotFound;
        };
        let cur_rec = doc.selected_tx().map(|t| t.reconciled).unwrap_or(false);
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "toggle" => {
                doc.toggle_tx_reconcile(id);
                SemanticOutcome::Ok
            }
            "on" | "true" => {
                if !cur_rec {
                    doc.toggle_tx_reconcile(id);
                }
                SemanticOutcome::Ok
            }
            "off" | "false" => {
                if cur_rec {
                    doc.toggle_tx_reconcile(id);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "tx.duplicate") {
        if doc.duplicate_selected_tx().is_some() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "tx.delete") {
        if doc.delete_selected_tx() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "tx.search") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or_else(|| strip_quotes(args));
        doc.filter.search = String::from(q);
        doc.tx_scroll = 0;
        doc.ensure_visible_tx_selection();
        doc.sync_editor_buffers();
        doc.status = format!("Search filter: '{}' ({} shown)", doc.filter.search, doc.filtered_tx_indices().len());
        SemanticOutcome::Ok
    } else if verb_eq(verb, "tx.filter") {
        let mut touched = false;
        if let Some(t) = parse_kv_arg(args, "type") {
            if t.eq_ignore_ascii_case("all") {
                doc.filter.tx_type = None;
                touched = true;
            } else if let Some(ty) = TxType::from_name(t) {
                doc.filter.tx_type = Some(ty);
                touched = true;
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(u) = parse_kv_arg(args, "unreconciled") {
            match u.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => {
                    doc.filter.unreconciled_only = true;
                    touched = true;
                }
                "off" | "false" | "0" => {
                    doc.filter.unreconciled_only = false;
                    touched = true;
                }
                _ => return SemanticOutcome::Unsupported,
            }
        }
        if touched {
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            doc.status = format!("Ledger filters applied ({} shown)", doc.filtered_tx_indices().len());
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "tx.filter.reset") {
        doc.reset_filters();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "tx.scroll") {
        apply_tx_scroll(doc, args)
    } else if verb_eq(verb, "bill.add") {
        doc.add_recurring_bill();
        if let Some(n) = parse_kv_arg(args, "name") {
            if let Some(b) = doc.selected_bill_mut() {
                b.name = String::from(n);
            }
        }
        if let Some(amt) = parse_kv_arg(args, "amount") {
            if !doc.apply_bill_amount_str(amt) {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(day) = parse_kv_arg(args, "day") {
            if !doc.apply_bill_day_str(day) {
                return SemanticOutcome::Unsupported;
            }
        }
        if let Some(c) = parse_kv_arg(args, "category").or_else(|| parse_kv_arg(args, "cat")) {
            match Category::from_name(c) {
                Some(cat) if cat.envelope_index().is_some() => {
                    if let Some(b) = doc.selected_bill_mut() {
                        b.category = cat;
                    }
                }
                _ => return SemanticOutcome::Unsupported,
            }
        }
        if let Some(a) = parse_kv_arg(args, "account").or_else(|| parse_kv_arg(args, "acct")) {
            match resolve_account_token(doc, a) {
                Some(aid) => {
                    if let Some(b) = doc.selected_bill_mut() {
                        b.account_id = aid;
                    }
                }
                None => return SemanticOutcome::Unsupported,
            }
        }
        doc.sync_editor_buffers();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "bill.select") {
        let tok = strip_quotes(args);
        let Ok(num) = tok.parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        if doc.recurring.iter().any(|b| b.id == num) {
            doc.select_bill(num);
            doc.status = format!("Selected recurring bill #{num}");
            SemanticOutcome::Ok
        } else {
            let vis = doc.visible_bill_indices();
            if let Some(&bi) = vis.get(num as usize) {
                let id = doc.recurring[bi].id;
                doc.select_bill(id);
                doc.status = format!("Selected recurring bill #{id}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
    } else if verb_eq(verb, "bill.post") {
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "all" => {
                doc.post_due_bills();
                SemanticOutcome::Ok
            }
            "selected" | "one" => {
                if let Some(id) = doc.selected_bill_id {
                    doc.post_single_bill(id);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "bill.toggle") {
        let Some(id) = doc.selected_bill_id else {
            return SemanticOutcome::NotFound;
        };
        match args.trim().to_ascii_lowercase().as_str() {
            "" | "active" => {
                doc.toggle_bill_active(id);
                SemanticOutcome::Ok
            }
            "posted" => {
                doc.toggle_bill_posted(id);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "bill.reset_cycle") {
        doc.reset_recurring_cycle();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "bill.delete") {
        if doc.delete_selected_bill() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "bill.scroll") {
        apply_bill_scroll(doc, args)
    } else if verb_eq(verb, "report.summary") {
        let m = doc.compute_metrics();
        doc.status = format!(
            "NW {} | Inc {} | Exp {} | Save {}% | Ready {} | Over {} | Dr=Cr {}",
            format_money(m.net_worth_cents, doc.currency),
            format_money(m.monthly_income_cents, doc.currency),
            format_money(m.monthly_expense_cents, doc.currency),
            m.savings_rate_pct,
            format_money(m.ready_to_assign_cents, doc.currency),
            m.over_budget_count,
            if m.trial_balance.balanced { "OK" } else { "ERR" }
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "report.trial_balance") {
        let tb = doc.compute_trial_balance();
        doc.status = format!(
            "Trial Balance: Dr {} | Cr {} | Diff {} | {}",
            format_money(tb.total_debits, doc.currency),
            format_money(tb.total_credits, doc.currency),
            format_money(tb.difference, doc.currency),
            if tb.balanced { "BALANCED" } else { "UNBALANCED" }
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "report.trend") {
        let m = doc.compute_metrics();
        let idx = if args.trim().is_empty() {
            doc.selected_trend_month.min(m.trend.len().saturating_sub(1))
        } else if let Ok(i) = args.trim().parse::<usize>() {
            if i < m.trend.len() {
                i
            } else {
                return SemanticOutcome::Unsupported;
            }
        } else {
            let low = args.trim().to_ascii_lowercase();
            match m.trend.iter().position(|t| t.label.to_ascii_lowercase() == low) {
                Some(i) => i,
                None => return SemanticOutcome::Unsupported,
            }
        };
        doc.selected_trend_month = idx;
        if let Some(mt) = m.trend.get(idx) {
            let net = mt.income_cents - mt.expense_cents;
            doc.status = format!(
                "Trend {}: Inc {} | Exp {} | Net {}",
                mt.label,
                format_money(mt.income_cents, doc.currency),
                format_money(mt.expense_cents, doc.currency),
                format_money_signed(net, doc.currency)
            );
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "undo") {
        doc.undo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "redo") {
        doc.redo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "save") {
        if let Err(e) = doc.save_json_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Save failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "load") {
        if let Err(e) = doc.load_json_from_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Load failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export.csv") {
        if let Err(e) = doc.export_csv_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("CSV export failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export.pdf") {
        if let Err(e) = doc.export_pdf_to_fs_as(fs, LogActor::Agent) {
            doc.status = format!("PDF export failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "import.bank") {
        if let Err(e) = doc.import_bank_from_fs_as(fs, LogActor::Agent) {
            doc.status = format!("Import: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON",
            COMMANDS.len(),
            json.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        let m = doc.compute_metrics();
        doc.status = format!(
            "{} | {} | NW {} | {} tx | Ready {} | Dr=Cr {}",
            doc.month_label,
            doc.currency.code(),
            format_money(m.net_worth_cents, doc.currency),
            doc.transactions.len(),
            format_money(m.ready_to_assign_cents, doc.currency),
            if m.trial_balance.balanced { "OK" } else { "ERR" }
        );
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    };

    if outcome == SemanticOutcome::Ok {
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "ledgerbook", args);
    }
    outcome
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `LedgerDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut LedgerDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(
        action,
        SemanticAction::Toggle | SemanticAction::Invoke | SemanticAction::Select
    );

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(doc, fs, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Focus | SemanticAction::Select => {
                handle_command(doc, fs, "status")
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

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
        NID_UNDO if is_click => {
            doc.undo();
            return SemanticOutcome::Ok;
        }
        NID_REDO if is_click => {
            doc.redo();
            return SemanticOutcome::Ok;
        }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs_as(fs, LogActor::Agent) {
                doc.status = format!("Save failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs_as(fs, LogActor::Agent) {
                doc.status = format!("Load failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = doc.export_csv_to_fs_as(fs, LogActor::Agent) {
                doc.status = format!("CSV export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_IMPORT_BANK if is_click => {
            if let Err(e) = doc.import_bank_from_fs_as(fs, LogActor::Agent) {
                doc.status = format!("Import: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs_as(fs, LogActor::Agent) {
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
    action: SemanticAction<'_>,
    is_click: bool,
) -> SemanticOutcome {
    if (NID_OV_ENV_BASE..NID_OV_ENV_BASE + ENVELOPE_COUNT as u32).contains(&node_id) {
        let i = (node_id - NID_OV_ENV_BASE) as usize;
        if i >= doc.envelopes.len() {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.selected_envelope = i;
                let cat = doc.envelopes[i].category;
                doc.status = format!("Selected {} envelope", cat.name());
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => apply_envelope_adjust(doc, i, arg),
            SemanticAction::SetValue(arg) => {
                if let Some(cents) = parse_amount_in_currency(arg, doc.currency) {
                    doc.set_envelope_budget(i, cents);
                    SemanticOutcome::Ok
                } else {
                    apply_envelope_adjust(doc, i, arg)
                }
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    if node_id == NID_OV_CHART_CANVAS {
        return match action {
            SemanticAction::Command(cmd) => {
                let c = cmd.trim().to_ascii_lowercase();
                if c == "donut" || c == "bars" || c == "toggle" {
                    handle_command(doc, fs, &format!("chart {c}"))
                } else {
                    handle_command(doc, fs, cmd)
                }
            }
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                doc.toggle_chart_mode();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => {
                let cur = doc.selected_envelope as i32;
                let next = match arg.trim().to_ascii_lowercase().as_str() {
                    "up" | "prev" | "dec" => (cur - 1).max(0),
                    "down" | "next" | "inc" => (cur + 1).min((ENVELOPE_COUNT - 1) as i32),
                    "top" | "min" => 0,
                    "bottom" | "max" => (ENVELOPE_COUNT - 1) as i32,
                    other => match parse_adjust_delta(other, cur, 1, 0, (ENVELOPE_COUNT - 1) as i32) {
                        Some(v) => v,
                        None => return SemanticOutcome::Unsupported,
                    },
                };
                doc.selected_envelope = next as usize;
                let cat = doc.envelopes[doc.selected_envelope].category;
                doc.status = format!("Highlighted {} in breakdown chart", cat.name());
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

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
            0 => {
                doc.add_transaction();
            }
            1 => {
                doc.post_due_bills();
            }
            2 => {
                if let Err(e) = doc.export_pdf_to_fs_as(fs, LogActor::Agent) {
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
        NID_LED_ADD_TX if is_click => {
            doc.add_transaction();
            SemanticOutcome::Ok
        }
        NID_LED_DUP_TX if is_click => {
            doc.duplicate_selected_tx();
            SemanticOutcome::Ok
        }
        NID_LED_DEL_TX if is_click => {
            doc.delete_selected_tx();
            SemanticOutcome::Ok
        }
        NID_LED_RESET_FLT if is_click => {
            doc.reset_filters();
            SemanticOutcome::Ok
        }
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
        NID_LED_TX_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => apply_tx_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_tx(-2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => apply_tx_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_LED_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_tx(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => apply_tx_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_LED_INSP_CAT if is_click => {
            doc.cycle_selected_tx_category();
            SemanticOutcome::Ok
        }
        NID_LED_INSP_DEST if is_click => {
            doc.cycle_selected_tx_transfer_dest();
            SemanticOutcome::Ok
        }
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
            doc.filter.tx_type = if idx == 0 {
                None
            } else {
                Some(TxType::from_index(idx - 1))
            };
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            SemanticOutcome::Ok
        }
        _ if (NID_LED_CAT_FLT_BASE..NID_LED_CAT_FLT_BASE + 8).contains(&node_id) && is_click => {
            let idx = (node_id - NID_LED_CAT_FLT_BASE) as usize;
            doc.filter.category = if idx == 0 {
                None
            } else {
                Category::ALL.get(idx - 1).copied()
            };
            doc.tx_scroll = 0;
            doc.ensure_visible_tx_selection();
            doc.sync_editor_buffers();
            SemanticOutcome::Ok
        }
        _ if (NID_LED_TX_ROW_BASE..NID_LED_TX_ROW_BASE + MAX_VISIBLE_TX_ROWS as u32)
            .contains(&node_id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return apply_tx_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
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
        _ if (NID_LED_TX_REC_BASE..NID_LED_TX_REC_BASE + MAX_VISIBLE_TX_ROWS as u32)
            .contains(&node_id)
            && is_toggle =>
        {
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
        _ if (NID_LED_INSP_TYPE_BASE..NID_LED_INSP_TYPE_BASE + 3).contains(&node_id)
            && is_click =>
        {
            let idx = (node_id - NID_LED_INSP_TYPE_BASE) as usize;
            doc.set_selected_tx_type(TxType::from_index(idx));
            SemanticOutcome::Ok
        }
        _ if (NID_LED_INSP_ACCT_BASE..NID_LED_INSP_ACCT_BASE + ACCOUNT_COUNT as u32)
            .contains(&node_id)
            && is_click =>
        {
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
        NID_REC_POST_ALL if is_click => {
            doc.post_due_bills();
            SemanticOutcome::Ok
        }
        NID_REC_RESET_CYCLE if is_click => {
            doc.reset_recurring_cycle();
            SemanticOutcome::Ok
        }
        NID_REC_ADD_BILL if is_click => {
            doc.add_recurring_bill();
            SemanticOutcome::Ok
        }
        NID_REC_DEL_BILL if is_click => {
            doc.delete_selected_bill();
            SemanticOutcome::Ok
        }
        NID_REC_BILL_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                apply_bill_scroll(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REC_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_bills(-2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => apply_bill_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_REC_SCROLL_DN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_bills(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => apply_bill_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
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
        _ if (NID_REC_ROW_BASE..NID_REC_ROW_BASE + MAX_VISIBLE_BILL_ROWS as u32)
            .contains(&node_id) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return apply_bill_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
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
        _ if (NID_REC_ACTIVE_BASE..NID_REC_ACTIVE_BASE + MAX_VISIBLE_BILL_ROWS as u32)
            .contains(&node_id)
            && is_toggle =>
        {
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
        _ if (NID_REC_POST1_BASE..NID_REC_POST1_BASE + MAX_VISIBLE_BILL_ROWS as u32)
            .contains(&node_id)
            && is_click =>
        {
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
        _ if (NID_REC_INSP_ACCT_BASE..NID_REC_INSP_ACCT_BASE + ACCOUNT_COUNT as u32)
            .contains(&node_id)
            && is_click =>
        {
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
        _ if (NID_REC_INSP_CAT_BASE..NID_REC_INSP_CAT_BASE + ENVELOPE_COUNT as u32)
            .contains(&node_id)
            && is_click =>
        {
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
