//! InvoiceCraft — Industry-standard exporters and lossless `.inv.json` workspace
//! serialization/parsing (pure integer, zero floats, `no_std + alloc` compatible):
//! - Print-Ready A4 PDF 1.4 invoice (`/home/invoice_<NUM>.pdf` + `/home/invoice.pdf`)
//! - RFC 4180 Accounting Ledger CSV (`/home/invoices.csv`)
//! - GitHub-Flavored Markdown Invoice (`/home/invoice.md`)
//! - Lossless Workspace `.inv.json` (`/home/invoicecraft.inv.json`)

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::model::{
    format_bps, format_money, format_money_plain, Currency, DocType, Invoice, InvoiceStatus,
    LineItem, SellerProfile,
};

pub const DEFAULT_JSON_PATH: &str = "/home/invoicecraft.inv.json";
pub const DEFAULT_CSV_PATH: &str = "/home/invoices.csv";
pub const DEFAULT_MD_PATH: &str = "/home/invoice.md";
pub const DEFAULT_PDF_PATH: &str = "/home/invoice.pdf";

/// Build the per-invoice PDF path `/home/invoice_<SAFE_NUM>.pdf`.
pub fn numbered_pdf_path(invoice_number: &str) -> String {
    let mut safe = String::with_capacity(invoice_number.len());
    for ch in invoice_number.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            safe.push(ch);
        } else if ch == ' ' {
            safe.push('_');
        }
    }
    if safe.is_empty() {
        String::from(DEFAULT_PDF_PATH)
    } else {
        format!("/home/invoice_{safe}.pdf")
    }
}

/// Truncate an ASCII string cleanly to `max_chars` with `...` for Base-14 PDF columns.
fn pdf_trunc(s: &str, max_chars: usize) -> String {
    let mut clean = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\t' => clean.push(' '),
            c if (c as u32) >= 0x20 && (c as u32) <= 0x7E => clean.push(c),
            _ => clean.push(' '),
        }
    }
    let clean = clean.trim();
    if clean.len() <= max_chars {
        return String::from(clean);
    }
    if max_chars <= 3 {
        return String::from(&clean[..max_chars]);
    }
    format!("{}...", &clean[..max_chars - 3])
}

