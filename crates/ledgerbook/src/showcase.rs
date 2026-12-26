//! LedgerBook — Preloaded "December 2026 Personal & Studio Budget" showcase dataset.
//! Features 4 accounts, 6 zero-based budget envelopes (with 2 over-budget alerts),
//! 14 realistic double-entry transactions, 6 recurring monthly bills, and 5 prior months.

use alloc::{string::String, vec, vec::Vec};

use crate::model::{
    Account, AccountKind, BudgetEnvelope, Category, MonthTrend, RecurringBill, Transaction, TxType,
};

pub const SHOWCASE_TITLE: &str = "December 2026 Personal & Studio Budget";
pub const SHOWCASE_MONTH: &str = "2026-12";

pub const ACCT_CHECKING: u32 = 1;
pub const ACCT_SAVINGS: u32 = 2;
pub const ACCT_CREDIT: u32 = 3;
pub const ACCT_BUSINESS: u32 = 4;

pub fn build_showcase_accounts() -> Vec<Account> {
    vec![
        Account {
            id: ACCT_CHECKING,
            name: String::from("Checking"),
            short_name: String::from("Check"),
            kind: AccountKind::Asset,
            opening_cents: 485_000, // $4,850.00
            accent_rgb: 0x3B82F6,
        },
        Account {
            id: ACCT_SAVINGS,
            name: String::from("Savings"),
            short_name: String::from("Save"),
            kind: AccountKind::Asset,
            opening_cents: 1_820_000, // $18,200.00
            accent_rgb: 0x10B981,
        },
        Account {
            id: ACCT_CREDIT,
            name: String::from("Credit Card"),
            short_name: String::from("Card"),
            kind: AccountKind::Liability,
            opening_cents: -42_000, // -$420.00 balance owed
            accent_rgb: 0xF59E0B,
        },
        Account {
            id: ACCT_BUSINESS,
            name: String::from("Business Cash"),
            short_name: String::from("Biz"),
            kind: AccountKind::Asset,
            opening_cents: 765_000, // $7,650.00
            accent_rgb: 0x8B5CF6,
        },
    ]
}

pub fn build_showcase_envelopes() -> Vec<BudgetEnvelope> {
    vec![
        BudgetEnvelope {
            category: Category::Housing,
            budgeted_cents: 195_000, // $1,950.00 (spent $1,895.00 -> 97%)
        },
        BudgetEnvelope {
            category: Category::Food,
            budgeted_cents: 65_000, // $650.00 (spent $725.00 -> 112% OVER!)
        },
        BudgetEnvelope {
            category: Category::CloudAi,
            budgeted_cents: 40_000, // $400.00 (spent $483.00 -> 121% OVER!)
        },
        BudgetEnvelope {
            category: Category::Transport,
            budgeted_cents: 28_000, // $280.00 (spent $212.00 -> 76%)
        },
        BudgetEnvelope {
            category: Category::Subscriptions,
            budgeted_cents: 18_000, // $180.00 (spent $89.00 -> 49%)
        },
        BudgetEnvelope {
            category: Category::SavingsGoal,
            budgeted_cents: 180_000, // $1,800.00 (allocated $1,400.00 -> 78%)
        },
    ]
}

