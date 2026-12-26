//! LedgerBook — Pure-integer data model, double-entry postings, currency formatting,
//! and zero-float math utilities.

use alloc::{format, string::String, vec::Vec};

pub const ACCOUNT_COUNT: usize = 4;
pub const ENVELOPE_COUNT: usize = 6;
pub const TREND_MONTHS: usize = 6;

/// Display & input currency (all canonical amounts stored internally as integer USD cents `i64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Usd,
    Krw,
    Eur,
}

impl Currency {
    pub const ALL: [Self; 3] = [Self::Usd, Self::Krw, Self::Eur];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Krw => "KRW",
            Self::Eur => "EUR",
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Krw => "₩",
            Self::Eur => "€",
        }
    }

    /// ASCII-safe prefix for PDF Base-14 Helvetica rendering.
    pub const fn ascii_prefix(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Krw => "KRW ",
            Self::Eur => "EUR ",
        }
    }

    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Usd => "USD $",
            Self::Krw => "KRW ₩",
            Self::Eur => "EUR €",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "KRW" => Self::Krw,
            "EUR" => Self::Eur,
            _ => Self::Usd,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Krw,
            2 => Self::Eur,
            _ => Self::Usd,
        }
    }
}

/// Convert canonical USD cents into display minor units for the chosen currency (pure integer).
/// - `USD`: 1:1 cents (`100` -> `$1.00`)
/// - `KRW`: 1 USD = 1,350 KRW whole won (`100` -> `₩1,350`)
/// - `EUR`: 1 USD = 0.92 EUR cents (`100` -> `€0.92`)
#[inline]
pub fn usd_cents_to_display_units(cents: i64, cur: Currency) -> i64 {
    match cur {
        Currency::Usd => cents,
        Currency::Krw => {
            let scaled = cents.saturating_mul(1350);
            if scaled >= 0 {
                (scaled.saturating_add(50)) / 100
            } else {
                (scaled.saturating_sub(50)) / 100
            }
        }
        Currency::Eur => {
            let scaled = cents.saturating_mul(92);
            if scaled >= 0 {
                (scaled.saturating_add(50)) / 100
            } else {
                (scaled.saturating_sub(50)) / 100
            }
        }
    }
}

/// Convert display minor units back into canonical USD cents (pure integer).
#[inline]
pub fn display_units_to_usd_cents(units: i64, cur: Currency) -> i64 {
    match cur {
        Currency::Usd => units,
        Currency::Krw => {
            let scaled = units.saturating_mul(100);
            if scaled >= 0 {
                (scaled.saturating_add(675)) / 1350
            } else {
                (scaled.saturating_sub(675)) / 1350
            }
        }
        Currency::Eur => {
            let scaled = units.saturating_mul(100);
            if scaled >= 0 {
                (scaled.saturating_add(46)) / 92
            } else {
                (scaled.saturating_sub(46)) / 92
            }
        }
    }
}

