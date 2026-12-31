//! LedgerBook — Double-entry ledger engine, zero-based budget envelope math,
//! recurring bill scheduler, 24-level Undo/Redo, and filesystem interop.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::export::{
    deserialize_ledger_json, export_csv, export_monthly_statement_pdf, parse_bank_auto,
    resolve_account_id, serialize_ledger_json, ImportedTx, DEFAULT_CSV_PATH, DEFAULT_JSON_PATH,
    DEFAULT_PDF_PATH,
};
use crate::model::{
    format_amount_editable, format_money, parse_amount_in_currency, pct_i32, Account,
    BudgetEnvelope, Category, ChartMode, Currency, EnvelopeStatus, FilterState, FocusField,
    MonthTrend, OverviewMetrics, RecurringBill, Transaction, TrialBalance, TxType, ViewTab,
};
use crate::showcase::{
    build_showcase_accounts, build_showcase_envelopes, build_showcase_history,
    build_showcase_recurring, build_showcase_transactions, ACCT_CHECKING, ACCT_SAVINGS,
    SHOWCASE_MONTH, SHOWCASE_TITLE,
};

pub const MAX_UNDO: usize = 24;
pub const MAX_VISIBLE_TX_ROWS: usize = 10;
pub const MAX_VISIBLE_BILL_ROWS: usize = 8;

/// Monotonic millisecond clock usable on both FreeModOS (`target_os = "none"`) and host tests.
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

#[derive(Debug, Clone)]
struct UndoSnapshot {
    accounts: Vec<Account>,
    envelopes: Vec<BudgetEnvelope>,
    transactions: Vec<Transaction>,
    recurring: Vec<RecurringBill>,
    selected_tx_id: Option<u32>,
    selected_bill_id: Option<u32>,
    next_tx_id: u32,
    next_bill_id: u32,
}

pub struct LedgerDocument {
    pub title: String,
    pub month_label: String,
    pub currency: Currency,
    pub tab: ViewTab,
    pub chart_mode: ChartMode,
    pub focus: FocusField,

    pub accounts: Vec<Account>,
    pub envelopes: Vec<BudgetEnvelope>,
    pub transactions: Vec<Transaction>,
    pub recurring: Vec<RecurringBill>,
    pub history: Vec<MonthTrend>,

    pub filter: FilterState,
    pub selected_envelope: usize,
    pub selected_trend_month: usize, // 0..6 (5 = Dec)
    pub selected_tx_id: Option<u32>,
    pub tx_scroll: usize,
    pub selected_bill_id: Option<u32>,
    pub bill_scroll: usize,

    // Live editable text buffers synced with currently selected transaction / bill
    pub tx_amount_buf: String,
    pub bill_amount_buf: String,
    pub bill_day_buf: String,

