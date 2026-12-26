//! InvoiceCraft — Pure-integer (`#![deny(clippy::float_arithmetic)]`) domain model,
//! exact minor-unit accounting, basis-point tax/discount rounding, multi-currency
//! formatting/parsing, and status KPI aggregation.

use alloc::{format, string::String, vec::Vec};

/// Standard VAT/Tax presets in basis points (`10000 = 100.00%`).
pub const TAX_PRESETS_BPS: [i32; 3] = [0, 1000, 2000];

/// Standard Discount presets in basis points (`10000 = 100.00%`).
pub const DISCOUNT_PRESETS_BPS: [i32; 3] = [0, 500, 1000];

/// Document kind supported by InvoiceCraft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocType {
    Invoice,
    Quote,
    Receipt,
}

impl DocType {
    pub const ALL: [Self; 3] = [Self::Invoice, Self::Quote, Self::Receipt];

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Quote,
            2 => Self::Receipt,
            _ => Self::Invoice,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Invoice => "Invoice",
            Self::Quote => "Quote",
            Self::Receipt => "Receipt",
        }
    }

    pub const fn upper(self) -> &'static str {
        match self {
            Self::Invoice => "INVOICE",
            Self::Quote => "QUOTE",
            Self::Receipt => "RECEIPT",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            Self::Invoice => "Inv",
            Self::Quote => "Qte",
            Self::Receipt => "Rcp",
        }
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Invoice => "INV",
            Self::Quote => "QTE",
            Self::Receipt => "RCP",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "quote" | "qte" => Self::Quote,
            "receipt" | "rcp" => Self::Receipt,
            _ => Self::Invoice,
        }
    }
}

/// Payment workflow status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvoiceStatus {
    Draft,
    Sent,
    Paid,
    Overdue,
}

impl InvoiceStatus {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Sent => "Sent",
            Self::Paid => "Paid",
            Self::Overdue => "Overdue",
        }
    }

    pub const fn upper(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Sent => "SENT",
            Self::Paid => "PAID",
            Self::Overdue => "OVERDUE",
        }
    }

    /// Cycle status through `Draft -> Sent -> Paid -> Overdue -> Draft`.
    pub const fn next(self) -> Self {
        match self {
            Self::Draft => Self::Sent,
            Self::Sent => Self::Paid,
            Self::Paid => Self::Overdue,
            Self::Overdue => Self::Draft,
        }
    }

    pub const fn badge_rgb(self) -> u32 {
        match self {
            Self::Draft => 0x64748B,   // Slate
            Self::Sent => 0x0EA5E9,    // Sky Blue
            Self::Paid => 0x10B981,    // Emerald
            Self::Overdue => 0xEF4444, // Coral Red
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "sent" => Self::Sent,
            "paid" => Self::Paid,
            "overdue" => Self::Overdue,
            _ => Self::Draft,
        }
    }
}

/// Filter for the invoice list sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Draft,
    Sent,
    Paid,
    Overdue,
}

impl StatusFilter {
    pub const ALL_MODES: [Self; 5] = [
        Self::All,
        Self::Draft,
        Self::Sent,
        Self::Paid,
        Self::Overdue,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Draft => "Draft",
            Self::Sent => "Sent",
            Self::Paid => "Paid",
            Self::Overdue => "Overdue",
        }
    }

    pub const fn matches(self, st: InvoiceStatus) -> bool {
        match self {
            Self::All => true,
            Self::Draft => matches!(st, InvoiceStatus::Draft),
            Self::Sent => matches!(st, InvoiceStatus::Sent),
            Self::Paid => matches!(st, InvoiceStatus::Paid),
            Self::Overdue => matches!(st, InvoiceStatus::Overdue),
        }
    }
}

/// Supported billing currencies with exact integer minor units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Usd,
    Eur,
    Krw,
}