/// Word-wrap ASCII text into lines of at most `max_chars` characters.
fn pdf_wrap(s: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        if cur.is_empty() {
            if word.len() <= max_chars {
                cur.push_str(word);
            } else {
                cur.push_str(&pdf_trunc(word, max_chars));
            }
        } else if cur.len() + 1 + word.len() <= max_chars {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
            cur = String::from(if word.len() <= max_chars {
                word
            } else {
                &word[..max_chars]
            });
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

/// Approximate right-aligned x coordinate in PDF points for Base-14 Helvetica/Courier.
fn approx_pdf_right_x(right_edge: i32, text: &str, size_pt: i32, bold: bool) -> i32 {
    // Pure integer average character width in tenths of `size_pt` (Helvetica ~ 0.52em, Bold ~ 0.56em)
    let per_char_tenths: i32 = if bold { 56 } else { 52 };
    let est_w = (text.len() as i32 * size_pt * per_char_tenths + 50) / 100;
    (right_edge - est_w).max(36)
}

/// Render a print-ready A4 (`595 x 842` pt) PDF 1.4 invoice using `studio_io::PdfDoc`.
pub fn export_invoice_pdf(seller: &SellerProfile, inv: &Invoice) -> Vec<u8> {
    let mut doc = PdfDoc::new(&format!("{} {}", inv.doc_type.upper(), inv.number));
    doc.author = seller.company.clone();

    let mut page = PdfPage::a4();
    let totals = inv.totals();

    let navy = PdfColor::rgb(22, 34, 58);
    let accent = PdfColor::rgb(37, 99, 235);
    let slate_dark = PdfColor::rgb(15, 23, 42);
    let slate_mid = PdfColor::rgb(71, 85, 105);
    let slate_light = PdfColor::rgb(241, 245, 249);
    let zebra = PdfColor::rgb(248, 250, 252);
    let border = PdfColor::rgb(203, 213, 225);
    let white = PdfColor::rgb(255, 255, 255);
    let status_col = PdfColor::from_xrgb(inv.status.badge_rgb());

    // 1. Corporate Header Banner (top 0..108 pt)
    page.fill_rect(0, 0, 595, 104, navy);
    page.fill_rect(0, 104, 595, 4, accent);

    page.draw_text(
        40,
        42,
        20,
        PdfFont::HelveticaBold,
        white,
        &pdf_trunc(&seller.company, 34),
    );
    page.draw_text(
        40,
        62,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(203, 213, 225),
        &pdf_trunc(&seller.address, 52),
    );
    page.draw_text(
        40,
        78,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(203, 213, 225),
        &pdf_trunc(&format!("{}  |  Tax ID: {}", seller.email, seller.tax_id), 56),
    );

    // Right side document type & number
    let doc_title = inv.doc_type.upper();
    page.draw_text(
        approx_pdf_right_x(555, doc_title, 22, true),
        44,
        22,
        PdfFont::HelveticaBold,
        white,
        doc_title,
    );
    page.draw_text(
        approx_pdf_right_x(555, &inv.number, 12, true),
        66,
        12,
        PdfFont::HelveticaBold,
        PdfColor::rgb(147, 197, 253),
        &inv.number,
    );

    // Status pill inside header
    page.fill_rect(471, 76, 84, 18, status_col);
    let st_txt = inv.status.upper();
    page.draw_text(
        471 + (84 - (st_txt.len() as i32 * 6)) / 2,
        89,
        9,
        PdfFont::HelveticaBold,
        white,
        st_txt,
    );

    // 2. Seller / Bill-To & Invoice Metadata Blocks (y = 126..222)
    page.fill_rect(40, 126, 290, 96, zebra);
    page.stroke_rect(40, 126, 290, 96, border, 8);
    page.draw_text(52, 144, 9, PdfFont::HelveticaBold, accent, "BILL TO");
    page.draw_text(
        52,
        164,
        13,
        PdfFont::HelveticaBold,
        slate_dark,
        &pdf_trunc(&inv.client_name, 36),
    );
    page.draw_text(
        52,
        182,
        10,
        PdfFont::Helvetica,
        slate_mid,
        &pdf_trunc(&inv.client_email, 42),
    );
    page.draw_text(
        52,
        198,
        10,
        PdfFont::Helvetica,
        slate_mid,
        &pdf_trunc(&inv.client_address, 44),
    );

    page.fill_rect(346, 126, 209, 96, zebra);
    page.stroke_rect(346, 126, 209, 96, border, 8);
    page.draw_text(358, 144, 9, PdfFont::HelveticaBold, accent, "DETAILS");
    let meta_rows = [
        ("Issue Date:", inv.issue_date.as_str()),
        ("Due Date:", inv.due_date.as_str()),
        ("Currency:", inv.currency.code()),
        ("Terms:", inv.terms.as_str()),
    ];
    for (idx, (k, v)) in meta_rows.iter().enumerate() {
        let ry = 162 + idx as i32 * 16;
        page.draw_text(358, ry, 9, PdfFont::HelveticaBold, slate_mid, k);
        page.draw_text(
            422,
            ry,
            9,
            PdfFont::Helvetica,
            slate_dark,
            &pdf_trunc(v, 22),
        );
    }

    // 3. Bordered Line-Item Table (y = 242..)
    let table_x = 40;
    let table_w = 515;
    let hdr_y = 242;
    let hdr_h = 24;
    page.fill_rect(table_x, hdr_y, table_w, hdr_h, navy);
    page.draw_text(48, hdr_y + 16, 9, PdfFont::HelveticaBold, white, "#");
    page.draw_text(74, hdr_y + 16, 9, PdfFont::HelveticaBold, white, "DESCRIPTION");
    page.draw_text(340, hdr_y + 16, 9, PdfFont::HelveticaBold, white, "QTY");
    page.draw_text(388, hdr_y + 16, 9, PdfFont::HelveticaBold, white, "UNIT PRICE");
    page.draw_text(476, hdr_y + 16, 9, PdfFont::HelveticaBold, white, "AMOUNT");

    let row_h = 26;
    let mut cur_y = hdr_y + hdr_h;
    let max_rows_page1 = 13usize;
    let visible_count = inv.items.len().min(max_rows_page1);

    for (i, item) in inv.items.iter().take(visible_count).enumerate() {
        if i % 2 == 1 {
            page.fill_rect(table_x, cur_y, table_w, row_h, zebra);
        }
        page.stroke_rect(table_x, cur_y, table_w, row_h, border, 5);
        let text_y = cur_y + 17;
        page.draw_text(48, text_y, 10, PdfFont::Helvetica, slate_mid, &format!("{}", i + 1));
        page.draw_text(
            74,
            text_y,
            10,
            PdfFont::Helvetica,
            slate_dark,
            &pdf_trunc(&item.description, 40),
        );
        let qty_s = format!("{}", item.qty);
        page.draw_text(342, text_y, 10, PdfFont::Helvetica, slate_dark, &qty_s);
        let unit_s = format_money(item.unit_price, inv.currency, true);
        page.draw_text(
            approx_pdf_right_x(462, &unit_s, 10, false),
            text_y,
            10,
            PdfFont::Helvetica,
            slate_dark,
            &unit_s,
        );
        let amt_s = format_money(item.line_total(), inv.currency, true);
        page.draw_text(
            approx_pdf_right_x(547, &amt_s, 10, true),
            text_y,
            10,
            PdfFont::HelveticaBold,
            slate_dark,
            &amt_s,
        );
        cur_y += row_h;
    }

    if inv.items.len() > max_rows_page1 {
        let extra = inv.items.len() - max_rows_page1;
        page.stroke_rect(table_x, cur_y, table_w, 22, border, 5);
        page.draw_text(
            74,
            cur_y + 15,
            9,
            PdfFont::HelveticaOblique,
            slate_mid,
            &format!("... and {extra} additional line item(s)"),
        );
        cur_y += 22;
    }

    // Outer table frame + subtle vertical separators
    let table_h = cur_y - hdr_y;
    page.stroke_rect(table_x, hdr_y, table_w, table_h, navy, 10);
    for col_x in [66, 330, 376, 468] {
        page.draw_line(col_x, hdr_y + hdr_h, col_x, cur_y, border, 4);
    }

    // 4. Financial Totals Breakdown Box (right-aligned)
    let sum_y = (cur_y + 18).min(610);
    let box_x = 325;
    let box_w = 230;
    page.fill_rect(box_x, sum_y, box_w, 96, zebra);
    page.stroke_rect(box_x, sum_y, box_w, 96, border, 8);

    let sub_s = format_money(totals.subtotal, inv.currency, true);
    let disc_lbl = format!("Discount ({})", format_bps(inv.discount_bps));
    let disc_s = if totals.discount_amount > 0 {
        format!("-{}", format_money(totals.discount_amount, inv.currency, true))
    } else {
        format_money(0, inv.currency, true)
    };
    let tax_lbl = format!("VAT / Tax ({})", format_bps(inv.tax_bps));
    let tax_s = format_money(totals.tax_amount, inv.currency, true);
    let grand_s = format_money(totals.grand_total, inv.currency, true);

    page.draw_text(box_x + 12, sum_y + 20, 10, PdfFont::Helvetica, slate_mid, "Subtotal");
    page.draw_text(
        approx_pdf_right_x(box_x + box_w - 12, &sub_s, 10, false),
        sum_y + 20,
        10,
        PdfFont::Helvetica,
        slate_dark,
        &sub_s,
    );

    page.draw_text(box_x + 12, sum_y + 38, 10, PdfFont::Helvetica, slate_mid, &disc_lbl);
    page.draw_text(
        approx_pdf_right_x(box_x + box_w - 12, &disc_s, 10, false),
        sum_y + 38,
        10,
        PdfFont::Helvetica,
        slate_dark,
        &disc_s,
    );

    page.draw_text(box_x + 12, sum_y + 56, 10, PdfFont::Helvetica, slate_mid, &tax_lbl);
    page.draw_text(
        approx_pdf_right_x(box_x + box_w - 12, &tax_s, 10, false),
        sum_y + 56,
        10,
        PdfFont::Helvetica,
        slate_dark,
        &tax_s,
    );

    // Highlighted Grand Total bar
    page.fill_rect(box_x, sum_y + 66, box_w, 30, navy);
    page.draw_text(
        box_x + 12,
        sum_y + 86,
        11,
        PdfFont::HelveticaBold,
        white,
        "GRAND TOTAL",
    );
    page.draw_text(
        approx_pdf_right_x(box_x + box_w - 12, &grand_s, 12, true),
        sum_y + 86,
        12,
        PdfFont::HelveticaBold,
        white,
        &grand_s,
    );

    // Notes block on the left of totals box
    page.fill_rect(40, sum_y, 270, 96, slate_light);
    page.stroke_rect(40, sum_y, 270, 96, border, 8);
    page.draw_text(52, sum_y + 18, 9, PdfFont::HelveticaBold, accent, "NOTES & PAYMENT INSTRUCTIONS");
    let note_lines = pdf_wrap(&inv.notes, 42, 3);
    for (li, line) in note_lines.iter().enumerate() {
        page.draw_text(52, sum_y + 36 + li as i32 * 14, 9, PdfFont::Helvetica, slate_dark, line);
    }
    page.draw_text(
        52,
        sum_y + 84,
        9,
        PdfFont::HelveticaBold,
        slate_mid,
        &pdf_trunc(&seller.bank_info, 44),
    );

    // 5. Payment Footer (bottom of A4)
    page.draw_line(40, 782, 555, 782, border, 8);
    page.draw_text(
        40,
        800,
        9,
        PdfFont::Helvetica,
        slate_mid,
        &pdf_trunc(
            &format!(
                "{}  |  {}  |  Tax ID: {}",
                seller.company, seller.email, seller.tax_id
            ),
            84,
        ),
    );
    page.draw_text(
        40,
        816,
        8,
        PdfFont::HelveticaOblique,
        slate_mid,
        "Generated with InvoiceCraft for FreeModOS - Thank you for your business.",
    );

    doc.add_page(page);
    doc.finish()
}

/// RFC 4180 CSV field escaping.
fn csv_escape(field: &str) -> String {
    let needs_quote = field.contains(',')
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r');
    if !needs_quote {
        return String::from(field);
    }
    let mut out = String::with_capacity(field.len() + 4);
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

/// Export all workspace invoices to an RFC 4180 Accounting Ledger CSV for tax filing / GridStudio.
pub fn export_ledger_csv(invoices: &[Invoice]) -> String {
    let mut out = String::from(
        "Number,Type,Status,Client,ClientEmail,IssueDate,DueDate,Currency,Items,Subtotal,DiscountBps,Discount,TaxBps,Tax,GrandTotal,Terms,Notes\r\n",
    );
    for inv in invoices {
        let t = inv.totals();
        let row = [
            csv_escape(&inv.number),
            csv_escape(inv.doc_type.name()),
            csv_escape(inv.status.name()),
            csv_escape(&inv.client_name),
            csv_escape(&inv.client_email),
            csv_escape(&inv.issue_date),
            csv_escape(&inv.due_date),
            csv_escape(inv.currency.code()),
            format!("{}", inv.items.len()),
            format_money_plain(t.subtotal, inv.currency),
            format!("{}", inv.discount_bps),
            format_money_plain(t.discount_amount, inv.currency),
            format!("{}", inv.tax_bps),
            format_money_plain(t.tax_amount, inv.currency),
            format_money_plain(t.grand_total, inv.currency),
            csv_escape(&inv.terms),
            csv_escape(&inv.notes),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Export the active invoice to a clean GitHub-Flavored Markdown document.
pub fn export_invoice_markdown(seller: &SellerProfile, inv: &Invoice) -> String {
    let t = inv.totals();
    let mut out = String::with_capacity(1024);
    out.push_str(&format!("# {} {}\n\n", inv.doc_type.upper(), inv.number));
    out.push_str(&format!(
        "- **Status**: {}\n- **From**: {} ({})\n- **Bill To**: {} ({})\n- **Address**: {}\n- **Issue Date**: {} | **Due Date**: {}\n- **Currency**: {} | **Terms**: {}\n\n",
        inv.status.name(),
        seller.company,
        seller.email,
        inv.client_name,
        inv.client_email,
        inv.client_address,
        inv.issue_date,
        inv.due_date,
        inv.currency.code(),
        inv.terms
    ));
    out.push_str("| # | Description | Qty | Unit Price | Line Total |\n");
    out.push_str("|---:|---|---:|---:|---:|\n");
    for (i, item) in inv.items.iter().enumerate() {
        let desc = item.description.replace('|', "/");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            i + 1,
            desc,
            item.qty,
            format_money(item.unit_price, inv.currency, false),
            format_money(item.line_total(), inv.currency, false)
        ));
    }
    out.push_str("\n## Summary\n");
    out.push_str(&format!(
        "- **Subtotal**: {}\n",
        format_money(t.subtotal, inv.currency, false)
    ));
    out.push_str(&format!(
        "- **Discount ({})**: -{}\n",
        format_bps(inv.discount_bps),
        format_money(t.discount_amount, inv.currency, false)
    ));
    out.push_str(&format!(
        "- **VAT / Tax ({})**: {}\n",
        format_bps(inv.tax_bps),
        format_money(t.tax_amount, inv.currency, false)
    ));
    out.push_str(&format!(
        "- **Grand Total**: **{}**\n\n",
        format_money(t.grand_total, inv.currency, false)
    ));
    out.push_str(&format!("**Notes**: {}\n", inv.notes));
    out.push_str(&format!("**Payment**: {} | Tax ID: {}\n", seller.bank_info, seller.tax_id));
    out
}

// ============================================================================
// Lossless `.inv.json` Serializer & Minimal Zero-Float JSON Parser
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
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Workspace snapshot persisted in `.inv.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceData {
    pub seller: SellerProfile,
    pub next_seq: u32,
    pub selected_invoice_id: Option<u32>,
    pub invoices: Vec<Invoice>,
}

pub fn serialize_workspace_json(data: &WorkspaceData) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n  \"format\": \"invoicecraft.v1\",\n");
    out.push_str(&format!("  \"next_seq\": {},\n", data.next_seq));
    out.push_str(&format!(
        "  \"selected_invoice_id\": {},\n",
        data.selected_invoice_id.unwrap_or(0)
    ));
    out.push_str("  \"seller\": {\n");
    out.push_str(&format!("    \"company\": {},\n", json_escape(&data.seller.company)));
    out.push_str(&format!("    \"email\": {},\n", json_escape(&data.seller.email)));
    out.push_str(&format!("    \"address\": {},\n", json_escape(&data.seller.address)));
    out.push_str(&format!("    \"tax_id\": {},\n", json_escape(&data.seller.tax_id)));
    out.push_str(&format!("    \"bank_info\": {}\n", json_escape(&data.seller.bank_info)));
    out.push_str("  },\n  \"invoices\": [\n");
    for (ii, inv) in data.invoices.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", inv.id));
        out.push_str(&format!("      \"number\": {},\n", json_escape(&inv.number)));
        out.push_str(&format!("      \"doc_type\": {},\n", json_escape(inv.doc_type.name())));
        out.push_str(&format!("      \"status\": {},\n", json_escape(inv.status.name())));
        out.push_str(&format!("      \"currency\": {},\n", json_escape(inv.currency.code())));
        out.push_str(&format!("      \"client_name\": {},\n", json_escape(&inv.client_name)));
        out.push_str(&format!("      \"client_email\": {},\n", json_escape(&inv.client_email)));
        out.push_str(&format!("      \"client_address\": {},\n", json_escape(&inv.client_address)));
        out.push_str(&format!("      \"issue_date\": {},\n", json_escape(&inv.issue_date)));
        out.push_str(&format!("      \"due_date\": {},\n", json_escape(&inv.due_date)));
        out.push_str(&format!("      \"terms\": {},\n", json_escape(&inv.terms)));
        out.push_str(&format!("      \"notes\": {},\n", json_escape(&inv.notes)));
        out.push_str(&format!("      \"discount_bps\": {},\n", inv.discount_bps));
        out.push_str(&format!("      \"tax_bps\": {},\n", inv.tax_bps));
        out.push_str("      \"items\": [\n");
        for (li, it) in inv.items.iter().enumerate() {
            out.push_str(&format!(
                "        {{\"id\": {}, \"description\": {}, \"qty\": {}, \"unit_price\": {}}}",
                it.id,
                json_escape(&it.description),
                it.qty,
                it.unit_price
            ));
            if li + 1 < inv.items.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("      ]\n    }");
        if ii + 1 < data.invoices.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool,
    Int(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn as_obj(&self) -> Option<&[(String, JVal)]> {
        match self {
            Self::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&JVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            Self::Arr(v) => Some(v),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\n' | b'\r' | b'\t' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, &'static str> {
        if depth > 32 {
            return Err("JSON nesting too deep");
        }
        match self.peek().ok_or("Unexpected EOF")? {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JVal::Str),
            b't' => self.consume_lit(b"true").map(|_| JVal::Bool),
            b'f' => self.consume_lit(b"false").map(|_| JVal::Bool),
            b'n' => self.consume_lit(b"null").map(|_| JVal::Null),
            b'-' | b'0'..=b'9' => self.parse_int().map(JVal::Int),
            _ => Err("Unexpected JSON token"),
        }
    }

    fn consume_lit(&mut self, lit: &[u8]) -> Result<(), &'static str> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err("Invalid JSON literal")
        }
    }

    fn parse_str(&mut self) -> Result<String, &'static str> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err("Expected quote");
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
                let esc = *self.bytes.get(self.pos).ok_or("Unterminated escape")?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = self.bytes.get(self.pos..self.pos + 4).ok_or("Short \\u")?;
                        self.pos += 4;
                        let s = core::str::from_utf8(hex).map_err(|_| "Bad \\u")?;
                        let code = u32::from_str_radix(s, 16).map_err(|_| "Bad \\u hex")?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                let rest = core::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| "Invalid UTF-8")?;
                let ch = rest.chars().next().ok_or("EOF in string")?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("Unterminated JSON string")
    }

    fn parse_int(&mut self) -> Result<i64, &'static str> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == digit_start {
            return Err("Invalid integer");
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "Bad int utf8")?;
        // Skip optional fractional part if an external editor wrote `.0`
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while let Some(&b) = self.bytes.get(self.pos) {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        s.parse::<i64>().map_err(|_| "Integer overflow")
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, &'static str> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err("Expected ',' or ']'"),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, &'static str> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            if self.peek() != Some(b':') {
                return Err("Expected ':'");
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err("Expected ',' or '}'"),
            }
        }
    }
}

pub fn parse_workspace_json(src: &str) -> Result<WorkspaceData, &'static str> {
    let mut p = JsonParser::new(src);
    let root = p.parse_val(0)?;
    let seller_v = root.get("seller").ok_or("Missing seller object")?;
    let seller = SellerProfile {
        company: String::from(seller_v.get("company").and_then(JVal::as_str).unwrap_or("Studio")),
        email: String::from(seller_v.get("email").and_then(JVal::as_str).unwrap_or("")),
        address: String::from(seller_v.get("address").and_then(JVal::as_str).unwrap_or("")),
        tax_id: String::from(seller_v.get("tax_id").and_then(JVal::as_str).unwrap_or("")),
        bank_info: String::from(seller_v.get("bank_info").and_then(JVal::as_str).unwrap_or("")),
    };
    let next_seq = root
        .get("next_seq")
        .and_then(JVal::as_i64)
        .unwrap_or(1)
        .clamp(1, 999_999) as u32;
    let sel_raw = root
        .get("selected_invoice_id")
        .and_then(JVal::as_i64)
        .unwrap_or(0);
    let selected_invoice_id = if sel_raw > 0 { Some(sel_raw as u32) } else { None };

    let inv_arr = root
        .get("invoices")
        .and_then(JVal::as_arr)
        .ok_or("Missing invoices array")?;
    let mut invoices = Vec::with_capacity(inv_arr.len());
    for (idx, iv) in inv_arr.iter().enumerate() {
        let id = iv
            .get("id")
            .and_then(JVal::as_i64)
            .unwrap_or((idx + 1) as i64)
            .max(1) as u32;
        let items_arr = iv.get("items").and_then(JVal::as_arr).unwrap_or(&[]);
        let mut items = Vec::with_capacity(items_arr.len());
        for (li, lv) in items_arr.iter().enumerate() {
            items.push(LineItem {
                id: lv
                    .get("id")
                    .and_then(JVal::as_i64)
                    .unwrap_or((li + 1) as i64)
                    .max(1) as u32,
                description: String::from(
                    lv.get("description").and_then(JVal::as_str).unwrap_or("Service Item"),
                ),
                qty: lv
                    .get("qty")
                    .and_then(JVal::as_i64)
                    .unwrap_or(1)
                    .clamp(1, 9_999) as i32,
                unit_price: lv
                    .get("unit_price")
                    .and_then(JVal::as_i64)
                    .unwrap_or(0)
                    .clamp(0, 999_999_999_999),
            });
        }
        invoices.push(Invoice {
            id,
            number: String::from(iv.get("number").and_then(JVal::as_str).unwrap_or("INV-2026-001")),
            doc_type: DocType::from_str(
                iv.get("doc_type").and_then(JVal::as_str).unwrap_or("Invoice"),
            ),
            status: InvoiceStatus::from_str(
                iv.get("status").and_then(JVal::as_str).unwrap_or("Draft"),
            ),
            currency: Currency::from_str(
                iv.get("currency").and_then(JVal::as_str).unwrap_or("USD"),
            ),
            client_name: String::from(
                iv.get("client_name").and_then(JVal::as_str).unwrap_or("Client"),
            ),
            client_email: String::from(iv.get("client_email").and_then(JVal::as_str).unwrap_or("")),
            client_address: String::from(
                iv.get("client_address").and_then(JVal::as_str).unwrap_or(""),
            ),
            issue_date: String::from(
                iv.get("issue_date").and_then(JVal::as_str).unwrap_or("2026-03-25"),
            ),
            due_date: String::from(
                iv.get("due_date").and_then(JVal::as_str).unwrap_or("2026-04-09"),
            ),
            terms: String::from(iv.get("terms").and_then(JVal::as_str).unwrap_or("Net 15")),
            notes: String::from(iv.get("notes").and_then(JVal::as_str).unwrap_or("")),
            discount_bps: iv
                .get("discount_bps")
                .and_then(JVal::as_i64)
                .unwrap_or(0)
                .clamp(0, 10_000) as i32,
            tax_bps: iv
                .get("tax_bps")
                .and_then(JVal::as_i64)
                .unwrap_or(0)
                .clamp(0, 10_000) as i32,
            items,
        });
    }
    Ok(WorkspaceData {
        seller,
        next_seq,
        selected_invoice_id,
        invoices,
    })
}