    pub next_tx_id: u32,
    pub next_bill_id: u32,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl LedgerDocument {
    pub fn new() -> Self {
        let accounts = build_showcase_accounts();
        let envelopes = build_showcase_envelopes();
        let transactions = build_showcase_transactions();
        let recurring = build_showcase_recurring();
        let history = build_showcase_history();
        let selected_tx_id = transactions.last().map(|t| t.id);
        let selected_bill_id = recurring.get(1).or_else(|| recurring.first()).map(|b| b.id);
        let next_tx_id = transactions.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        let next_bill_id = recurring.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        let mut sem_log = SemanticLogger::new("ledgerbook");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "ledgerbook",
            "month=2026-12 accounts=4 envelopes=6 tx=14 Dr=Cr",
        );

        let mut doc = Self {
            title: String::from(SHOWCASE_TITLE),
            month_label: String::from(SHOWCASE_MONTH),
            currency: Currency::Usd,
            tab: ViewTab::Overview,
            chart_mode: ChartMode::Donut,
            focus: FocusField::None,
            accounts,
            envelopes,
            transactions,
            recurring,
            history,
            filter: FilterState::default(),
            selected_envelope: 1, // Food (over budget highlight)
            selected_trend_month: 5, // Dec (live)
            selected_tx_id,
            tx_scroll: 0,
            selected_bill_id,
            bill_scroll: 0,
            tx_amount_buf: String::new(),
            bill_amount_buf: String::new(),
            bill_day_buf: String::new(),
            next_tx_id,
            next_bill_id,
            dirty: false,
            status: String::from("December 2026 Personal & Studio Budget ready · Double-entry Dr=Cr balanced"),
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.sync_editor_buffers();
        doc
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.title = String::from(SHOWCASE_TITLE);
        self.month_label = String::from(SHOWCASE_MONTH);
        self.accounts = build_showcase_accounts();
        self.envelopes = build_showcase_envelopes();
        self.transactions = build_showcase_transactions();
        self.recurring = build_showcase_recurring();
        self.history = build_showcase_history();
        self.filter = FilterState::default();
        self.selected_tx_id = self.transactions.last().map(|t| t.id);
        self.selected_bill_id = self.recurring.get(1).or_else(|| self.recurring.first()).map(|b| b.id);
        self.next_tx_id = self.transactions.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        self.next_bill_id = self.recurring.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        self.tx_scroll = 0;
        self.bill_scroll = 0;
        self.selected_envelope = 1;
        self.selected_trend_month = 5;
        self.dirty = false;
        self.sync_editor_buffers();
        self.status = String::from("Reloaded December 2026 Personal & Studio Budget showcase");
    }

    // ------------------------------------------------------------------------
    // Undo / Redo (24 levels)
    // ------------------------------------------------------------------------

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            accounts: self.accounts.clone(),
            envelopes: self.envelopes.clone(),
            transactions: self.transactions.clone(),
            recurring: self.recurring.clone(),
            selected_tx_id: self.selected_tx_id,
            selected_bill_id: self.selected_bill_id,
            next_tx_id: self.next_tx_id,
            next_bill_id: self.next_bill_id,
        }
    }

    fn apply_snapshot(&mut self, snap: UndoSnapshot) {
        self.accounts = snap.accounts;
        self.envelopes = snap.envelopes;
        self.transactions = snap.transactions;
        self.recurring = snap.recurring;
        self.selected_tx_id = snap.selected_tx_id;
        self.selected_bill_id = snap.selected_bill_id;
        self.next_tx_id = snap.next_tx_id;
        self.next_bill_id = snap.next_bill_id;
        self.ensure_valid_selections();
        self.sync_editor_buffers();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.apply_snapshot(prev);
        self.status = format!("Undo complete ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.apply_snapshot(next);
        self.status = format!("Redo complete ({} steps left)", self.redo_stack.len());
        true
    }

    // ------------------------------------------------------------------------
    // Double-Entry Accounting & Zero-Based Budget Calculations
    // ------------------------------------------------------------------------

    pub fn account_name(&self, id: u32) -> &str {
        self.accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.as_str())
            .unwrap_or("Checking")
    }

    pub fn account_short(&self, id: u32) -> &str {
        self.accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.short_name.as_str())
            .unwrap_or("Check")
    }

    pub fn account_balance_cents(&self, id: u32) -> i64 {
        let mut bal = self
            .accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.opening_cents)
            .unwrap_or(0);
        for tx in &self.transactions {
            let amt = tx.amount_cents.abs();
            match tx.tx_type {
                TxType::Expense => {
                    if tx.account_id == id {
                        bal -= amt;
                    }
                }
                TxType::Income => {
                    if tx.account_id == id {
                        bal += amt;
                    }
                }
                TxType::Transfer => {
                    if tx.account_id == id {
                        bal -= amt;
                    }
                    if tx.transfer_to_id == id {
                        bal += amt;
                    }
                }
            }
        }
        bal
    }

    /// Verify the fundamental double-entry trial balance invariant across opening balances + all transactions.
    pub fn compute_trial_balance(&self) -> TrialBalance {
        let mut total_debits: i64 = 0;
        let mut total_credits: i64 = 0;
        let mut opening_equity: i64 = 0;

        // Opening balance journal entries against Equity:OpeningBalances
        for a in &self.accounts {
            opening_equity += a.opening_cents;
            let mag = a.opening_cents.abs();
            // Positive asset opening = Debit Account, Credit Equity; Negative liability opening = Debit Equity, Credit Account
            total_debits += mag;
            total_credits += mag;
        }

        // Every transaction emits two balanced postings [Dr +A, Cr -A]
        let mut monthly_income: i64 = 0;
        let mut monthly_expense: i64 = 0;
        for tx in &self.transactions {
            let postings = tx.postings(&self.accounts);
            for p in &postings {
                if p.amount_cents >= 0 {
                    total_debits += p.amount_cents;
                } else {
                    total_credits += -p.amount_cents;
                }
            }
            match tx.tx_type {
                TxType::Income => monthly_income += tx.amount_cents.abs(),
                TxType::Expense => monthly_expense += tx.amount_cents.abs(),
                TxType::Transfer => {}
            }
        }

        let net_worth: i64 = self
            .accounts
            .iter()
            .map(|a| self.account_balance_cents(a.id))
            .sum();
        let net_income = monthly_income - monthly_expense;
        let difference = total_debits - total_credits;
        let equity_matches = opening_equity + net_income == net_worth;

        TrialBalance {
            total_debits,
            total_credits,
            difference,
            opening_equity,
            net_income,
            net_worth,
            balanced: difference == 0 && equity_matches,
        }
    }

    pub fn compute_metrics(&self) -> OverviewMetrics {
        let account_balances: Vec<i64> = self
            .accounts
            .iter()
            .map(|a| self.account_balance_cents(a.id))
            .collect();
        let net_worth_cents: i64 = account_balances.iter().copied().sum();

        let mut monthly_income_cents: i64 = 0;
        let mut monthly_expense_cents: i64 = 0;
        let mut cat_spent = [0i64; 6];

        for tx in &self.transactions {
            let amt = tx.amount_cents.abs();
            match tx.tx_type {
                TxType::Income => monthly_income_cents += amt,
                TxType::Expense => {
                    monthly_expense_cents += amt;
                    if let Some(ei) = tx.category.envelope_index() {
                        cat_spent[ei] += amt;
                    }
                }
                TxType::Transfer => {
                    // Transfers tagged SavingsGoal fund the Savings Goal envelope without inflating Expenses
                    if tx.category == Category::SavingsGoal {
                        cat_spent[5] += amt;
                    }
                }
            }
        }

        let monthly_net_cents = monthly_income_cents - monthly_expense_cents;
        let savings_rate_pct = if monthly_income_cents > 0 {
            pct_i32(monthly_net_cents, monthly_income_cents).clamp(-99, 100)
        } else {
            0
        };

        let mut envelopes = Vec::with_capacity(self.envelopes.len());
        let mut total_budgeted_cents: i64 = 0;
        let mut over_budget_count = 0usize;
        for env in &self.envelopes {
            total_budgeted_cents += env.budgeted_cents;
            let spent = env
                .category
                .envelope_index()
                .map(|i| cat_spent[i])
                .unwrap_or(0);
            let remaining = env.budgeted_cents - spent;
            let over_budget = spent > env.budgeted_cents;
            if over_budget {
                over_budget_count += 1;
            }
            let fill_pct = pct_i32(spent, env.budgeted_cents).max(0);
            envelopes.push(EnvelopeStatus {
                category: env.category,
                budgeted_cents: env.budgeted_cents,
                spent_cents: spent,
                remaining_cents: remaining,
                fill_pct,
                over_budget,
            });
        }

        let ready_to_assign_cents = monthly_income_cents - total_budgeted_cents;

        let mut trend = self.history.clone();
        trend.push(MonthTrend {
            label: String::from("Dec"),
            income_cents: monthly_income_cents,
            expense_cents: monthly_expense_cents,
        });

        let trial_balance = self.compute_trial_balance();

        OverviewMetrics {
            net_worth_cents,
            monthly_income_cents,
            monthly_expense_cents,
            monthly_net_cents,
            savings_rate_pct,
            total_budgeted_cents,
            ready_to_assign_cents,
            over_budget_count,
            account_balances,
            envelopes,
            trend,
            trial_balance,
        }
    }

    // ------------------------------------------------------------------------
    // Navigation, Currency & Envelope Controls
    // ------------------------------------------------------------------------

    pub fn set_tab(&mut self, tab: ViewTab) {
        self.tab = tab;
        self.focus = FocusField::None;
        self.sync_editor_buffers();
        self.status = match tab {
            ViewTab::Overview => String::from("Overview & Zero-Based Budget"),
            ViewTab::Ledger => format!("Transactions Ledger ({} entries)", self.transactions.len()),
            ViewTab::Recurring => format!("Subscriptions & Recurring ({} bills)", self.recurring.len()),
        };
    }

    pub fn set_currency(&mut self, cur: Currency) {
        self.currency = cur;
        self.sync_editor_buffers();
        self.status = format!("Currency switched to {} ({})", cur.code(), cur.symbol());
    }

    pub fn toggle_chart_mode(&mut self) {
        self.chart_mode = match self.chart_mode {
            ChartMode::Donut => ChartMode::Bars,
            ChartMode::Bars => ChartMode::Donut,
        };
        self.status = match self.chart_mode {
            ChartMode::Donut => String::from("Category breakdown: Donut Ring + Shares"),
            ChartMode::Bars => String::from("Category breakdown: Budget vs Actual Bars"),
        };
    }

    pub fn adjust_envelope_budget(&mut self, idx: usize, delta_cents: i64) {
        if idx >= self.envelopes.len() {
            return;
        }
        self.push_undo();
        let next = (self.envelopes[idx].budgeted_cents + delta_cents).max(0);
        self.envelopes[idx].budgeted_cents = next;
        self.selected_envelope = idx;
        let name = self.envelopes[idx].category.name();
        self.status = format!(
            "{name} budget set to {}",
            format_money(next, self.currency)
        );
    }

    pub fn set_envelope_budget(&mut self, idx: usize, cents: i64) {
        if idx >= self.envelopes.len() {
            return;
        }
        self.push_undo();
        let clamped = cents.max(0);
        self.envelopes[idx].budgeted_cents = clamped;
        self.selected_envelope = idx;
        let name = self.envelopes[idx].category.name();
        self.status = format!(
            "{name} budget set to {}",
            format_money(clamped, self.currency)
        );
    }

    pub fn set_selected_tx_category(&mut self, cat: Category) {
        if self.selected_tx().is_none() {
            return;
        }
        self.push_undo();
        if let Some(tx) = self.selected_tx_mut() {
            tx.category = cat;
        }
        self.status = format!("Transaction category -> {}", cat.name());
    }

    pub fn set_selected_tx_transfer_dest(&mut self, dest_id: u32) -> bool {
        let Some(cur_acct) = self.selected_tx().map(|t| t.account_id) else {
            return false;
        };
        if dest_id == cur_acct || !self.accounts.iter().any(|a| a.id == dest_id) {
            return false;
        }
        self.push_undo();
        if let Some(tx) = self.selected_tx_mut() {
            tx.transfer_to_id = dest_id;
            tx.tx_type = TxType::Transfer;
        }
        self.status = format!("Transfer destination -> {}", self.account_name(dest_id));
        true
    }

    pub fn jump_to_ledger_filtered(
        &mut self,
        account_id: Option<u32>,
        category: Option<Category>,
        tx_type: Option<TxType>,
        unreconciled_only: bool,
    ) {
        self.filter = FilterState {
            search: String::new(),
            account_id,
            category,
            tx_type,
            unreconciled_only,
        };
        self.tx_scroll = 0;
        self.tab = ViewTab::Ledger;
        self.focus = FocusField::None;
        self.ensure_visible_tx_selection();
        self.sync_editor_buffers();
    }

    // ------------------------------------------------------------------------
    // Transaction Filtering, Selection & CRUD
    // ------------------------------------------------------------------------

    /// Indices into `self.transactions` matching active filters, newest first.
    pub fn filtered_tx_indices(&self) -> Vec<usize> {
        let q = self.filter.search.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .transactions
            .iter()
            .enumerate()
            .filter(|(_, tx)| {
                if let Some(aid) = self.filter.account_id {
                    if tx.account_id != aid && !(tx.tx_type == TxType::Transfer && tx.transfer_to_id == aid) {
                        return false;
                    }
                }
                if let Some(cat) = self.filter.category {
                    if tx.category != cat {
                        return false;
                    }
                }
                if let Some(tt) = self.filter.tx_type {
                    if tx.tx_type != tt {
                        return false;
                    }
                }
                if self.filter.unreconciled_only && tx.reconciled {
                    return false;
                }
                if !q.is_empty() {
                    let acct = self.account_name(tx.account_id).to_ascii_lowercase();
                    let matches = tx.payee.to_ascii_lowercase().contains(&q)
                        || tx.memo.to_ascii_lowercase().contains(&q)
                        || tx.category.name().to_ascii_lowercase().contains(&q)
                        || tx.date.contains(&q)
                        || acct.contains(&q);
                    if !matches {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();
        // Sort newest date first, then highest ID first
        indices.sort_by(|&a, &b| {
            self.transactions[b]
                .date
                .cmp(&self.transactions[a].date)
                .then_with(|| self.transactions[b].id.cmp(&self.transactions[a].id))
        });
        indices
    }

    pub fn visible_tx_indices(&self) -> Vec<usize> {
        let all = self.filtered_tx_indices();
        let max_scroll = all.len().saturating_sub(MAX_VISIBLE_TX_ROWS);
        let start = self.tx_scroll.min(max_scroll);
        all.into_iter().skip(start).take(MAX_VISIBLE_TX_ROWS).collect()
    }

    pub fn scroll_tx(&mut self, delta: i32) {
        let total = self.filtered_tx_indices().len();
        let max_scroll = total.saturating_sub(MAX_VISIBLE_TX_ROWS);
        if delta < 0 {
            self.tx_scroll = self.tx_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.tx_scroll = (self.tx_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn selected_tx(&self) -> Option<&Transaction> {
        let id = self.selected_tx_id?;
        self.transactions.iter().find(|t| t.id == id)
    }

    pub fn selected_tx_mut(&mut self) -> Option<&mut Transaction> {
        let id = self.selected_tx_id?;
        self.transactions.iter_mut().find(|t| t.id == id)
    }

    pub fn select_tx(&mut self, id: u32) {
        if self.transactions.iter().any(|t| t.id == id) {
            self.selected_tx_id = Some(id);
            self.sync_editor_buffers();
        }
    }

    pub fn ensure_visible_tx_selection(&mut self) {
        let vis = self.filtered_tx_indices();
        if let Some(sel) = self.selected_tx_id {
            if vis.iter().any(|&i| self.transactions[i].id == sel) {
                return;
            }
        }
        self.selected_tx_id = vis.first().map(|&i| self.transactions[i].id);
    }

    fn ensure_valid_selections(&mut self) {
        self.ensure_visible_tx_selection();
        if let Some(bid) = self.selected_bill_id {
            if !self.recurring.iter().any(|b| b.id == bid) {
                self.selected_bill_id = self.recurring.first().map(|b| b.id);
            }
        } else {
            self.selected_bill_id = self.recurring.first().map(|b| b.id);
        }
    }

    pub fn sync_editor_buffers(&mut self) {
        let cur = self.currency;
        if let Some(tx) = self.selected_tx() {
            self.tx_amount_buf = format_amount_editable(tx.amount_cents, cur);
        } else {
            self.tx_amount_buf.clear();
        }
        if let Some((amt, day)) = self.selected_bill().map(|b| (b.amount_cents, b.due_day)) {
            self.bill_amount_buf = format_amount_editable(amt, cur);
            self.bill_day_buf = format!("{day}");
        } else {
            self.bill_amount_buf.clear();
            self.bill_day_buf.clear();
        }
    }

    pub fn add_transaction(&mut self) -> u32 {
        self.push_undo();
        let id = self.next_tx_id;
        self.next_tx_id += 1;
        let acct = self.filter.account_id.unwrap_or(ACCT_CHECKING);
        let cat = self.filter.category.unwrap_or(Category::Food);
        let tx_type = self.filter.tx_type.unwrap_or(if cat == Category::Income {
            TxType::Income
        } else {
            TxType::Expense
        });
        let tx = Transaction {
            id,
            date: String::from("2026-12-22"),
            account_id: acct,
            transfer_to_id: if acct == ACCT_SAVINGS { ACCT_CHECKING } else { ACCT_SAVINGS },
            payee: format!("New Entry #{id}"),
            category: cat,
            memo: String::from("Manual ledger entry"),
            amount_cents: 4_500, // $45.00 default
            tx_type,
            reconciled: false,
        };
        self.transactions.push(tx);
        self.selected_tx_id = Some(id);
        self.tx_scroll = 0;
        self.tab = ViewTab::Ledger;
        self.sync_editor_buffers();
        self.status = format!("Added double-entry transaction #{id}");
        id
    }

    pub fn duplicate_selected_tx(&mut self) -> Option<u32> {
        let orig = self.selected_tx()?.clone();
        self.push_undo();
        let id = self.next_tx_id;
        self.next_tx_id += 1;
        let mut copy = orig;
        copy.id = id;
        copy.reconciled = false;
        copy.payee = format!("{} (Copy)", copy.payee);
        self.transactions.push(copy);
        self.selected_tx_id = Some(id);
        self.sync_editor_buffers();
        self.status = format!("Duplicated transaction -> #{id}");
        Some(id)
    }

    pub fn delete_selected_tx(&mut self) -> bool {
        let Some(id) = self.selected_tx_id else {
            return false;
        };
        let Some(pos) = self.transactions.iter().position(|t| t.id == id) else {
            return false;
        };
        self.push_undo();
        let removed = self.transactions.remove(pos);
        self.ensure_visible_tx_selection();
        self.sync_editor_buffers();
        self.status = format!("Deleted transaction #{}: {}", removed.id, removed.payee);
        true
    }

    pub fn toggle_tx_reconcile(&mut self, id: u32) -> bool {
        let Some(pos) = self.transactions.iter().position(|t| t.id == id) else {
            return false;
        };
        self.push_undo();
        let next = !self.transactions[pos].reconciled;
        self.transactions[pos].reconciled = next;
        let payee = self.transactions[pos].payee.clone();
        self.status = format!(
            "{} marked {}",
            payee,
            if next { "Reconciled" } else { "Pending" }
        );
        true
    }

    pub fn set_selected_tx_type(&mut self, ty: TxType) {
        if self.selected_tx().is_none() {
            return;
        }
        self.push_undo();
        if let Some(tx) = self.selected_tx_mut() {
            tx.tx_type = ty;
            if ty == TxType::Income {
                tx.category = Category::Income;
            } else if ty == TxType::Transfer {
                if tx.transfer_to_id == tx.account_id {
                    tx.transfer_to_id = if tx.account_id == ACCT_SAVINGS {
                        ACCT_CHECKING
                    } else {
                        ACCT_SAVINGS
                    };
                }
            } else if tx.category == Category::Income {
                tx.category = Category::Food;
            }
        }
        self.status = format!("Transaction type -> {}", ty.label());
    }

    pub fn set_selected_tx_account(&mut self, account_id: u32) {
        if self.selected_tx().is_none() {
            return;
        }
        self.push_undo();
        if let Some(tx) = self.selected_tx_mut() {
            tx.account_id = account_id;
            if tx.tx_type == TxType::Transfer && tx.transfer_to_id == account_id {
                tx.transfer_to_id = if account_id == ACCT_SAVINGS {
                    ACCT_CHECKING
                } else {
                    ACCT_SAVINGS
                };
            }
        }
        self.status = format!("Transaction account -> {}", self.account_name(account_id));
    }

    pub fn cycle_selected_tx_category(&mut self) {
        if self.selected_tx().is_none() {
            return;
        }
        self.push_undo();
        let next_cat = if let Some(tx) = self.selected_tx_mut() {
            tx.category = tx.category.next();
            tx.category
        } else {
            return;
        };
        self.status = format!("Transaction category -> {}", next_cat.name());
    }

    pub fn cycle_selected_tx_transfer_dest(&mut self) {
        let Some(cur_acct) = self.selected_tx().map(|t| t.account_id) else {
            return;
        };
        let ids: Vec<u32> = self.accounts.iter().map(|a| a.id).collect();
        if ids.len() < 2 {
            return;
        }
        self.push_undo();
        let next_id = if let Some(tx) = self.selected_tx_mut() {
            let pos = ids.iter().position(|&id| id == tx.transfer_to_id).unwrap_or(0);
            let mut cand = ids[(pos + 1) % ids.len()];
            if cand == cur_acct {
                cand = ids[(pos + 2) % ids.len()];
            }
            tx.transfer_to_id = cand;
            tx.tx_type = TxType::Transfer;
            cand
        } else {
            return;
        };
        self.status = format!("Transfer destination -> {}", self.account_name(next_id));
    }

    pub fn apply_tx_amount_str(&mut self, s: &str) -> bool {
        self.tx_amount_buf = String::from(s);
        let Some(cents) = parse_amount_in_currency(s, self.currency) else {
            return false;
        };
        if self.selected_tx().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(tx) = self.selected_tx_mut() {
            tx.amount_cents = cents.max(1);
        }
        self.status = format!("Updated amount -> {}", format_money(cents.max(1), self.currency));
        true
    }

    pub fn reset_filters(&mut self) {
        self.filter = FilterState::default();
        self.tx_scroll = 0;
        self.ensure_visible_tx_selection();
        self.sync_editor_buffers();
        self.status = String::from("Cleared all ledger filters");
    }

    // ------------------------------------------------------------------------
    // Subscriptions & Recurring Bills
    // ------------------------------------------------------------------------

    pub fn visible_bill_indices(&self) -> Vec<usize> {
        let max_scroll = self.recurring.len().saturating_sub(MAX_VISIBLE_BILL_ROWS);
        let start = self.bill_scroll.min(max_scroll);
        (start..self.recurring.len()).take(MAX_VISIBLE_BILL_ROWS).collect()
    }

    pub fn scroll_bills(&mut self, delta: i32) {
        let max_scroll = self.recurring.len().saturating_sub(MAX_VISIBLE_BILL_ROWS);
        if delta < 0 {
            self.bill_scroll = self.bill_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.bill_scroll = (self.bill_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn selected_bill(&self) -> Option<&RecurringBill> {
        let id = self.selected_bill_id?;
        self.recurring.iter().find(|b| b.id == id)
    }

    pub fn selected_bill_mut(&mut self) -> Option<&mut RecurringBill> {
        let id = self.selected_bill_id?;
        self.recurring.iter_mut().find(|b| b.id == id)
    }

    pub fn select_bill(&mut self, id: u32) {
        if self.recurring.iter().any(|b| b.id == id) {
            self.selected_bill_id = Some(id);
            self.sync_editor_buffers();
        }
    }

    pub fn recurring_monthly_burn_cents(&self) -> i64 {
        self.recurring
            .iter()
            .filter(|b| b.active)
            .map(|b| b.amount_cents.abs())
            .sum()
    }

    pub fn recurring_due_summary(&self) -> (usize, i64) {
        let mut count = 0usize;
        let mut total = 0i64;
        for b in &self.recurring {
            if b.active && !b.posted_this_month {
                count += 1;
                total += b.amount_cents.abs();
            }
        }
        (count, total)
    }

    /// One-click post all active unposted recurring bills as real double-entry transactions.
    pub fn post_due_bills(&mut self) -> usize {
        let (due_cnt, _) = self.recurring_due_summary();
        if due_cnt == 0 {
            self.status = String::from("All active recurring bills are already posted for Dec 2026");
            return 0;
        }
        self.push_undo();
        let mut posted = 0usize;
        let mut total_cents = 0i64;
        for i in 0..self.recurring.len() {
            if self.recurring[i].active && !self.recurring[i].posted_this_month {
                let b = self.recurring[i].clone();
                let id = self.next_tx_id;
                self.next_tx_id += 1;
                let date = format!("{}-{:02}", self.month_label, b.due_day.clamp(1, 28));
                self.transactions.push(Transaction {
                    id,
                    date,
                    account_id: b.account_id,
                    transfer_to_id: ACCT_SAVINGS,
                    payee: b.name.clone(),
                    category: b.category,
                    memo: format!("Auto-posted recurring bill (Day {:02})", b.due_day),
                    amount_cents: b.amount_cents.abs(),
                    tx_type: TxType::Expense,
                    reconciled: false,
                });
                self.recurring[i].posted_this_month = true;
                self.selected_tx_id = Some(id);
                posted += 1;
                total_cents += b.amount_cents.abs();
            }
        }
        self.sync_editor_buffers();
        self.status = format!(
            "Posted {posted} due bill(s) totaling {} to ledger",
            format_money(total_cents, self.currency)
        );
        posted
    }

    pub fn post_single_bill(&mut self, bill_id: u32) -> bool {
        let Some(pos) = self.recurring.iter().position(|b| b.id == bill_id) else {
            return false;
        };
        if self.recurring[pos].posted_this_month {
            self.status = format!("{} already posted this month", self.recurring[pos].name);
            return false;
        }
        self.push_undo();
        let b = self.recurring[pos].clone();
        let id = self.next_tx_id;
        self.next_tx_id += 1;
        let date = format!("{}-{:02}", self.month_label, b.due_day.clamp(1, 28));
        self.transactions.push(Transaction {
            id,
            date,
            account_id: b.account_id,
            transfer_to_id: ACCT_SAVINGS,
            payee: b.name.clone(),
            category: b.category,
            memo: format!("Posted recurring bill (Day {:02})", b.due_day),
            amount_cents: b.amount_cents.abs(),
            tx_type: TxType::Expense,
            reconciled: false,
        });
        self.recurring[pos].posted_this_month = true;
        self.selected_tx_id = Some(id);
        self.sync_editor_buffers();
        self.status = format!(
            "Posted {} ({}) to ledger",
            b.name,
            format_money(b.amount_cents, self.currency)
        );
        true
    }

    pub fn reset_recurring_cycle(&mut self) {
        self.push_undo();
        for b in &mut self.recurring {
            b.posted_this_month = false;
        }
        self.status = String::from("Reset monthly posted status for all recurring bills");
    }

    pub fn toggle_bill_active(&mut self, bill_id: u32) -> bool {
        let Some(pos) = self.recurring.iter().position(|b| b.id == bill_id) else {
            return false;
        };
        self.push_undo();
        let next = !self.recurring[pos].active;
        self.recurring[pos].active = next;
        let name = self.recurring[pos].name.clone();
        self.status = format!("{} -> {}", name, if next { "Active" } else { "Paused" });
        true
    }

    pub fn toggle_bill_posted(&mut self, bill_id: u32) -> bool {
        let Some(pos) = self.recurring.iter().position(|b| b.id == bill_id) else {
            return false;
        };
        self.push_undo();
        let next = !self.recurring[pos].posted_this_month;
        self.recurring[pos].posted_this_month = next;
        let name = self.recurring[pos].name.clone();
        self.status = format!("{} -> {}", name, if next { "Posted" } else { "Due" });
        true
    }

    pub fn add_recurring_bill(&mut self) -> u32 {
        self.push_undo();
        let id = self.next_bill_id;
        self.next_bill_id += 1;
        self.recurring.push(RecurringBill {
            id,
            name: format!("New Subscription #{id}"),
            account_id: ACCT_CHECKING,
            category: Category::Subscriptions,
            amount_cents: 2_900, // $29.00
            due_day: 24,
            active: true,
            posted_this_month: false,
        });
        self.selected_bill_id = Some(id);
        self.sync_editor_buffers();
        self.status = format!("Added recurring bill #{id}");
        id
    }

    pub fn delete_selected_bill(&mut self) -> bool {
        let Some(id) = self.selected_bill_id else {
            return false;
        };
        let Some(pos) = self.recurring.iter().position(|b| b.id == id) else {
            return false;
        };
        self.push_undo();
        let removed = self.recurring.remove(pos);
        self.selected_bill_id = self.recurring.first().map(|b| b.id);
        self.sync_editor_buffers();
        self.status = format!("Deleted recurring bill: {}", removed.name);
        true
    }

    pub fn apply_bill_amount_str(&mut self, s: &str) -> bool {
        self.bill_amount_buf = String::from(s);
        let Some(cents) = parse_amount_in_currency(s, self.currency) else {
            return false;
        };
        if self.selected_bill().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(b) = self.selected_bill_mut() {
            b.amount_cents = cents.max(1);
        }
        self.status = format!("Updated bill amount -> {}", format_money(cents.max(1), self.currency));
        true
    }

    pub fn apply_bill_day_str(&mut self, s: &str) -> bool {
        self.bill_day_buf = String::from(s);
        let Ok(d) = s.trim().parse::<u8>() else {
            return false;
        };
        if self.selected_bill().is_none() {
            return false;
        }
        let clamped = d.clamp(1, 28);
        self.push_undo();
        if let Some(b) = self.selected_bill_mut() {
            b.due_day = clamped;
        }
        self.status = format!("Updated due day -> Day {clamped:02}");
        true
    }

    // ------------------------------------------------------------------------
    // Filesystem Save / Load / Export / Import (`studio-io`)
    // ------------------------------------------------------------------------

    #[cfg(test)]
    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        self.save_json_to_fs_as(fs, LogActor::App)
    }

    pub fn save_json_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<(), String> {
        let json = serialize_ledger_json(self);
        match fs.write_file(DEFAULT_JSON_PATH, json.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {} ({} bytes)", DEFAULT_JSON_PATH, json.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "file.save_json",
                    DEFAULT_JSON_PATH,
                    &format!("{} tx, {}B", self.transactions.len(), json.len()),
                );
                Ok(())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.save_json", DEFAULT_JSON_PATH, &e);
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        self.load_json_from_fs_as(fs, LogActor::App)
    }

    pub fn load_json_from_fs_as(
        &mut self,
        fs: &dyn FsBackend,
        actor: LogActor,
    ) -> Result<(), String> {
        let bytes = match fs.read_file(DEFAULT_JSON_PATH, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.load_json", DEFAULT_JSON_PATH, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log.log_error(now_ms(), 0, "file.load_json", DEFAULT_JSON_PATH, &err);
                return Err(err);
            }
        };
        let parsed = match deserialize_ledger_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.load_json", DEFAULT_JSON_PATH, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.title = parsed.title;
        self.month_label = parsed.month_label;
        self.currency = parsed.currency;
        self.accounts = parsed.accounts;
        if !parsed.envelopes.is_empty() {
            self.envelopes = parsed.envelopes;
        }
        self.transactions = parsed.transactions;
        self.recurring = parsed.recurring;
        if !parsed.history.is_empty() {
            self.history = parsed.history;
        }
        self.next_tx_id = self.transactions.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        self.next_bill_id = self.recurring.iter().map(|b| b.id).max().unwrap_or(0) + 1;
        self.ensure_valid_selections();
        self.sync_editor_buffers();
        self.dirty = false;
        self.status = format!("Loaded {} ({} tx)", DEFAULT_JSON_PATH, self.transactions.len());
        self.sem_log.log_file(
            now_ms(),
            actor,
            "file.load_json",
            DEFAULT_JSON_PATH,
            &format!("{} tx", self.transactions.len()),
        );
        Ok(())
    }

    #[cfg(test)]
    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        self.export_csv_to_fs_as(fs, LogActor::App)
    }

    pub fn export_csv_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<(), String> {
        let csv = export_csv(self);
        match fs.write_file(DEFAULT_CSV_PATH, csv.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported CSV -> {} ({} bytes)", DEFAULT_CSV_PATH, csv.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "export.csv",
                    DEFAULT_CSV_PATH,
                    &format!("{}B", csv.len()),
                );
                Ok(())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.csv", DEFAULT_CSV_PATH, &e);
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        self.export_pdf_to_fs_as(fs, LogActor::App)
    }

    pub fn export_pdf_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<(), String> {
        let pdf = export_monthly_statement_pdf(self);
        match fs.write_file(DEFAULT_PDF_PATH, &pdf) {
            Ok(()) => {
                self.status = format!("Exported A4 PDF -> {} ({} bytes)", DEFAULT_PDF_PATH, pdf.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "export.pdf",
                    DEFAULT_PDF_PATH,
                    &format!("{}B", pdf.len()),
                );
                Ok(())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.pdf", DEFAULT_PDF_PATH, &e);
                Err(e)
            }
        }
    }

    pub fn append_imported_transactions(&mut self, items: Vec<ImportedTx>, source_label: &str) -> usize {
        if items.is_empty() {
            return 0;
        }
        self.push_undo();
        let count = items.len();
        for item in items {
            let id = self.next_tx_id;
            self.next_tx_id += 1;
            let acct_id = resolve_account_id(&self.accounts, &item.account_hint);
            self.transactions.push(Transaction {
                id,
                date: item.date,
                account_id: acct_id,
                transfer_to_id: if acct_id == ACCT_SAVINGS { ACCT_CHECKING } else { ACCT_SAVINGS },
                payee: item.payee,
                category: item.category,
                memo: item.memo,
                amount_cents: item.amount_cents.abs(),
                tx_type: item.tx_type,
                reconciled: item.reconciled,
            });
            self.selected_tx_id = Some(id);
        }
        self.tx_scroll = 0;
        self.sync_editor_buffers();
        self.status = format!("Imported {count} transaction(s) from {source_label}");
        count
    }

    /// Import bank transactions from `/home/bank_import.ofx`, `/home/bank_import.qif`,
    /// `/home/bank_import.csv`, or `/home/ledger_export.csv` (auto-detecting OFX/QIF/CSV).
    #[cfg(test)]
    pub fn import_bank_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        self.import_bank_from_fs_as(fs, LogActor::App)
    }

    pub fn import_bank_from_fs_as(
        &mut self,
        fs: &dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        const CANDIDATES: [&str; 4] = [
            "/home/bank_import.ofx",
            "/home/bank_import.qif",
            "/home/bank_import.csv",
            DEFAULT_CSV_PATH,
        ];
        for path in CANDIDATES {
            if let Ok(bytes) = fs.read_file(path, 512 * 1024) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    if let Ok((fmt, items)) = parse_bank_auto(text) {
                        let n = self.append_imported_transactions(items, &format!("{fmt} ({path})"));
                        self.sem_log.log_file(
                            now_ms(),
                            actor,
                            "import.bank",
                            path,
                            &format!("{fmt} {n} tx"),
                        );
                        return Ok(n);
                    }
                }
            }
        }
        let err = String::from("No /home/bank_import.{ofx,qif,csv} or /home/ledger_export.csv found");
        self.sem_log.log_error(now_ms(), 0, "import.bank", "/home/bank_import.*", &err);
        Err(err)
    }
}
