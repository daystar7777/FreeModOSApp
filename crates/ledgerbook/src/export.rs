//! LedgerBook — Real industry format interop (`no_std + alloc`, pure integer):
//! - RFC 4180 Bank CSV Export & Import (`/home/ledger_export.csv`)
//! - OFX (`<STMTTRN>`) & QIF (`!Type:Bank` / `!Type:CCard`) Bank Statement Import Parser
//! - A4 Monthly Financial Statement PDF 1.4 (`/home/monthly_statement.pdf`) via `studio_io::PdfDoc`
//! - Lossless `.ledger.json` Project Save / Load (`/home/ledgerbook.ledger.json`)

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::engine::LedgerDocument;
use crate::model::{
    format_money_ascii, parse_decimal_cents, pct_i32, Account, AccountKind, BudgetEnvelope,
    Category, Currency, MonthTrend, RecurringBill, Transaction, TxType,
};
use crate::showcase::{ACCT_BUSINESS, ACCT_CHECKING, ACCT_CREDIT, ACCT_SAVINGS};

pub const DEFAULT_JSON_PATH: &str = "/home/ledgerbook.ledger.json";
pub const DEFAULT_CSV_PATH: &str = "/home/ledger_export.csv";
pub const DEFAULT_PDF_PATH: &str = "/home/monthly_statement.pdf";

/// Normalized transaction parsed from CSV, OFX, or QIF statements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedTx {
    pub date: String,
    pub account_hint: String,
    pub payee: String,
    pub category: Category,
    pub memo: String,
    pub amount_cents: i64, // positive magnitude
    pub tx_type: TxType,
    pub reconciled: bool,
}

// ============================================================================
// 1. RFC 4180 Bank CSV Export & Import
// ============================================================================