/// Format an unsigned integer with `,` thousand separators.
pub fn format_with_commas(val: u64) -> String {
    let raw = format!("{val}");
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn format_money_inner(cents: i64, cur: Currency, prefix: &str, force_plus: bool) -> String {
    let units = usd_cents_to_display_units(cents, cur);
    let sign = if units < 0 {
        "-"
    } else if force_plus && units > 0 {
        "+"
    } else {
        ""
    };
    let mag = units.unsigned_abs();
    match cur {
        Currency::Krw => format!("{sign}{prefix}{}", format_with_commas(mag)),
        Currency::Usd | Currency::Eur => {
            let whole = mag / 100;
            let frac = mag % 100;
            format!("{sign}{prefix}{}.{:02}", format_with_commas(whole), frac)
        }
    }
}

/// Format canonical USD cents using UTF-8 currency symbol (`$`, `₩`, `€`).
pub fn format_money(cents: i64, cur: Currency) -> String {
    format_money_inner(cents, cur, cur.symbol(), false)
}

/// Format canonical USD cents with explicit `+` / `-` sign.
pub fn format_money_signed(cents: i64, cur: Currency) -> String {
    format_money_inner(cents, cur, cur.symbol(), true)
}

/// Format canonical USD cents using ASCII currency prefix (safe for PDF Base-14 fonts).
pub fn format_money_ascii(cents: i64, cur: Currency) -> String {
    format_money_inner(cents, cur, cur.ascii_prefix(), false)
}

/// Compact representation for tight chart axes/donuts (e.g. `$3.4k`, `₩4.6M`, `€3.1k`).
pub fn format_money_compact(cents: i64, cur: Currency) -> String {
    let units = usd_cents_to_display_units(cents, cur);
    let sign = if units < 0 { "-" } else { "" };
    let mag = units.unsigned_abs();
    let sym = cur.symbol();
    match cur {
        Currency::Krw => {
            if mag >= 1_000_000 {
                let tenths = (mag + 50_000) / 100_000;
                format!("{sign}{sym}{}.{}M", tenths / 10, tenths % 10)
            } else if mag >= 10_000 {
                let k = (mag + 500) / 1_000;
                format!("{sign}{sym}{k}k")
            } else {
                format!("{sign}{sym}{}", format_with_commas(mag))
            }
        }
        Currency::Usd | Currency::Eur => {
            let whole = mag / 100;
            if whole >= 1_000_000 {
                let tenths = (whole + 50_000) / 100_000;
                format!("{sign}{sym}{}.{}M", tenths / 10, tenths % 10)
            } else if whole >= 1_000 {
                let tenths = (whole + 50) / 100;
                format!("{sign}{sym}{}.{}k", tenths / 10, tenths % 10)
            } else {
                format!("{sign}{sym}{whole}")
            }
        }
    }
}

/// Format canonical cents as editable plain numeric input for the active currency (no symbol/commas).
pub fn format_amount_editable(cents: i64, cur: Currency) -> String {
    let units = usd_cents_to_display_units(cents.abs(), cur).unsigned_abs();
    match cur {
        Currency::Krw => format!("{units}"),
        Currency::Usd | Currency::Eur => format!("{}.{:02}", units / 100, units % 100),
    }
}

/// Pure-integer parser for decimal currency strings (e.g. `"-1,234.56"`, `"$45.2"`, `"₩135000"`).
/// Returns signed canonical USD cents.
pub fn parse_decimal_cents(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut neg = false;
    let mut whole: i64 = 0;
    let mut frac: i64 = 0;
    let mut frac_digits: u32 = 0;
    let mut in_frac = false;
    let mut saw_digit = false;
    let mut in_parens = false;

    for ch in trimmed.chars() {
        match ch {
            '-' => neg = true,
            '+' | '$' | '€' | '₩' | ',' | ' ' => {}
            '(' => {
                in_parens = true;
                neg = true;
            }
            ')' if in_parens => {}
            '.' if !in_frac => in_frac = true,
            '0'..='9' => {
                saw_digit = true;
                let d = (ch as u8 - b'0') as i64;
                if !in_frac {
                    whole = whole.checked_mul(10)?.checked_add(d)?;
                } else if frac_digits < 2 {
                    frac = frac * 10 + d;
                    frac_digits += 1;
                }
            }
            _ => return None,
        }
    }
    if !saw_digit {
        return None;
    }
    if frac_digits == 1 {
        frac *= 10;
    }
    let total = whole.checked_mul(100)?.checked_add(frac)?;
    Some(if neg { -total } else { total })
}

/// Parse user-entered amount string in the active display currency into positive canonical USD cents.
pub fn parse_amount_in_currency(raw: &str, cur: Currency) -> Option<i64> {
    match cur {
        Currency::Usd => parse_decimal_cents(raw).map(|v| v.abs()),
        Currency::Eur => parse_decimal_cents(raw).map(|v| display_units_to_usd_cents(v.abs(), cur)),
        Currency::Krw => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let mut won: i64 = 0;
            let mut saw_digit = false;
            for ch in trimmed.chars() {
                match ch {
                    '0'..='9' => {
                        saw_digit = true;
                        won = won.checked_mul(10)?.checked_add((ch as u8 - b'0') as i64)?;
                    }
                    ',' | ' ' | '₩' | '+' | '-' => {}
                    '.' => break,
                    _ => return None,
                }
            }
            if !saw_digit {
                return None;
            }
            Some(display_units_to_usd_cents(won, Currency::Krw))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    Asset,
    Liability,
}

impl AccountKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Asset => "Asset",
            Self::Liability => "Liability",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Asset => "Asset",
            Self::Liability => "Liab",
        }
    }

    pub fn from_str_code(s: &str) -> Self {
        if s.eq_ignore_ascii_case("liability") || s.eq_ignore_ascii_case("liab") {
            Self::Liability
        } else {
            Self::Asset
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: u32,
    pub name: String,
    pub short_name: String,
    pub kind: AccountKind,
    pub opening_cents: i64,
    pub accent_rgb: u32,
}

/// 6 zero-based budget envelope categories + `Income` for inflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Housing,
    Food,
    CloudAi,
    Transport,
    Subscriptions,
    SavingsGoal,
    Income,
}