impl Currency {
    pub const ALL: [Self; 3] = [Self::Usd, Self::Eur, Self::Krw];

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Eur,
            2 => Self::Krw,
            _ => Self::Usd,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Usd => "USD",
            Self::Eur => "EUR",
            Self::Krw => "KRW",
        }
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Eur => "\u{20AC}",
            Self::Krw => "\u{20A9}",
        }
    }

    pub const fn ascii_prefix(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Eur => "EUR ",
            Self::Krw => "KRW ",
        }
    }

    /// Number of fractional digits in minor units (2 for USD/EUR cents, 0 for KRW won).
    pub const fn decimals(self) -> u32 {
        match self {
            Self::Usd | Self::Eur => 2,
            Self::Krw => 0,
        }
    }

    /// Default increment/decrement step when pressing `-`/`+` on Unit Price.
    pub const fn price_step(self) -> i64 {
        match self {
            Self::Usd | Self::Eur => 2_500, // $25.00 / €25.00
            Self::Krw => 50_000,            // ₩50,000
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "EUR" => Self::Eur,
            "KRW" => Self::Krw,
            _ => Self::Usd,
        }
    }
}

/// Exact half-up basis-point computation in `i128` (`10_000 bps = 100.00%`).
/// Zero floats, zero intermediate overflow.
pub fn apply_bps_round(amount: i64, bps: i32) -> i64 {
    if amount == 0 || bps == 0 {
        return 0;
    }
    let num = (amount as i128) * (bps as i128);
    let rounded = if num >= 0 {
        (num + 5_000) / 10_000
    } else {
        (num - 5_000) / 10_000
    };
    rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Pure-integer currency conversion for multi-currency KPI consolidation.
/// Exact identity when `from == to`.
/// Reference rates (integer rational):
/// - `1 USD = 100 USD cents`
/// - `1 EUR = 1.08 USD` (`108 / 100` USD cents per EUR cent)
/// - `1 USD = 1,350 KRW` (`100 / 1350 = 2 / 27` USD cents per KRW)
pub fn convert_currency(amount_minor: i64, from: Currency, to: Currency) -> i64 {
    if from == to || amount_minor == 0 {
        return amount_minor;
    }
    // Convert `from` minor units to exact rational USD-cents numerator/denominator,
    // then to `to` minor units in a single half-up rounded i128 step.
    let (num, den): (i128, i128) = match (from, to) {
        (Currency::Usd, Currency::Eur) => (100, 108),
        (Currency::Usd, Currency::Krw) => (1350, 100),
        (Currency::Eur, Currency::Usd) => (108, 100),
        (Currency::Eur, Currency::Krw) => (108 * 1350, 100 * 100), // 1458 / 100
        (Currency::Krw, Currency::Usd) => (100, 1350),
        (Currency::Krw, Currency::Eur) => (100 * 100, 1350 * 108), // 10000 / 145800
        _ => (1, 1),
    };
    let prod = (amount_minor as i128) * num;
    let half = den / 2;
    let res = if prod >= 0 {
        (prod + half) / den
    } else {
        (prod - half) / den
    };
    res.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Format an integer with comma thousands grouping (e.g. `1234567 -> "1,234,567"`).
pub fn format_thousands_u64(val: u64) -> String {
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

/// Format minor units into a display currency string.
/// Set `ascii_only = true` for Base-14 PDF fonts (produces `$5,569.85`, `EUR 3,672.00`, `KRW 3,960,000`).
pub fn format_money(minor: i64, cur: Currency, ascii_only: bool) -> String {
    let neg = minor < 0;
    let abs = minor.unsigned_abs();
    let prefix = if ascii_only {
        cur.ascii_prefix()
    } else {
        cur.symbol()
    };
    let sign = if neg { "-" } else { "" };
    match cur.decimals() {
        0 => format!("{sign}{prefix}{}", format_thousands_u64(abs)),
        _ => {
            let major = abs / 100;
            let frac = abs % 100;
            format!("{sign}{prefix}{}.{:02}", format_thousands_u64(major), frac)
        }
    }
}

/// Format minor units as a plain decimal number without currency symbol (for CSV / input boxes).
pub fn format_money_plain(minor: i64, cur: Currency) -> String {
    let neg = minor < 0;
    let abs = minor.unsigned_abs();
    let sign = if neg { "-" } else { "" };
    match cur.decimals() {
        0 => format!("{sign}{abs}"),
        _ => format!("{sign}{}.{:02}", abs / 100, abs % 100),
    }
}

/// Format basis points as percentage string (e.g. `1000 -> "10%"`, `550 -> "5.5%"`, `725 -> "7.25%"`).
pub fn format_bps(bps: i32) -> String {
    let neg = bps < 0;
    let a = bps.unsigned_abs();
    let whole = a / 100;
    let frac = a % 100;
    let sign = if neg { "-" } else { "" };
    if frac == 0 {
        format!("{sign}{whole}%")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{}%", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:02}%")
    }
}

/// Pure-integer parser for user-entered money strings (e.g., `"145.50"`, `"$1,250.5"`, `"1800000"`).
/// Returns `Some(minor_units)` clamped safely, or `None` if no digits exist.
pub fn parse_money_input(input: &str, cur: Currency) -> Option<i64> {
    let mut s = input.trim();
    if s.is_empty() {
        return None;
    }
    let mut neg = false;
    if let Some(rest) = s.strip_prefix('-') {
        neg = true;
        s = rest.trim();
    }
    // Strip optional currency prefixes/symbols
    for pfx in ["USD", "EUR", "KRW", "$", "\u{20AC}", "\u{20A9}"] {
        if let Some(rest) = s.strip_prefix(pfx) {
            s = rest.trim();
        }
    }
    let mut major: u64 = 0;
    let mut frac: u64 = 0;
    let mut frac_digits: u32 = 0;
    let mut in_frac = false;
    let mut saw_digit = false;

    for ch in s.chars() {
        match ch {
            '0'..='9' => {
                saw_digit = true;
                let d = (ch as u8 - b'0') as u64;
                if in_frac {
                    if frac_digits < 2 {
                        frac = frac * 10 + d;
                        frac_digits += 1;
                    }
                } else {
                    major = major.saturating_mul(10).saturating_add(d);
                }
            }
            '.' if !in_frac => {
                in_frac = true;
            }
            ',' | ' ' | '_' => {}
            _ => return None,
        }
    }
    if !saw_digit {
        return None;
    }
    let minor_u64 = match cur.decimals() {
        0 => major,
        _ => {
            let scaled_frac = match frac_digits {
                0 => 0,
                1 => frac * 10,
                _ => frac,
            };
            major.saturating_mul(100).saturating_add(scaled_frac)
        }
    };
    let clamped = minor_u64.min(999_999_999_999) as i64;
    Some(if neg { -clamped } else { clamped })
}

/// Pure-integer parser for positive line-item quantities (`1..=9999`).
pub fn parse_qty_input(input: &str) -> Option<i32> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut val: i32 = 0;
    let mut saw = false;
    for ch in trimmed.chars() {
        match ch {
            '0'..='9' => {
                saw = true;
                val = val.saturating_mul(10).saturating_add((ch as u8 - b'0') as i32);
            }
            ',' | ' ' => {}
            _ => return None,
        }
    }
    if !saw {
        return None;
    }
    Some(val.clamp(1, 9_999))
}

/// Seller business identity printed on every invoice & A4 PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellerProfile {
    pub company: String,
    pub email: String,
    pub address: String,
    pub tax_id: String,
    pub bank_info: String,
}