fn csv_escape(field: &str) -> String {
    let needs_quote = field.contains(',')
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r');
    if !needs_quote {
        return String::from(field);
    }
    let mut out = String::with_capacity(field.len() + 2);
    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

fn format_cents_plain_signed(cents: i64) -> String {
    let neg = cents < 0;
    let mag = cents.unsigned_abs();
    let whole = mag / 100;
    let frac = mag % 100;
    if neg {
        format!("-{whole}.{frac:02}")
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// Export all ledger transactions to RFC 4180 CSV (`Date,Account,Payee,Category,Amount,Type`).
pub fn export_csv(doc: &LedgerDocument) -> String {
    let mut out = String::from("Date,Account,Payee,Category,Amount,Type\r\n");
    for tx in &doc.transactions {
        let acct_name = doc.account_name(tx.account_id);
        let signed_amt = match tx.tx_type {
            TxType::Expense => -tx.amount_cents.abs(),
            TxType::Income | TxType::Transfer => tx.amount_cents.abs(),
        };
        let row = format!(
            "{},{},{},{},{},{}\r\n",
            csv_escape(&tx.date),
            csv_escape(acct_name),
            csv_escape(&tx.payee),
            csv_escape(tx.category.name()),
            format_cents_plain_signed(signed_amt),
            tx.tx_type.label(),
        );
        out.push_str(&row);
    }
    out
}

/// Parse RFC 4180 CSV text into rows of string fields (handles quoted commas & doubled quotes).
pub fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    // Strip UTF-8 BOM if present
    if chars.peek() == Some(&'\u{FEFF}') {
        chars.next();
    }

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => in_quotes = true,
                ',' => {
                    row.push(core::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(core::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(core::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(core::mem::take(&mut field));
                    if row.iter().any(|c| !c.trim().is_empty()) {
                        rows.push(core::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if row.iter().any(|c| !c.trim().is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Parse RFC 4180 Bank CSV (`Date,Account,Payee,Category,Amount,Type` or common bank schemas).
pub fn parse_csv_transactions(text: &str) -> Result<Vec<ImportedTx>, String> {
    let rows = parse_csv_rows(text);
    if rows.is_empty() {
        return Err(String::from("CSV is empty"));
    }

    // Default column positions for our canonical schema: Date,Account,Payee,Category,Amount,Type
    let mut col_date: Option<usize> = Some(0);
    let mut col_acct: Option<usize> = Some(1);
    let mut col_payee: Option<usize> = Some(2);
    let mut col_cat: Option<usize> = Some(3);
    let mut col_amt: Option<usize> = Some(4);
    let mut col_type: Option<usize> = Some(5);
    let mut col_memo: Option<usize> = None;

    let first = &rows[0];
    let has_header = first.iter().any(|c| {
        let l = c.trim().to_ascii_lowercase();
        l == "date" || l == "payee" || l == "amount" || l == "description"
    });
    let start_row = if has_header {
        col_date = None;
        col_acct = None;
        col_payee = None;
        col_cat = None;
        col_amt = None;
        col_type = None;
        for (i, h) in first.iter().enumerate() {
            let l = h.trim().to_ascii_lowercase();
            if l.contains("date") && col_date.is_none() {
                col_date = Some(i);
            } else if l.contains("account") && col_acct.is_none() {
                col_acct = Some(i);
            } else if (l.contains("payee") || l.contains("desc") || l.contains("merchant") || l.contains("name"))
                && col_payee.is_none()
            {
                col_payee = Some(i);
            } else if l.contains("cat") && col_cat.is_none() {
                col_cat = Some(i);
            } else if (l.contains("amount") || l.contains("amt") || l.contains("value")) && col_amt.is_none() {
                col_amt = Some(i);
            } else if l.contains("type") && col_type.is_none() {
                col_type = Some(i);
            } else if (l.contains("memo") || l.contains("note")) && col_memo.is_none() {
                col_memo = Some(i);
            }
        }
        1
    } else {
        0
    };

    let mut out = Vec::new();
    for r in &rows[start_row..] {
        let get = |idx: Option<usize>| -> &str {
            idx.and_then(|i| r.get(i)).map(|s| s.trim()).unwrap_or("")
        };
        let amt_str = get(col_amt);
        let Some(signed_cents) = parse_decimal_cents(amt_str) else {
            continue;
        };
        if signed_cents == 0 {
            continue;
        }
        let date = normalize_date(get(col_date));
        let acct = String::from(get(col_acct));
        let payee_raw = get(col_payee);
        let payee = if payee_raw.is_empty() {
            String::from("Imported Bank Entry")
        } else {
            String::from(payee_raw)
        };
        let memo = String::from(get(col_memo));
        let explicit_type = TxType::from_name(get(col_type));
        let tx_type = match explicit_type {
            Some(t) => t,
            None => {
                if signed_cents < 0 {
                    TxType::Expense
                } else {
                    TxType::Income
                }
            }
        };
        let category = Category::from_name(get(col_cat))
            .unwrap_or_else(|| Category::infer_from_text(&payee, &memo, tx_type));
        out.push(ImportedTx {
            date,
            account_hint: acct,
            payee,
            category,
            memo,
            amount_cents: signed_cents.abs(),
            tx_type,
            reconciled: false,
        });
    }

    if out.is_empty() {
        return Err(String::from("No valid CSV transactions found"));
    }
    Ok(out)
}

// ============================================================================
// 2. OFX (`<STMTTRN>`) & QIF (`!Type:Bank`) Bank Statement Parsers
// ============================================================================

fn normalize_date(raw: &str) -> String {
    let s = raw.trim();
    // Already YYYY-MM-DD
    if s.len() >= 10
        && s.as_bytes()[4] == b'-'
        && s.as_bytes()[7] == b'-'
        && s.as_bytes()[..4].iter().all(|b| b.is_ascii_digit())
    {
        return String::from(&s[..10]);
    }
    // OFX YYYYMMDD...
    if s.len() >= 8 && s.as_bytes()[..8].iter().all(|b| b.is_ascii_digit()) {
        return format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]);
    }
    // QIF MM/DD/YYYY or MM/DD'YY or MM/DD/YY
    let norm = s.replace('\'', "/");
    let parts: Vec<&str> = norm.split('/').collect();
    if parts.len() == 3 {
        let m: u32 = parts[0].trim().parse().unwrap_or(12).clamp(1, 12);
        let d: u32 = parts[1].trim().parse().unwrap_or(1).clamp(1, 31);
        let y_raw: u32 = parts[2].trim().parse().unwrap_or(2026);
        let y = if y_raw < 100 { 2000 + y_raw } else { y_raw };
        return format!("{y:04}-{m:02}-{d:02}");
    }
    String::from("2026-12-22")
}

/// Extract value of an OFX SGML or XML tag inside a `<STMTTRN>` block.
fn extract_ofx_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag.to_ascii_uppercase());
    let upper = block.to_ascii_uppercase();
    let start_pos = upper.find(&open)? + open.len();
    let rest = &block[start_pos..];
    // Ends at next '<' or newline (works for both SGML OFX 1.x and XML OFX 2.x)
    let end_pos = rest
        .find(|ch| ch == '<' || ch == '\n' || ch == '\r')
        .unwrap_or(rest.len());
    let val = rest[..end_pos].trim();
    if val.is_empty() {
        None
    } else {
        Some(String::from(val))
    }
}

/// Parse OFX 1.x (SGML) or OFX 2.x (XML) `<STMTTRN>` bank transactions.
pub fn parse_ofx(text: &str) -> Result<Vec<ImportedTx>, String> {
    let upper = text.to_ascii_uppercase();
    if !upper.contains("<STMTTRN>") {
        return Err(String::from("OFX contains no <STMTTRN> entries"));
    }
    let acct_hint = if upper.contains("<CCSTMTRS>") || upper.contains("<CCACCTFROM>") {
        String::from("Credit Card")
    } else if upper.contains("SAVINGS") {
        String::from("Savings")
    } else {
        String::from("Checking")
    };

    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = upper[cursor..].find("<STMTTRN>") {
        let block_start = cursor + rel + "<STMTTRN>".len();
        let block_end = upper[block_start..]
            .find("</STMTTRN>")
            .map(|e| block_start + e)
            .or_else(|| upper[block_start..].find("<STMTTRN>").map(|e| block_start + e))
            .unwrap_or(text.len());
        let block = &text[block_start..block_end];
        cursor = block_end;

        let Some(amt_str) = extract_ofx_tag(block, "TRNAMT") else {
            continue;
        };
        let Some(signed_cents) = parse_decimal_cents(&amt_str) else {
            continue;
        };
        if signed_cents == 0 {
            continue;
        }
        let trn_type = extract_ofx_tag(block, "TRNTYPE").unwrap_or_default();
        let date = extract_ofx_tag(block, "DTPOSTED")
            .map(|d| normalize_date(&d))
            .unwrap_or_else(|| String::from("2026-12-22"));
        let payee = extract_ofx_tag(block, "NAME")
            .or_else(|| extract_ofx_tag(block, "MEMO"))
            .unwrap_or_else(|| String::from("OFX Bank Transaction"));
        let memo = extract_ofx_tag(block, "MEMO").unwrap_or_default();

        let tx_type = if trn_type.eq_ignore_ascii_case("XFER") {
            TxType::Transfer
        } else if signed_cents < 0 {
            TxType::Expense
        } else if trn_type.eq_ignore_ascii_case("DEBIT")
            || trn_type.eq_ignore_ascii_case("POS")
            || trn_type.eq_ignore_ascii_case("CHECK")
            || trn_type.eq_ignore_ascii_case("FEE")
        {
            TxType::Expense
        } else {
            TxType::Income
        };
        let category = Category::infer_from_text(&payee, &memo, tx_type);

        out.push(ImportedTx {
            date,
            account_hint: acct_hint.clone(),
            payee,
            category,
            memo,
            amount_cents: signed_cents.abs(),
            tx_type,
            reconciled: true,
        });
    }

    if out.is_empty() {
        return Err(String::from("No valid OFX transactions parsed"));
    }
    Ok(out)
}

/// Parse Quicken Interchange Format (QIF `!Type:Bank`, `!Type:CCard`, `!Type:Cash`).
pub fn parse_qif(text: &str) -> Result<Vec<ImportedTx>, String> {
    let mut acct_hint = String::from("Checking");
    let mut saw_header = false;
    let mut out = Vec::new();

    let mut cur_date = String::new();
    let mut cur_amt: Option<i64> = None;
    let mut cur_payee = String::new();
    let mut cur_memo = String::new();
    let mut cur_cat = String::new();
    let mut cur_rec = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('!') {
            saw_header = true;
            let low = rest.to_ascii_lowercase();
            if low.contains("ccard") {
                acct_hint = String::from("Credit Card");
            } else if low.contains("cash") {
                acct_hint = String::from("Business Cash");
            } else {
                acct_hint = String::from("Checking");
            }
            continue;
        }
        if line == "^" {
            if let Some(signed_cents) = cur_amt.take() {
                if signed_cents != 0 {
                    let payee = if cur_payee.is_empty() {
                        String::from("QIF Imported Entry")
                    } else {
                        cur_payee.clone()
                    };
                    let tx_type = if cur_cat.starts_with('[') && cur_cat.ends_with(']') {
                        TxType::Transfer
                    } else if signed_cents < 0 {
                        TxType::Expense
                    } else {
                        TxType::Income
                    };
                    let category = Category::from_name(&cur_cat)
                        .unwrap_or_else(|| Category::infer_from_text(&payee, &cur_memo, tx_type));
                    out.push(ImportedTx {
                        date: if cur_date.is_empty() {
                            String::from("2026-12-22")
                        } else {
                            normalize_date(&cur_date)
                        },
                        account_hint: acct_hint.clone(),
                        payee,
                        category,
                        memo: cur_memo.clone(),
                        amount_cents: signed_cents.abs(),
                        tx_type,
                        reconciled: cur_rec,
                    });
                }
            }
            cur_date.clear();
            cur_payee.clear();
            cur_memo.clear();
            cur_cat.clear();
            cur_rec = false;
            continue;
        }

        let mut chars = line.chars();
        let code = chars.next().unwrap_or(' ');
        let val = chars.as_str().trim();
        match code {
            'D' => cur_date = String::from(val),
            'T' | 'U' => {
                if let Some(c) = parse_decimal_cents(val) {
                    cur_amt = Some(c);
                }
            }
            'P' => cur_payee = String::from(val),
            'M' => cur_memo = String::from(val),
            'L' => cur_cat = String::from(val),
            'C' => {
                let low = val.to_ascii_lowercase();
                cur_rec = low.contains('x') || low.contains('*') || low.contains('r') || low.contains('c');
            }
            _ => {}
        }
    }

    if !saw_header && out.is_empty() {
        return Err(String::from("Not a valid QIF file"));
    }
    if out.is_empty() {
        return Err(String::from("QIF contained no valid transactions"));
    }
    Ok(out)
}

/// Auto-detect OFX, QIF, or Bank CSV and parse imported transactions.
pub fn parse_bank_auto(text: &str) -> Result<(&'static str, Vec<ImportedTx>), String> {
    let upper = text.to_ascii_uppercase();
    if upper.contains("<STMTTRN>") || upper.contains("<OFX>") {
        parse_ofx(text).map(|v| ("OFX", v))
    } else if text.trim_start().starts_with("!Type:") || text.contains("\n!Type:") {
        parse_qif(text).map(|v| ("QIF", v))
    } else {
        parse_csv_transactions(text).map(|v| ("CSV", v))
    }
}

/// Map an account hint string from CSV/OFX/QIF to one of the active ledger account IDs.
pub fn resolve_account_id(accounts: &[Account], hint: &str) -> u32 {
    let low = hint.trim().to_ascii_lowercase();
    if !low.is_empty() {
        if let Some(a) = accounts.iter().find(|a| a.name.to_ascii_lowercase() == low) {
            return a.id;
        }
        if low.contains("sav") {
            return ACCT_SAVINGS;
        }
        if low.contains("card") || low.contains("credit") || low.contains("visa") || low.contains("master") {
            return ACCT_CREDIT;
        }
        if low.contains("biz") || low.contains("bus") || low.contains("cash") || low.contains("studio") {
            return ACCT_BUSINESS;
        }
    }
    accounts.first().map(|a| a.id).unwrap_or(ACCT_CHECKING)
}

// ============================================================================
// 3. A4 Monthly Financial Statement PDF 1.4 (`studio_io::PdfDoc`)
// ============================================================================

fn ascii_trunc(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = if (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            ch
        } else {
            ' '
        };
        if out.len() >= max_chars {
            if max_chars > 3 {
                out.truncate(max_chars - 3);
                out.push_str("...");
            }
            break;
        }
        out.push(mapped);
    }
    out
}

/// Generate a crisp 2-page A4 Monthly Financial Statement PDF 1.4 (`595 x 842 pt`).
pub fn export_monthly_statement_pdf(doc: &LedgerDocument) -> Vec<u8> {
    let m = doc.compute_metrics();
    let cur = doc.currency;

    let mut pdf = PdfDoc::new(&format!("LedgerBook Statement - {}", doc.title));
    pdf.author = String::from("LedgerBook for FreeModOS");

    // ---------------- Page 1: Executive Overview, Accounts, Envelopes & 6-Mo Chart ----------------
    let mut p1 = PdfPage::a4();
    let navy = PdfColor::rgb(15, 23, 42);
    let slate = PdfColor::rgb(51, 65, 85);
    let muted = PdfColor::rgb(100, 116, 139);
    let light_bg = PdfColor::rgb(241, 245, 249);
    let border = PdfColor::rgb(203, 213, 225);
    let white = PdfColor::rgb(255, 255, 255);
    let green = PdfColor::rgb(22, 163, 74);
    let red = PdfColor::rgb(220, 38, 38);
    let amber = PdfColor::rgb(217, 119, 6);
    let blue = PdfColor::rgb(37, 99, 235);

    // Header Banner
    p1.fill_rect(36, 32, 523, 64, navy);
    p1.draw_text(50, 58, 17, PdfFont::HelveticaBold, white, "LedgerBook - Monthly Financial Statement");
    p1.draw_text(
        50,
        78,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(148, 163, 184),
        &format!(
            "{}  |  Currency: {}  |  Double-Entry Trial Balance: {}",
            ascii_trunc(&doc.title, 44),
            cur.code(),
            if m.trial_balance.balanced { "BALANCED" } else { "CHECK" }
        ),
    );

    // 4 KPI Boxes (`y = 110..164`)
    let kpis = [
        ("NET WORTH", format_money_ascii(m.net_worth_cents, cur), blue),
        ("MONTHLY INCOME", format_money_ascii(m.monthly_income_cents, cur), green),
        ("MONTHLY EXPENSE", format_money_ascii(m.monthly_expense_cents, cur), red),
        ("SAVINGS RATE", format!("{}% (Net {})", m.savings_rate_pct, format_money_ascii(m.monthly_net_cents, cur)), slate),
    ];
    for (i, (lbl, val, accent)) in kpis.iter().enumerate() {
        let kx = 36 + (i as i32) * 133;
        p1.fill_rect(kx, 110, 124, 52, light_bg);
        p1.fill_rect(kx, 110, 124, 4, *accent);
        p1.stroke_rect(kx, 110, 124, 52, border, 5);
        p1.draw_text(kx + 8, 128, 8, PdfFont::HelveticaBold, muted, lbl);
        p1.draw_text(kx + 8, 148, 11, PdfFont::HelveticaBold, navy, &ascii_trunc(val, 18));
    }

    // Accounts Balance Table (`y = 182..300`)
    p1.draw_text(36, 184, 12, PdfFont::HelveticaBold, navy, "1. Accounts Summary (Double-Entry Balances)");
    p1.fill_rect(36, 192, 523, 20, slate);
    p1.draw_text(44, 206, 9, PdfFont::HelveticaBold, white, "Account");
    p1.draw_text(185, 206, 9, PdfFont::HelveticaBold, white, "Type");
    p1.draw_text(275, 206, 9, PdfFont::HelveticaBold, white, "Opening");
    p1.draw_text(375, 206, 9, PdfFont::HelveticaBold, white, "Dec Activity");
    p1.draw_text(470, 206, 9, PdfFont::HelveticaBold, white, "Ending Bal");

    for (i, acct) in doc.accounts.iter().enumerate() {
        let ry = 212 + (i as i32) * 20;
        if i % 2 == 1 {
            p1.fill_rect(36, ry, 523, 20, light_bg);
        }
        p1.stroke_rect(36, ry, 523, 20, border, 3);
        let ending = m.account_balances.get(i).copied().unwrap_or(acct.opening_cents);
        let delta = ending - acct.opening_cents;
        p1.draw_text(44, ry + 14, 9, PdfFont::HelveticaBold, navy, &ascii_trunc(&acct.name, 20));
        p1.draw_text(185, ry + 14, 9, PdfFont::Helvetica, muted, acct.kind.label());
        p1.draw_text(275, ry + 14, 9, PdfFont::Courier, slate, &format_money_ascii(acct.opening_cents, cur));
        p1.draw_text(
            375,
            ry + 14,
            9,
            PdfFont::Courier,
            if delta >= 0 { green } else { red },
            &format_money_ascii(delta, cur),
        );
        p1.draw_text(470, ry + 14, 9, PdfFont::HelveticaBold, navy, &format_money_ascii(ending, cur));
    }

    // Zero-Based Budget Envelopes (`y = 316..514`)
    p1.draw_text(
        36,
        320,
        12,
        PdfFont::HelveticaBold,
        navy,
        &format!(
            "2. Zero-Based Budget Envelopes (Ready to Assign: {})",
            format_money_ascii(m.ready_to_assign_cents, cur)
        ),
    );
    p1.fill_rect(36, 328, 523, 20, slate);
    p1.draw_text(44, 342, 9, PdfFont::HelveticaBold, white, "Envelope");
    p1.draw_text(155, 342, 9, PdfFont::HelveticaBold, white, "Budgeted");
    p1.draw_text(245, 342, 9, PdfFont::HelveticaBold, white, "Spent");
    p1.draw_text(335, 342, 9, PdfFont::HelveticaBold, white, "Progress");
    p1.draw_text(480, 342, 9, PdfFont::HelveticaBold, white, "Status");

    for (i, env) in m.envelopes.iter().enumerate() {
        let ry = 348 + (i as i32) * 24;
        if i % 2 == 1 {
            p1.fill_rect(36, ry, 523, 24, light_bg);
        }
        p1.stroke_rect(36, ry, 523, 24, border, 3);
        p1.draw_text(44, ry + 16, 9, PdfFont::HelveticaBold, navy, env.category.name());
        p1.draw_text(155, ry + 16, 9, PdfFont::Courier, slate, &format_money_ascii(env.budgeted_cents, cur));
        p1.draw_text(245, ry + 16, 9, PdfFont::Courier, navy, &format_money_ascii(env.spent_cents, cur));

        // Vector progress bar
        p1.fill_rect(335, ry + 7, 130, 10, PdfColor::rgb(226, 232, 240));
        let bar_w = ((env.fill_pct.clamp(0, 100) as i32) * 130) / 100;
        let bar_col = if env.over_budget {
            red
        } else if env.fill_pct >= 85 {
            amber
        } else {
            green
        };
        if bar_w > 0 {
            p1.fill_rect(335, ry + 7, bar_w, 10, bar_col);
        }
        let status_txt = if env.over_budget {
            format!("OVER {}%", env.fill_pct)
        } else {
            format!("{}% OK", env.fill_pct)
        };
        p1.draw_text(
            476,
            ry + 16,
            9,
            PdfFont::HelveticaBold,
            if env.over_budget { red } else { green },
            &status_txt,
        );
    }

    // 6-Month Income vs Expense Vector Bar Chart (`y = 524..756`)
    p1.draw_text(36, 530, 12, PdfFont::HelveticaBold, navy, "3. 6-Month Income vs Expense Trend");
    p1.fill_rect(36, 540, 523, 196, light_bg);
    p1.stroke_rect(36, 540, 523, 196, border, 5);
    // Legend
    p1.fill_rect(395, 550, 10, 10, green);
    p1.draw_text(410, 559, 9, PdfFont::Helvetica, slate, "Income");
    p1.fill_rect(468, 550, 10, 10, red);
    p1.draw_text(483, 559, 9, PdfFont::Helvetica, slate, "Expense");

    let max_val = m
        .trend
        .iter()
        .flat_map(|t| [t.income_cents, t.expense_cents])
        .max()
        .unwrap_or(100_000)
        .max(10_000);
    let chart_base_y = 706;
    let max_bar_h = 128;
    p1.draw_line(56, chart_base_y, 540, chart_base_y, slate, 8);

    for (i, mt) in m.trend.iter().enumerate() {
        let bx = 72 + (i as i32) * 78;
        let inc_h = (((mt.income_cents.max(0) * max_bar_h as i64) / max_val) as i32).clamp(2, max_bar_h);
        let exp_h = (((mt.expense_cents.max(0) * max_bar_h as i64) / max_val) as i32).clamp(2, max_bar_h);
        p1.fill_rect(bx, chart_base_y - inc_h, 22, inc_h, green);
        p1.fill_rect(bx + 26, chart_base_y - exp_h, 22, exp_h, red);
        p1.draw_text(bx + 12, chart_base_y + 15, 9, PdfFont::HelveticaBold, navy, &ascii_trunc(&mt.label, 6));
    }

    p1.draw_text(
        36,
        782,
        8,
        PdfFont::HelveticaOblique,
        muted,
        &format!(
            "Generated by LedgerBook (FreeModOS)  |  Trial Balance Debits={} Credits={} Diff={}",
            format_money_ascii(m.trial_balance.total_debits, cur),
            format_money_ascii(m.trial_balance.total_credits, cur),
            format_money_ascii(m.trial_balance.difference, cur)
        ),
    );
    pdf.add_page(p1);

    // ---------------- Page 2: Double-Entry Transactions Ledger ----------------
    let mut p2 = PdfPage::a4();
    p2.fill_rect(36, 32, 523, 44, navy);
    p2.draw_text(50, 56, 14, PdfFont::HelveticaBold, white, "Double-Entry Transactions Register");
    p2.draw_text(
        50,
        70,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(148, 163, 184),
        &format!(
            "{} transactions  |  Recurring monthly burn: {}",
            doc.transactions.len(),
            format_money_ascii(doc.recurring_monthly_burn_cents(), cur)
        ),
    );

    p2.fill_rect(36, 90, 523, 20, slate);
    p2.draw_text(42, 104, 8, PdfFont::HelveticaBold, white, "Date");
    p2.draw_text(104, 104, 8, PdfFont::HelveticaBold, white, "Payee");
    p2.draw_text(255, 104, 8, PdfFont::HelveticaBold, white, "Account");
    p2.draw_text(340, 104, 8, PdfFont::HelveticaBold, white, "Category");
    p2.draw_text(420, 104, 8, PdfFont::HelveticaBold, white, "Type");
    p2.draw_text(468, 104, 8, PdfFont::HelveticaBold, white, "Amount");
    p2.draw_text(540, 104, 8, PdfFont::HelveticaBold, white, "R");

    let max_rows = 30usize.min(doc.transactions.len());
    for (i, tx) in doc.transactions.iter().take(max_rows).enumerate() {
        let ry = 110 + (i as i32) * 21;
        if i % 2 == 1 {
            p2.fill_rect(36, ry, 523, 21, light_bg);
        }
        p2.stroke_rect(36, ry, 523, 21, border, 3);
        let amt_signed = match tx.tx_type {
            TxType::Expense => -tx.amount_cents.abs(),
            TxType::Income | TxType::Transfer => tx.amount_cents.abs(),
        };
        let amt_col = match tx.tx_type {
            TxType::Expense => red,
            TxType::Income => green,
            TxType::Transfer => blue,
        };
        p2.draw_text(42, ry + 14, 8, PdfFont::Courier, slate, &ascii_trunc(&tx.date, 10));
        p2.draw_text(104, ry + 14, 8, PdfFont::HelveticaBold, navy, &ascii_trunc(&tx.payee, 25));
        p2.draw_text(255, ry + 14, 8, PdfFont::Helvetica, slate, &ascii_trunc(doc.account_name(tx.account_id), 14));
        p2.draw_text(340, ry + 14, 8, PdfFont::Helvetica, slate, tx.category.short());
        p2.draw_text(420, ry + 14, 8, PdfFont::Helvetica, muted, tx.tx_type.short());
        p2.draw_text(468, ry + 14, 8, PdfFont::Courier, amt_col, &format_money_ascii(amt_signed, cur));
        p2.draw_text(540, ry + 14, 8, PdfFont::HelveticaBold, if tx.reconciled { green } else { muted }, if tx.reconciled { "Y" } else { "-" });
    }

    p2.draw_text(
        36,
        782,
        8,
        PdfFont::HelveticaOblique,
        muted,
        &format!(
            "Page 2/2  |  Savings Rate: {}%  |  Over-budget envelopes: {}",
            pct_i32(m.monthly_net_cents, m.monthly_income_cents),
            m.over_budget_count
        ),
    );
    pdf.add_page(p2);

    pdf.finish()
}

// ============================================================================
// 4. Lossless `.ledger.json` Serializer & Recursive-Descent Parser
// ============================================================================

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn serialize_ledger_json(doc: &LedgerDocument) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str(&format!("  \"format\": \"ledgerbook.v1\",\n"));
    out.push_str(&format!("  \"title\": {},\n", json_escape(&doc.title)));
    out.push_str(&format!("  \"month\": {},\n", json_escape(&doc.month_label)));
    out.push_str(&format!("  \"currency\": {},\n", json_escape(doc.currency.code())));

    out.push_str("  \"accounts\": [\n");
    for (i, a) in doc.accounts.iter().enumerate() {
        let comma = if i + 1 < doc.accounts.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\":{},\"name\":{},\"short\":{},\"kind\":{},\"opening_cents\":{},\"accent\":{}}}{}\n",
            a.id,
            json_escape(&a.name),
            json_escape(&a.short_name),
            json_escape(a.kind.label()),
            a.opening_cents,
            a.accent_rgb,
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"envelopes\": [\n");
    for (i, e) in doc.envelopes.iter().enumerate() {
        let comma = if i + 1 < doc.envelopes.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"category\":{},\"budgeted_cents\":{}}}{}\n",
            json_escape(e.category.name()),
            e.budgeted_cents,
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"transactions\": [\n");
    for (i, tx) in doc.transactions.iter().enumerate() {
        let comma = if i + 1 < doc.transactions.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\":{},\"date\":{},\"account_id\":{},\"transfer_to_id\":{},\"payee\":{},\"category\":{},\"memo\":{},\"amount_cents\":{},\"type\":{},\"reconciled\":{}}}{}\n",
            tx.id,
            json_escape(&tx.date),
            tx.account_id,
            tx.transfer_to_id,
            json_escape(&tx.payee),
            json_escape(tx.category.name()),
            json_escape(&tx.memo),
            tx.amount_cents,
            json_escape(tx.tx_type.label()),
            if tx.reconciled { "true" } else { "false" },
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"recurring\": [\n");
    for (i, r) in doc.recurring.iter().enumerate() {
        let comma = if i + 1 < doc.recurring.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\":{},\"name\":{},\"account_id\":{},\"category\":{},\"amount_cents\":{},\"due_day\":{},\"active\":{},\"posted\":{}}}{}\n",
            r.id,
            json_escape(&r.name),
            r.account_id,
            json_escape(r.category.name()),
            r.amount_cents,
            r.due_day,
            if r.active { "true" } else { "false" },
            if r.posted_this_month { "true" } else { "false" },
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"history\": [\n");
    for (i, h) in doc.history.iter().enumerate() {
        let comma = if i + 1 < doc.history.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"label\":{},\"income_cents\":{},\"expense_cents\":{}}}{}\n",
            json_escape(&h.label),
            h.income_cents,
            h.expense_cents,
            comma
        ));
    }
    out.push_str("  ]\n}\n");
    out
}

#[derive(Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn field(&self, key: &str) -> Option<&JsonVal> {
        if let JsonVal::Obj(entries) = self {
            entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    fn as_str(&self) -> Option<&str> {
        if let JsonVal::Str(s) = self { Some(s.as_str()) } else { None }
    }
    fn as_i64(&self) -> Option<i64> {
        if let JsonVal::Int(n) = self { Some(*n) } else { None }
    }
    fn as_bool(&self) -> Option<bool> {
        if let JsonVal::Bool(b) = self { Some(*b) } else { None }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        if let JsonVal::Arr(a) = self { Some(a.as_slice()) } else { None }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        let b = self.peek().ok_or_else(|| String::from("Unexpected EOF"))?;
        match b {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JsonVal::Int),
            _ => Err(format!("Unexpected byte at {}", self.pos)),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid literal at {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("Invalid UTF-8 int"))?;
        s.parse::<i64>().map_err(|_| format!("Invalid integer: {s}"))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err(String::from("Expected '\"'"));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos).ok_or_else(|| String::from("EOF in escape"))?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 <= self.bytes.len() {
                            if let Ok(hex) = core::str::from_utf8(&self.bytes[self.pos..self.pos + 4]) {
                                if let Ok(cp) = u32::from_str_radix(hex, 16) {
                                    if let Some(c) = char::from_u32(cp) {
                                        out.push(c);
                                    }
                                }
                            }
                            self.pos += 4;
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("EOF"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated string"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err(String::from("Expected ',' or ']'")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err(String::from("Expected ':'"));
            }
            self.pos += 1;
            let val = self.parse_val(depth)?;
            entries.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(entries));
                }
                _ => return Err(String::from("Expected ',' or '}'")),
            }
        }
    }
}