impl Category {
    pub const ENVELOPES: [Self; ENVELOPE_COUNT] = [
        Self::Housing,
        Self::Food,
        Self::CloudAi,
        Self::Transport,
        Self::Subscriptions,
        Self::SavingsGoal,
    ];

    pub const ALL: [Self; 7] = [
        Self::Housing,
        Self::Food,
        Self::CloudAi,
        Self::Transport,
        Self::Subscriptions,
        Self::SavingsGoal,
        Self::Income,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Housing => "Housing",
            Self::Food => "Food",
            Self::CloudAi => "Cloud/AI",
            Self::Transport => "Transport",
            Self::Subscriptions => "Subscriptions",
            Self::SavingsGoal => "Savings Goal",
            Self::Income => "Income",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Housing => "Housing",
            Self::Food => "Food",
            Self::CloudAi => "Cloud/AI",
            Self::Transport => "Transport",
            Self::Subscriptions => "Subs",
            Self::SavingsGoal => "Savings",
            Self::Income => "Income",
        }
    }

    pub const fn color_rgb(self) -> u32 {
        match self {
            Self::Housing => 0x3B82F6,       // Cobalt blue
            Self::Food => 0xF97316,          // Warm orange
            Self::CloudAi => 0xA855F7,       // Violet
            Self::Transport => 0x06B6D4,     // Cyan
            Self::Subscriptions => 0xEC4899, // Magenta/Pink
            Self::SavingsGoal => 0x10B981,   // Emerald
            Self::Income => 0x22C55E,        // Bright emerald
        }
    }

    pub const fn envelope_index(self) -> Option<usize> {
        match self {
            Self::Housing => Some(0),
            Self::Food => Some(1),
            Self::CloudAi => Some(2),
            Self::Transport => Some(3),
            Self::Subscriptions => Some(4),
            Self::SavingsGoal => Some(5),
            Self::Income => None,
        }
    }

    pub const fn from_envelope_index(i: usize) -> Self {
        match i {
            0 => Self::Housing,
            1 => Self::Food,
            2 => Self::CloudAi,
            3 => Self::Transport,
            4 => Self::Subscriptions,
            _ => Self::SavingsGoal,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Housing => Self::Food,
            Self::Food => Self::CloudAi,
            Self::CloudAi => Self::Transport,
            Self::Transport => Self::Subscriptions,
            Self::Subscriptions => Self::SavingsGoal,
            Self::SavingsGoal => Self::Income,
            Self::Income => Self::Housing,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        if low.contains("hous") || low.contains("rent") || low.contains("util") {
            Some(Self::Housing)
        } else if low.contains("food") || low.contains("groc") || low.contains("din") {
            Some(Self::Food)
        } else if low.contains("cloud") || low.contains("ai") || low.contains("gpu") || low.contains("api") {
            Some(Self::CloudAi)
        } else if low.contains("trans") || low.contains("fuel") || low.contains("rail") || low.contains("commut") {
            Some(Self::Transport)
        } else if low.contains("sub") || low.contains("saas") || low.contains("stream") {
            Some(Self::Subscriptions)
        } else if low.contains("sav") || low.contains("goal") || low.contains("reserve") {
            Some(Self::SavingsGoal)
        } else if low.contains("inc") || low.contains("pay") || low.contains("sal") || low.contains("rev") {
            Some(Self::Income)
        } else {
            None
        }
    }

    /// Infer sensible category from payee/memo when importing raw bank OFX/QIF/CSV statements.
    pub fn infer_from_text(payee: &str, memo: &str, tx_type: TxType) -> Self {
        if tx_type == TxType::Income {
            return Self::Income;
        }
        if tx_type == TxType::Transfer {
            return Self::SavingsGoal;
        }
        let hay = format!("{} {}", payee.to_ascii_lowercase(), memo.to_ascii_lowercase());
        if hay.contains("rent") || hay.contains("power") || hay.contains("fiber") || hay.contains("loft") || hay.contains("water") {
            Self::Housing
        } else if hay.contains("cloud") || hay.contains("gpu") || hay.contains("vertex") || hay.contains("openai") || hay.contains("anthropic") || hay.contains("aws") || hay.contains("llm") {
            Self::CloudAi
        } else if hay.contains("transit") || hay.contains("rail") || hay.contains("uber") || hay.contains("lyft") || hay.contains("fuel") || hay.contains("ev ") || hay.contains("airline") {
            Self::Transport
        } else if hay.contains("github") || hay.contains("figma") || hay.contains("jetbrains") || hay.contains("spotify") || hay.contains("netflix") || hay.contains("adobe") || hay.contains("dns") {
            Self::Subscriptions
        } else if hay.contains("save") || hay.contains("reserve") || hay.contains("401k") || hay.contains("ira") {
            Self::SavingsGoal
        } else {
            Self::Food
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxType {
    Expense,
    Income,
    Transfer,
}

impl TxType {
    pub const ALL: [Self; 3] = [Self::Expense, Self::Income, Self::Transfer];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Expense => "Expense",
            Self::Income => "Income",
            Self::Transfer => "Transfer",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Expense => "Exp",
            Self::Income => "Inc",
            Self::Transfer => "Xfer",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        match low.as_str() {
            "expense" | "exp" | "debit" | "pos" | "check" | "payment" | "outflow" => Some(Self::Expense),
            "income" | "inc" | "credit" | "dep" | "deposit" | "directdep" | "inflow" => Some(Self::Income),
            "transfer" | "xfer" | "trf" => Some(Self::Transfer),
            _ => None,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Income,
            2 => Self::Transfer,
            _ => Self::Expense,
        }
    }
}

/// One side of a double-entry ledger journal posting.
/// Convention: Debits are positive (`> 0`), Credits are negative (`< 0`).
/// Every transaction's two postings MUST sum to exactly `0` (`debit + credit == 0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerPosting {
    pub ledger_account: String,
    pub amount_cents: i64, // + = Debit, - = Credit
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub id: u32,
    pub date: String,          // YYYY-MM-DD
    pub account_id: u32,       // Primary account (source for Expense/Transfer, target for Income)
    pub transfer_to_id: u32,   // Counter account id (used when tx_type == Transfer)
    pub payee: String,
    pub category: Category,
    pub memo: String,
    pub amount_cents: i64,     // Always >= 0 magnitude
    pub tx_type: TxType,
    pub reconciled: bool,
}

impl Transaction {
    /// Generate the two balanced double-entry postings (`postings[0].amount + postings[1].amount == 0`).
    pub fn postings(&self, accounts: &[Account]) -> [LedgerPosting; 2] {
        let amt = self.amount_cents.abs();
        let acct_name = |id: u32| -> String {
            accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| format!("Account#{id}"))
        };
        match self.tx_type {
            TxType::Expense => [
                LedgerPosting {
                    ledger_account: format!("Expense:{}", self.category.name()),
                    amount_cents: amt,
                },
                LedgerPosting {
                    ledger_account: format!("Account:{}", acct_name(self.account_id)),
                    amount_cents: -amt,
                },
            ],
            TxType::Income => [
                LedgerPosting {
                    ledger_account: format!("Account:{}", acct_name(self.account_id)),
                    amount_cents: amt,
                },
                LedgerPosting {
                    ledger_account: String::from("Income:Revenue"),
                    amount_cents: -amt,
                },
            ],
            TxType::Transfer => {
                let dst = if self.transfer_to_id == self.account_id {
                    accounts
                        .iter()
                        .find(|a| a.id != self.account_id)
                        .map(|a| a.id)
                        .unwrap_or(self.account_id)
                } else {
                    self.transfer_to_id
                };
                [
                    LedgerPosting {
                        ledger_account: format!("Account:{}", acct_name(dst)),
                        amount_cents: amt,
                    },
                    LedgerPosting {
                        ledger_account: format!("Account:{}", acct_name(self.account_id)),
                        amount_cents: -amt,
                    },
                ]
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetEnvelope {
    pub category: Category,
    pub budgeted_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeStatus {
    pub category: Category,
    pub budgeted_cents: i64,
    pub spent_cents: i64,
    pub remaining_cents: i64,
    pub fill_pct: i32,
    pub over_budget: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringBill {
    pub id: u32,
    pub name: String,
    pub account_id: u32,
    pub category: Category,
    pub amount_cents: i64,
    pub due_day: u8,
    pub active: bool,
    pub posted_this_month: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthTrend {
    pub label: String,
    pub income_cents: i64,
    pub expense_cents: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    Overview,
    Ledger,
    Recurring,
}

impl ViewTab {
    #[cfg(test)]
    pub const ALL: [Self; 3] = [Self::Overview, Self::Ledger, Self::Recurring];

    pub const fn index(self) -> usize {
        match self {
            Self::Overview => 0,
            Self::Ledger => 1,
            Self::Recurring => 2,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Ledger,
            2 => Self::Recurring,
            _ => Self::Overview,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartMode {
    Donut,
    Bars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    TxDate,
    TxAmount,
    TxPayee,
    TxMemo,
    BillName,
    BillAmount,
    BillDay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterState {
    pub search: String,
    pub account_id: Option<u32>,
    pub category: Option<Category>,
    pub tx_type: Option<TxType>,
    pub unreconciled_only: bool,
}

impl Default for FilterState {
    fn default() -> Self {
        Self {
            search: String::new(),
            account_id: None,
            category: None,
            tx_type: None,
            unreconciled_only: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrialBalance {
    pub total_debits: i64,
    pub total_credits: i64,
    pub difference: i64,
    pub opening_equity: i64,
    pub net_income: i64,
    pub net_worth: i64,
    pub balanced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewMetrics {
    pub net_worth_cents: i64,
    pub monthly_income_cents: i64,
    pub monthly_expense_cents: i64,
    pub monthly_net_cents: i64,
    pub savings_rate_pct: i32,
    pub total_budgeted_cents: i64,
    pub ready_to_assign_cents: i64,
    pub over_budget_count: usize,
    pub account_balances: Vec<i64>,
    pub envelopes: Vec<EnvelopeStatus>,
    pub trend: Vec<MonthTrend>,
    pub trial_balance: TrialBalance,
}

/// Pure-integer percentage calculation (`num * 100 / den`, rounded to nearest int).
#[inline]
pub fn pct_i32(num: i64, den: i64) -> i32 {
    if den <= 0 {
        return if num > 0 { 100 } else { 0 };
    }
    let scaled = num.saturating_mul(100);
    let rounded = if scaled >= 0 {
        (scaled.saturating_add(den / 2)) / den
    } else {
        (scaled.saturating_sub(den / 2)) / den
    };
    rounded.clamp(-999, 999) as i32
}

/// Pure-integer `atan2` in degrees `[0, 360)` starting from 12 o'clock (`(0, -1)`) clockwise!
/// Used to rasterize crisp Donut Ring charts with `#![deny(clippy::float_arithmetic)]`.
pub fn clockwise_deg_from_top(dx: i32, dy: i32) -> i32 {
    // Rotate coordinates so 12 o'clock (dx=0, dy=-1) -> angle 0, 3 o'clock (dx=1, dy=0) -> 90.
    // Standard atan2(x, -y) gives clockwise angle from top!
    let x = dx;
    let y = -dy;
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = x.abs();
    let ay = y.abs();
    // Octant atan approximation in integer degrees:
    // For 0 <= r <= 1 (scaled by 1000), atan(r) in degrees ≈ (45 * r * (1280 - 280 * r / 1000)) / 1000^2
    // Wait: simpler & super accurate (< 0.3 deg max error):
    // atan_deg(t) for t in 0..=1000: (45_000 * t + (11_000 * t * (1000 - t)) / 1000) / 1_000_000
    // Check: t=0 -> 0; t=500 -> (22500 + 2750)/1000 = 25.25 (actual atan(0.5)=26.56);
    // Better coeff: 45*t + 16*t*(1-t) -> t=0.5: 22.5 + 4.0 = 26.5 (exact 26.565!).
    // t=0.25: 11.25 + 3.0 = 14.25 (exact 14.036!). t=0.75: 33.75 + 3.0 = 36.75 (exact 36.87!).
    let base_deg = |small: i32, big: i32| -> i32 {
        let t = (small as i64 * 1000) / (big.max(1) as i64);
        let approx = (45 * t + (16 * t * (1000 - t)) / 1000 + 500) / 1000;
        approx.clamp(0, 45) as i32
    };
    let q1 = if ax <= ay {
        base_deg(ax, ay)
    } else {
        90 - base_deg(ay, ax)
    };
    let deg = match (x >= 0, y >= 0) {
        (true, true) => q1,            // 0..=90 (12 to 3 o'clock)
        (true, false) => 180 - q1,     // 90..=180 (3 to 6 o'clock)
        (false, false) => 180 + q1,    // 180..=270 (6 to 9 o'clock)
        (false, true) => 360 - q1,     // 270..=360 (9 to 12 o'clock)
    };
    deg.rem_euclid(360)
}