/// Editable invoice line item with exact integer quantity and minor-unit price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineItem {
    pub id: u32,
    pub description: String,
    pub qty: i32,
    pub unit_price: i64,
}

impl LineItem {
    pub fn line_total(&self) -> i64 {
        (self.qty.max(0) as i64).saturating_mul(self.unit_price)
    }
}

/// Calculated accounting breakdown for an invoice (all values in minor units of invoice currency).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvoiceTotals {
    pub subtotal: i64,
    pub discount_amount: i64,
    pub taxable_base: i64,
    pub tax_amount: i64,
    pub grand_total: i64,
}

/// Complete invoice / quote / receipt record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoice {
    pub id: u32,
    pub number: String,
    pub doc_type: DocType,
    pub status: InvoiceStatus,
    pub currency: Currency,
    pub client_name: String,
    pub client_email: String,
    pub client_address: String,
    pub issue_date: String,
    pub due_date: String,
    pub terms: String,
    pub notes: String,
    pub discount_bps: i32,
    pub tax_bps: i32,
    pub items: Vec<LineItem>,
}

impl Invoice {
    /// Compute exact integer Subtotal, Discount, Taxable Net, VAT/Tax, and Grand Total.
    pub fn totals(&self) -> InvoiceTotals {
        let mut subtotal: i64 = 0;
        for it in &self.items {
            subtotal = subtotal.saturating_add(it.line_total());
        }
        let discount_amount = apply_bps_round(subtotal, self.discount_bps);
        let taxable_base = subtotal.saturating_sub(discount_amount);
        let tax_amount = apply_bps_round(taxable_base, self.tax_bps);
        let grand_total = taxable_base.saturating_add(tax_amount);
        InvoiceTotals {
            subtotal,
            discount_amount,
            taxable_base,
            tax_amount,
            grand_total,
        }
    }

