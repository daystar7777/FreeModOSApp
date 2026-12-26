//! InvoiceCraft — Preloaded 5-invoice executive freelancer & studio showcase
//! (`INV-2026-041` .. `INV-2026-045` spanning Paid, Sent, Draft, Overdue and USD/EUR/KRW).

use alloc::{string::String, vec, vec::Vec};

use crate::model::{Currency, DocType, Invoice, InvoiceStatus, LineItem, SellerProfile};

pub fn default_seller() -> SellerProfile {
    SellerProfile {
        company: String::from("Northstar Digital Studio"),
        email: String::from("billing@northstar.studio"),
        address: String::from("420 Market St, Suite 900, San Francisco, CA"),
        tax_id: String::from("US-84-2910482"),
        bank_info: String::from("ACH/Wire: First Republic #4091-8821"),
    }
}

/// Build the rich preloaded 5-invoice workspace (`INV-2026-041`..`045`).
/// Returns `(seller, invoices, next_invoice_id, next_item_id, next_seq_num)`.
pub fn build_showcase() -> (SellerProfile, Vec<Invoice>, u32, u32, u32) {
    let seller = default_seller();
    let invoices = vec![
        Invoice {
            id: 1,
            number: String::from("INV-2026-041"),
            doc_type: DocType::Invoice,
            status: InvoiceStatus::Paid,
            currency: Currency::Usd,
            client_name: String::from("Acme Robotics Inc."),
            client_email: String::from("ap@acmerobotics.io"),
            client_address: String::from("880 Innovation Way, Austin, TX"),
            issue_date: String::from("2026-03-02"),
            due_date: String::from("2026-03-17"),
            terms: String::from("Net 15 - Wire / ACH"),
            notes: String::from("Paid in full via ACH ref #99412. Thank you!"),
            discount_bps: 500, // 5%
            tax_bps: 1000,     // 10%
            items: vec![
                LineItem {
                    id: 101,
                    description: String::from("Design System & Component Kit"),
                    qty: 1,
                    unit_price: 280_000, // $2,800.00
                },
                LineItem {
                    id: 102,
                    description: String::from("Embedded UI Prototyping (hrs)"),
                    qty: 14,
                    unit_price: 14_500, // $145.00
                },
                LineItem {
                    id: 103,
                    description: String::from("Accessibility & QA Sign-off"),
                    qty: 4,
                    unit_price: 12_500, // $125.00
                },
            ],
        },
        Invoice {
            id: 2,
            number: String::from("INV-2026-042"),
            doc_type: DocType::Invoice,
            status: InvoiceStatus::Sent,
            currency: Currency::Usd,
            client_name: String::from("Solstice Cloud Labs"),
            client_email: String::from("finance@solstice.cloud"),
            client_address: String::from("155 King St, Seattle, WA"),
            issue_date: String::from("2026-03-18"),
            due_date: String::from("2026-04-02"),
            terms: String::from("Net 15 - Bank Transfer"),
            notes: String::from("Q1 telemetry platform architecture sprint milestone."),
            discount_bps: 0,
            tax_bps: 1000, // 10%
            items: vec![
                LineItem {
                    id: 104,
                    description: String::from("API Telemetry Dashboard UI"),
                    qty: 18,
                    unit_price: 15_000, // $150.00
                },
                LineItem {
                    id: 105,
                    description: String::from("Rust Core SDK Integration"),
                    qty: 8,
                    unit_price: 17_500, // $175.00
                },
                LineItem {
                    id: 106,
                    description: String::from("Technical Documentation Pack"),
                    qty: 1,
                    unit_price: 45_000, // $450.00
                },
            ],
        },
        Invoice {
            id: 3,
            number: String::from("INV-2026-043"),
            doc_type: DocType::Quote,
            status: InvoiceStatus::Draft,
            currency: Currency::Eur,
            client_name: String::from("Nordic FinTech GmbH"),
            client_email: String::from("billing@nordicfintech.eu"),
            client_address: String::from("Friedrichstr. 112, Berlin, DE"),
            issue_date: String::from("2026-03-22"),
            due_date: String::from("2026-04-21"),
            terms: String::from("Valid 30 days - SEPA"),
            notes: String::from("Proposal for Q2 multi-currency billing portal redesign."),
            discount_bps: 1000, // 10%
            tax_bps: 2000,      // 20%
            items: vec![
                LineItem {
                    id: 107,
                    description: String::from("UX Research & Billing Flows"),
                    qty: 12,
                    unit_price: 16_000, // EUR 160.00
                },
                LineItem {
                    id: 108,
                    description: String::from("Interactive Prototype Handoff"),
                    qty: 1,
                    unit_price: 148_000, // EUR 1,480.00
                },
            ],
        },
        Invoice {
            id: 4,
            number: String::from("INV-2026-044"),
            doc_type: DocType::Invoice,
            status: InvoiceStatus::Overdue,
            currency: Currency::Krw,
            client_name: String::from("Hanbit Mobility Co."),
            client_email: String::from("accounts@hanbit.kr"),
            client_address: String::from("Teheran-ro 231, Gangnam-gu, Seoul"),
            issue_date: String::from("2026-02-15"),
            due_date: String::from("2026-03-01"),
            terms: String::from("Net 14 - KRW Wire"),
            notes: String::from("Payment overdue. Please remit to studio KRW account."),
            discount_bps: 0,
            tax_bps: 1000, // 10% Korean VAT
            items: vec![
                LineItem {
                    id: 109,
                    description: String::from("EV Cluster Theme & Icon Pack"),
                    qty: 1,
                    unit_price: 1_800_000, // KRW 1,800,000
                },
                LineItem {
                    id: 110,
                    description: String::from("HMI Typography Calibration"),
                    qty: 10,
                    unit_price: 120_000, // KRW 120,000
                },
                LineItem {
                    id: 111,
                    description: String::from("On-Device Performance Audit"),
                    qty: 1,
                    unit_price: 600_000, // KRW 600,000
                },
            ],
        },
        Invoice {
            id: 5,
            number: String::from("INV-2026-045"),
            doc_type: DocType::Receipt,
            status: InvoiceStatus::Paid,
            currency: Currency::Usd,
            client_name: String::from("Vanguard BioSystems"),
            client_email: String::from("ap@vanguardbio.com"),
            client_address: String::from("200 Longwood Ave, Boston, MA"),
            issue_date: String::from("2026-03-10"),
            due_date: String::from("2026-03-10"),
            terms: String::from("Due on Receipt - Card"),
            notes: String::from("Payment received in full. Receipt issued automatically."),
            discount_bps: 0,
            tax_bps: 0,
            items: vec![
                LineItem {
                    id: 112,
                    description: String::from("Executive Pitch Deck Visuals"),
                    qty: 1,
                    unit_price: 120_000, // $1,200.00
                },
                LineItem {
                    id: 113,
                    description: String::from("Print & Vector Asset Package"),
                    qty: 2,
                    unit_price: 22_500, // $225.00
                },
            ],
        },
    ];
    (seller, invoices, 6, 114, 46)
}