pub struct ParsedLedgerData {
    pub title: String,
    pub month_label: String,
    pub currency: Currency,
    pub accounts: Vec<Account>,
    pub envelopes: Vec<BudgetEnvelope>,
    pub transactions: Vec<Transaction>,
    pub recurring: Vec<RecurringBill>,
    pub history: Vec<MonthTrend>,
}

pub fn deserialize_ledger_json(text: &str) -> Result<ParsedLedgerData, String> {
    let mut p = JsonParser::new(text);
    let root = p.parse_val(0)?;
    let title = root
        .field("title")
        .and_then(|v| v.as_str())
        .unwrap_or("LedgerBook")
        .into();
    let month_label = root
        .field("month")
        .and_then(|v| v.as_str())
        .unwrap_or("2026-12")
        .into();
    let currency = root
        .field("currency")
        .and_then(|v| v.as_str())
        .map(Currency::from_code)
        .unwrap_or(Currency::Usd);

    let mut accounts = Vec::new();
    if let Some(arr) = root.field("accounts").and_then(|v| v.as_arr()) {
        for item in arr {
            let id = item.field("id").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as u32;
            let name = String::from(item.field("name").and_then(|v| v.as_str()).unwrap_or("Account"));
            let short_name = String::from(item.field("short").and_then(|v| v.as_str()).unwrap_or(&name));
            let kind = item
                .field("kind")
                .and_then(|v| v.as_str())
                .map(AccountKind::from_str_code)
                .unwrap_or(AccountKind::Asset);
            let opening_cents = item.field("opening_cents").and_then(|v| v.as_i64()).unwrap_or(0);
            let accent_rgb = item.field("accent").and_then(|v| v.as_i64()).unwrap_or(0x3B82F6) as u32;
            accounts.push(Account {
                id,
                name,
                short_name,
                kind,
                opening_cents,
                accent_rgb,
            });
        }
    }
    if accounts.is_empty() {
        return Err(String::from("JSON missing accounts"));
    }

    let mut envelopes = Vec::new();
    if let Some(arr) = root.field("envelopes").and_then(|v| v.as_arr()) {
        for item in arr {
            let cat = item
                .field("category")
                .and_then(|v| v.as_str())
                .and_then(Category::from_name)
                .unwrap_or(Category::Housing);
            let budgeted_cents = item.field("budgeted_cents").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
            envelopes.push(BudgetEnvelope {
                category: cat,
                budgeted_cents,
            });
        }
    }

    let mut transactions = Vec::new();
    if let Some(arr) = root.field("transactions").and_then(|v| v.as_arr()) {
        for item in arr {
            let id = item.field("id").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as u32;
            let date = String::from(item.field("date").and_then(|v| v.as_str()).unwrap_or("2026-12-01"));
            let account_id = item.field("account_id").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as u32;
            let transfer_to_id = item.field("transfer_to_id").and_then(|v| v.as_i64()).unwrap_or(2).max(1) as u32;
            let payee = String::from(item.field("payee").and_then(|v| v.as_str()).unwrap_or(""));
            let category = item
                .field("category")
                .and_then(|v| v.as_str())
                .and_then(Category::from_name)
                .unwrap_or(Category::Food);
            let memo = String::from(item.field("memo").and_then(|v| v.as_str()).unwrap_or(""));
            let amount_cents = item.field("amount_cents").and_then(|v| v.as_i64()).unwrap_or(0).abs();
            let tx_type = item
                .field("type")
                .and_then(|v| v.as_str())
                .and_then(TxType::from_name)
                .unwrap_or(TxType::Expense);
            let reconciled = item.field("reconciled").and_then(|v| v.as_bool()).unwrap_or(false);
            transactions.push(Transaction {
                id,
                date,
                account_id,
                transfer_to_id,
                payee,
                category,
                memo,
                amount_cents,
                tx_type,
                reconciled,
            });
        }
    }

    let mut recurring = Vec::new();
    if let Some(arr) = root.field("recurring").and_then(|v| v.as_arr()) {
        for item in arr {
            let id = item.field("id").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as u32;
            let name = String::from(item.field("name").and_then(|v| v.as_str()).unwrap_or("Bill"));
            let account_id = item.field("account_id").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as u32;
            let category = item
                .field("category")
                .and_then(|v| v.as_str())
                .and_then(Category::from_name)
                .unwrap_or(Category::Subscriptions);
            let amount_cents = item.field("amount_cents").and_then(|v| v.as_i64()).unwrap_or(0).abs();
            let due_day = item.field("due_day").and_then(|v| v.as_i64()).unwrap_or(1).clamp(1, 28) as u8;
            let active = item.field("active").and_then(|v| v.as_bool()).unwrap_or(true);
            let posted_this_month = item.field("posted").and_then(|v| v.as_bool()).unwrap_or(false);
            recurring.push(RecurringBill {
                id,
                name,
                account_id,
                category,
                amount_cents,
                due_day,
                active,
                posted_this_month,
            });
        }
    }

    let mut history = Vec::new();
    if let Some(arr) = root.field("history").and_then(|v| v.as_arr()) {
        for item in arr {
            let label = String::from(item.field("label").and_then(|v| v.as_str()).unwrap_or("Mo"));
            let income_cents = item.field("income_cents").and_then(|v| v.as_i64()).unwrap_or(0);
            let expense_cents = item.field("expense_cents").and_then(|v| v.as_i64()).unwrap_or(0);
            history.push(MonthTrend {
                label,
                income_cents,
                expense_cents,
            });
        }
    }

    Ok(ParsedLedgerData {
        title,
        month_label,
        currency,
        accounts,
        envelopes,
        transactions,
        recurring,
        history,
    })
}