    /// Replace leading `INV-`/`QTE-`/`RCP-` prefix when switching document type.
    pub fn sync_prefix_to_type(&mut self) {
        let new_pfx = self.doc_type.prefix();
        if let Some(rest) = self
            .number
            .strip_prefix("INV-")
            .or_else(|| self.number.strip_prefix("QTE-"))
            .or_else(|| self.number.strip_prefix("RCP-"))
        {
            self.number = format!("{new_pfx}-{rest}");
        }
    }
}

/// Aggregated live KPI summary across all workspace invoices in a target reporting currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KpiSummary {
    pub currency: Currency,
    pub mixed_currencies: bool,
    pub total_count: usize,
    pub paid_count: usize,
    pub sent_count: usize,
    pub draft_count: usize,
    pub overdue_count: usize,
    pub paid_total: i64,
    pub pending_total: i64,
    pub draft_total: i64,
    pub overdue_total: i64,
}

/// Compute live KPI bar metrics (`Total Paid`, `Pending` = Sent, `Overdue`, plus `Draft` count/sum)
/// normalized to `report_currency` with exact zero-conversion identity when currencies match.
pub fn compute_kpis(invoices: &[Invoice], report_currency: Currency) -> KpiSummary {
    let mut paid_count = 0usize;
    let mut sent_count = 0usize;
    let mut draft_count = 0usize;
    let mut overdue_count = 0usize;
    let mut paid_total: i64 = 0;
    let mut pending_total: i64 = 0;
    let mut draft_total: i64 = 0;
    let mut overdue_total: i64 = 0;
    let mut mixed = false;

    for inv in invoices {
        if inv.currency != report_currency {
            mixed = true;
        }
        let grand = convert_currency(inv.totals().grand_total, inv.currency, report_currency);
        match inv.status {
            InvoiceStatus::Paid => {
                paid_count += 1;
                paid_total = paid_total.saturating_add(grand);
            }
            InvoiceStatus::Sent => {
                sent_count += 1;
                pending_total = pending_total.saturating_add(grand);
            }
            InvoiceStatus::Draft => {
                draft_count += 1;
                draft_total = draft_total.saturating_add(grand);
            }
            InvoiceStatus::Overdue => {
                overdue_count += 1;
                overdue_total = overdue_total.saturating_add(grand);
            }
        }
    }

    KpiSummary {
        currency: report_currency,
        mixed_currencies: mixed,
        total_count: invoices.len(),
        paid_count,
        sent_count,
        draft_count,
        overdue_count,
        paid_total,
        pending_total,
        draft_total,
        overdue_total,
    }
}

/// Focused text input field inside InvoiceCraft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    ClientName,
    DueDate,
    Terms,
    ClientEmail,
    Notes,
    ItemDesc,
    ItemQty,
    ItemPrice,
}

impl FocusField {
    pub const fn next_editor_field(self) -> Self {
        match self {
            Self::ClientName => Self::DueDate,
            Self::DueDate => Self::Terms,
            Self::Terms => Self::ClientEmail,
            Self::ClientEmail => Self::Notes,
            Self::Notes => Self::ItemDesc,
            Self::ItemDesc => Self::ItemQty,
            Self::ItemQty => Self::ItemPrice,
            Self::ItemPrice => Self::ClientName,
            _ => Self::ClientName,
        }
    }
}