pub fn build_showcase_transactions() -> Vec<Transaction> {
    vec![
        Transaction {
            id: 1,
            date: String::from("2026-12-01"),
            account_id: ACCT_CHECKING,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("TechCraft Studio Payroll"),
            category: Category::Income,
            memo: String::from("Dec bi-monthly engineering salary"),
            amount_cents: 420_000, // +$4,200.00
            tx_type: TxType::Income,
            reconciled: true,
        },
        Transaction {
            id: 2,
            date: String::from("2026-12-01"),
            account_id: ACCT_CHECKING,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Parkview Lofts Rent"),
            category: Category::Housing,
            memo: String::from("December apartment & studio lease"),
            amount_cents: 175_000, // -$1,750.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 3,
            date: String::from("2026-12-02"),
            account_id: ACCT_CHECKING,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Metro Power & Fiber"),
            category: Category::Housing,
            memo: String::from("Electricity + 1Gbps fiber line"),
            amount_cents: 14_500, // -$145.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 4,
            date: String::from("2026-12-03"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Trader Joe's Market"),
            category: Category::Food,
            memo: String::from("Weekly pantry & fresh produce"),
            amount_cents: 24_850, // -$248.50
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 5,
            date: String::from("2026-12-04"),
            account_id: ACCT_BUSINESS,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Northstar UX Retainer"),
            category: Category::Income,
            memo: String::from("Invoice #2026-118 milestone paid"),
            amount_cents: 165_000, // +$1,650.00
            tx_type: TxType::Income,
            reconciled: true,
        },
        Transaction {
            id: 6,
            date: String::from("2026-12-05"),
            account_id: ACCT_BUSINESS,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("CloudGPU & Vertex API"),
            category: Category::CloudAi,
            memo: String::from("Inference cluster & build runners"),
            amount_cents: 28_500, // -$285.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 7,
            date: String::from("2026-12-07"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Metro Transit & Fuel"),
            category: Category::Transport,
            memo: String::from("Monthly commuter pass & fuel"),
            amount_cents: 11_800, // -$118.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 8,
            date: String::from("2026-12-09"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Blue Bottle & Bistro"),
            category: Category::Food,
            memo: String::from("Client lunch & espresso beans"),
            amount_cents: 19_200, // -$192.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 9,
            date: String::from("2026-12-10"),
            account_id: ACCT_BUSINESS,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("LLM API & Vector DB"),
            category: Category::CloudAi,
            memo: String::from("Dec spike in eval tokens"),
            amount_cents: 19_800, // -$198.00
            tx_type: TxType::Expense,
            reconciled: false,
        },
        Transaction {
            id: 10,
            date: String::from("2026-12-12"),
            account_id: ACCT_BUSINESS,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("AppStore Q4 Royalty"),
            category: Category::Income,
            memo: String::from("Indie tools license payout"),
            amount_cents: 55_000, // +$550.00
            tx_type: TxType::Income,
            reconciled: true,
        },
        Transaction {
            id: 11,
            date: String::from("2026-12-14"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("JetBrains & Figma Pro"),
            category: Category::Subscriptions,
            memo: String::from("IDE + design tool seats"),
            amount_cents: 8_900, // -$89.00
            tx_type: TxType::Expense,
            reconciled: true,
        },
        Transaction {
            id: 12,
            date: String::from("2026-12-16"),
            account_id: ACCT_CHECKING,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Auto-Save Reserve Transfer"),
            category: Category::SavingsGoal,
            memo: String::from("Monthly emergency & tax goal sweep"),
            amount_cents: 140_000, // $1,400.00 Checking -> Savings
            tx_type: TxType::Transfer,
            reconciled: true,
        },
        Transaction {
            id: 13,
            date: String::from("2026-12-18"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Whole Foods & Ramen Lab"),
            category: Category::Food,
            memo: String::from("Team dinner & weekend groceries"),
            amount_cents: 28_450, // -$284.50
            tx_type: TxType::Expense,
            reconciled: false,
        },
        Transaction {
            id: 14,
            date: String::from("2026-12-21"),
            account_id: ACCT_CREDIT,
            transfer_to_id: ACCT_SAVINGS,
            payee: String::from("Airport Rail & EV Charge"),
            category: Category::Transport,
            memo: String::from("Express rail + fast charger"),
            amount_cents: 9_400, // -$94.00
            tx_type: TxType::Expense,
            reconciled: false,
        },
    ]
}

pub fn build_showcase_recurring() -> Vec<RecurringBill> {
    vec![
        RecurringBill {
            id: 1,
            name: String::from("Parkview Lofts Rent"),
            account_id: ACCT_CHECKING,
            category: Category::Housing,
            amount_cents: 175_000, // $1,750.00
            due_day: 1,
            active: true,
            posted_this_month: true,
        },
        RecurringBill {
            id: 2,
            name: String::from("CloudGPU Pro Cluster"),
            account_id: ACCT_BUSINESS,
            category: Category::CloudAi,
            amount_cents: 14_900, // $149.00
            due_day: 25,
            active: true,
            posted_this_month: false,
        },
        RecurringBill {
            id: 3,
            name: String::from("GitHub Team & Cloud DNS"),
            account_id: ACCT_BUSINESS,
            category: Category::Subscriptions,
            amount_cents: 4_200, // $42.00
            due_day: 26,
            active: true,
            posted_this_month: false,
        },
        RecurringBill {
            id: 4,
            name: String::from("Mobile 5G & Backup Fiber"),
            account_id: ACCT_CHECKING,
            category: Category::Housing,
            amount_cents: 6_500, // $65.00
            due_day: 27,
            active: true,
            posted_this_month: false,
        },
        RecurringBill {
            id: 5,
            name: String::from("Spotify & Media Bundle"),
            account_id: ACCT_CREDIT,
            category: Category::Subscriptions,
            amount_cents: 3_400, // $34.00
            due_day: 28,
            active: true,
            posted_this_month: false,
        },
        RecurringBill {
            id: 6,
            name: String::from("Studio Co-Work Day Pass"),
            account_id: ACCT_BUSINESS,
            category: Category::Transport,
            amount_cents: 7_500, // $75.00
            due_day: 29,
            active: false,
            posted_this_month: false,
        },
    ]
}

/// Five historical months (`Jul`..`Nov`); `Dec` is appended live from current ledger transactions.
pub fn build_showcase_history() -> Vec<MonthTrend> {
    vec![
        MonthTrend {
            label: String::from("Jul"),
            income_cents: 560_000,
            expense_cents: 368_000,
        },
        MonthTrend {
            label: String::from("Aug"),
            income_cents: 595_000,
            expense_cents: 382_000,
        },
        MonthTrend {
            label: String::from("Sep"),
            income_cents: 580_000,
            expense_cents: 351_000,
        },
        MonthTrend {
            label: String::from("Oct"),
            income_cents: 615_000,
            expense_cents: 394_000,
        },
        MonthTrend {
            label: String::from("Nov"),
            income_cents: 605_000,
            expense_cents: 362_000,
        },
    ]
}
