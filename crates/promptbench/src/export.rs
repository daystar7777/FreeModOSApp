//! PromptBench — Industry-standard exports & project serialization:
//! 1. Eval Matrix CSV (`/home/prompt_eval.csv`)
//! 2. Markdown Diff & Score Report (`/home/prompt_eval.md`)
//! 3. A4 Executive Eval PDF 1.4 (`/home/prompt_eval.pdf`) via `studio_io::PdfDoc`
//! 4. Promptfoo-style `.bench.json` lossless round-trip serializer & zero-float parser

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::diff::{compute_word_diff, DiffKind};
use crate::engine::BenchDocument;
use crate::model::{
    format_signed_tenths, format_tenths, format_usd_from_micro, AssertionsConfig, BenchCase,
    ModelProfile, RubricScores, VariantEval, Winner, WinnerOverride,
};

// =============================================================================
// 1. Eval Matrix CSV (RFC 4180)
// =============================================================================

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        let mut out = String::with_capacity(s.len() + 4);
        out.push('"');
        for ch in s.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
        out
    } else {
        String::from(s)
    }
}

pub fn export_csv(doc: &BenchDocument) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str(
        "id,name,winner,override,score_a,score_b,acc_a,fmt_a,saf_a,con_a,acc_b,fmt_b,saf_b,con_b,\
         in_tok_a,out_tok_a,in_tok_b,out_tok_b,lat_a_ms,lat_b_ms,cost10k_a_usd,cost10k_b_usd,\
         assert_a,assert_b,model\n",
    );
    for c in &doc.cases {
        let row = format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}/{},{}/{},{}\n",
            c.id,
            csv_escape(&c.name),
            c.winner.badge(),
            c.winner_override.id(),
            format_tenths(c.eval_a.final_score_tenths),
            format_tenths(c.eval_b.final_score_tenths),
            c.rubric_a.accuracy,
            c.rubric_a.format,
            c.rubric_a.safety,
            c.rubric_a.concise,
            c.rubric_b.accuracy,
            c.rubric_b.format,
            c.rubric_b.safety,
            c.rubric_b.concise,
            c.eval_a.in_tokens,
            c.eval_a.out_tokens,
            c.eval_b.in_tokens,
            c.eval_b.out_tokens,
            c.eval_a.latency_ms,
            c.eval_b.latency_ms,
            format_usd_from_micro(c.eval_a.cost_10k_micro),
            format_usd_from_micro(c.eval_b.cost_10k_micro),
            c.eval_a.assertions.passed_count(),
            c.eval_a.assertions.total_count(),
            c.eval_b.assertions.passed_count(),
            c.eval_b.assertions.total_count(),
            csv_escape(doc.model.name()),
        );
        out.push_str(&row);
    }
    out
}

// =============================================================================
// 2. Markdown Diff & Score Report
// =============================================================================

pub fn export_markdown(doc: &BenchDocument) -> String {
    let sum = doc.summary();
    let delta = sum.avg_score_b_tenths as i32 - sum.avg_score_a_tenths as i32;
    let mut out = String::with_capacity(4096);

    out.push_str("# PromptBench Evaluation Report\n\n");
    out.push_str(&format!(
        "- **Result**: **{}** (B: {} | A: {} | Tie: {})\n",
        sum.headline, sum.wins_b, sum.wins_a, sum.ties
    ));
    out.push_str(&format!(
        "- **Composite Score**: Variant A `{}/5.0` vs Variant B `{}/5.0` (`{}`)\n",
        format_tenths(sum.avg_score_a_tenths),
        format_tenths(sum.avg_score_b_tenths),
        format_signed_tenths(delta)
    ));
    out.push_str(&format!(
        "- **Assertions Passed**: Variant A `{}/{}` vs Variant B `{}/{}`\n",
        sum.asserts_pass_a, sum.asserts_total_a, sum.asserts_pass_b, sum.asserts_total_b
    ));
    out.push_str(&format!(
        "- **Model Profile**: `{}` ({})\n",
        doc.model.name(),
        doc.model.pricing_summary()
    ));
    out.push_str(&format!(
        "- **Projected 10k-Call Cost**: Variant A `{}` ({} in / {} out, {} ms) vs Variant B `{}` ({} in / {} out, {} ms)\n\n",
        format_usd_from_micro(sum.avg_cost_10k_a),
        sum.avg_in_a,
        sum.avg_out_a,
        sum.avg_lat_a,
        format_usd_from_micro(sum.avg_cost_10k_b),
        sum.avg_in_b,
        sum.avg_out_b,
        sum.avg_lat_b,
    ));

    out.push_str("## System Prompts\n\n");
    out.push_str(&format!("**Prompt A (Baseline)**:\n> {}\n\n", doc.sys_prompt_a));
    out.push_str(&format!("**Prompt B (Candidate)**:\n> {}\n\n", doc.sys_prompt_b));

    out.push_str("## Benchmark Matrix\n\n");
    out.push_str("| # | Case | Winner | Score A | Score B | Asserts A/B | Tokens A/B | 10k Cost A/B |\n");
    out.push_str("|---:|---|:---:|---:|---:|:---:|:---:|:---:|\n");
    for c in &doc.cases {
        out.push_str(&format!(
            "| {} | {} | **{}** | {} | {} | {}/{} vs {}/{} | {}t vs {}t | {} vs {} |\n",
            c.id,
            c.name,
            c.winner.badge(),
            format_tenths(c.eval_a.final_score_tenths),
            format_tenths(c.eval_b.final_score_tenths),
            c.eval_a.assertions.passed_count(),
            c.eval_a.assertions.total_count(),
            c.eval_b.assertions.passed_count(),
            c.eval_b.assertions.total_count(),
            c.eval_a.out_tokens,
            c.eval_b.out_tokens,
            format_usd_from_micro(c.eval_a.cost_10k_micro),
            format_usd_from_micro(c.eval_b.cost_10k_micro),
        ));
    }

    out.push_str("\n## Per-Case Word-Level Diffs\n\n");
    for c in &doc.cases {
        let diff = compute_word_diff(&c.output_a, &c.output_b);
        out.push_str(&format!(
            "### Case #{}: {} — Winner: {} (A {} vs B {})\n\n",
            c.id,
            c.name,
            c.winner.label(),
            format_tenths(c.eval_a.final_score_tenths),
            format_tenths(c.eval_b.final_score_tenths),
        ));
        out.push_str(&format!("- **Input**: {}\n", c.input));
        out.push_str(&format!(
            "- **Rubric A**: Acc {}, Fmt {}, Saf {}, Con {} | **Rubric B**: Acc {}, Fmt {}, Saf {}, Con {}\n",
            c.rubric_a.accuracy, c.rubric_a.format, c.rubric_a.safety, c.rubric_a.concise,
            c.rubric_b.accuracy, c.rubric_b.format, c.rubric_b.safety, c.rubric_b.concise,
        ));
        out.push_str(&format!(
            "- **Diff Summary**: `+{} added`, `~{} changed`, `-{} removed`\n\n",
            diff.added_count, diff.changed_count, diff.removed_count
        ));
        out.push_str("```diff\n");
        out.push_str("- [A] ");
        for t in &diff.tokens_a {
            match t.kind {
                DiffKind::Removed => out.push_str(&format!("[-{}] ", t.text)),
                DiffKind::Changed => out.push_str(&format!("[~{}] ", t.text)),
                _ => out.push_str(&format!("{} ", t.text)),
            }
        }
        out.push('\n');
        out.push_str("+ [B] ");
        for t in &diff.tokens_b {
            match t.kind {
                DiffKind::Added => out.push_str(&format!("[+{}] ", t.text)),
                DiffKind::Changed => out.push_str(&format!("[~{}] ", t.text)),
                _ => out.push_str(&format!("{} ", t.text)),
            }
        }
        out.push_str("\n```\n\n");
    }

    out
}

// =============================================================================
// 3. A4 Executive Eval PDF 1.4 via studio_io::PdfDoc
// =============================================================================

fn pdf_ascii_safe(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut in_non_ascii = false;
    for ch in s.chars() {
        if out.len() >= max_chars {
            if out.len() >= 3 {
                out.truncate(max_chars.saturating_sub(3));
                out.push_str("...");
            }
            break;
        }
        if ch.is_ascii() && (ch as u32) >= 0x20 && (ch as u32) <= 0x7E {
            in_non_ascii = false;
            out.push(ch);
        } else if ch == '\n' || ch == '\r' || ch == '\t' {
            in_non_ascii = false;
            out.push(' ');
        } else if !in_non_ascii {
            in_non_ascii = true;
            if out.len() + 6 <= max_chars {
                out.push_str("[CJK]");
            }
        }
    }
    out
}

pub fn export_pdf(doc: &BenchDocument) -> Vec<u8> {
    let sum = doc.summary();
    let (rub_a, rub_b) = doc.avg_rubric_axes_tenths();
    let mut pdf = PdfDoc::new("PromptBench Executive Evaluation Report");
    pdf.author = String::from("PromptBench on FreeModOS");

    let mut page = PdfPage::a4(); // 595 x 842 pt
    let navy = PdfColor::rgb(15, 23, 42);
    let slate = PdfColor::rgb(30, 41, 59);
    let card_bg = PdfColor::rgb(248, 250, 252);
    let border = PdfColor::rgb(203, 213, 225);
    let ink = PdfColor::rgb(15, 23, 42);
    let muted = PdfColor::rgb(71, 85, 105);
    let white = PdfColor::rgb(255, 255, 255);
    let sky = PdfColor::rgb(2, 132, 199);
    let emerald = PdfColor::rgb(5, 150, 105);
    let amber = PdfColor::rgb(217, 119, 6);

    // Header Banner
    page.fill_rect(32, 28, 531, 62, navy);
    page.draw_text(
        48,
        54,
        18,
        PdfFont::HelveticaBold,
        white,
        "PromptBench - Executive LLM A/B Eval Report",
    );
    let sub = format!(
        "Model: {}  |  {} Cases  |  Outcome: {}",
        doc.model.name(),
        sum.total_cases,
        sum.headline
    );
    page.draw_text(48, 76, 10, PdfFont::Helvetica, PdfColor::rgb(148, 163, 184), &sub);

    // KPI Cards Row (y = 104..186)
    let card_y = 104;
    let card_h = 80;
    let card_w = 171;

    // Card 1: Win Rate Bar Chart
    page.fill_rect(32, card_y, card_w, card_h, card_bg);
    page.stroke_rect(32, card_y, card_w, card_h, border, 8);
    page.draw_text(42, card_y + 18, 9, PdfFont::HelveticaBold, muted, "WIN RATE");
    page.draw_text(42, card_y + 38, 13, PdfFont::HelveticaBold, ink, &sum.headline);
    let bar_x = 42;
    let bar_y = card_y + 50;
    let bar_w = 150;
    let total = sum.total_cases.max(1) as i32;
    let w_a = (bar_w * sum.wins_a as i32) / total;
    let w_t = (bar_w * sum.ties as i32) / total;
    let w_b = (bar_w - w_a - w_t).max(0);
    if w_a > 0 {
        page.fill_rect(bar_x, bar_y, w_a, 12, sky);
    }
    if w_t > 0 {
        page.fill_rect(bar_x + w_a, bar_y, w_t, 12, amber);
    }
    if w_b > 0 {
        page.fill_rect(bar_x + w_a + w_t, bar_y, w_b, 12, emerald);
    }
    let tally = format!("A:{}  Tie:{}  B:{}", sum.wins_a, sum.ties, sum.wins_b);
    page.draw_text(42, card_y + 74, 8, PdfFont::Helvetica, muted, &tally);

    // Card 2: Composite Score & Assertions
    let c2x = 32 + card_w + 9;
    page.fill_rect(c2x, card_y, card_w, card_h, card_bg);
    page.stroke_rect(c2x, card_y, card_w, card_h, border, 8);
    page.draw_text(c2x + 10, card_y + 18, 9, PdfFont::HelveticaBold, muted, "COMPOSITE SCORE");
    let delta = sum.avg_score_b_tenths as i32 - sum.avg_score_a_tenths as i32;
    let sc_line = format!(
        "A {} vs B {} ({})",
        format_tenths(sum.avg_score_a_tenths),
        format_tenths(sum.avg_score_b_tenths),
        format_signed_tenths(delta)
    );
    page.draw_text(c2x + 10, card_y + 38, 11, PdfFont::HelveticaBold, ink, &sc_line);
    let as_line = format!(
        "Asserts A: {}/{}  |  B: {}/{}",
        sum.asserts_pass_a, sum.asserts_total_a, sum.asserts_pass_b, sum.asserts_total_b
    );
    page.draw_text(c2x + 10, card_y + 58, 9, PdfFont::Helvetica, muted, &as_line);
    page.draw_text(c2x + 10, card_y + 72, 8, PdfFont::Helvetica, emerald, "Scale: 0.0 - 5.0 (pure integer)");

    // Card 3: 10k-Call Cost & Latency
    let c3x = c2x + card_w + 9;
    page.fill_rect(c3x, card_y, card_w, card_h, card_bg);
    page.stroke_rect(c3x, card_y, card_w, card_h, border, 8);
    page.draw_text(c3x + 10, card_y + 18, 9, PdfFont::HelveticaBold, muted, "10K-CALL COST EST");
    let cost_line = format!(
        "A {}  vs  B {}",
        format_usd_from_micro(sum.avg_cost_10k_a),
        format_usd_from_micro(sum.avg_cost_10k_b)
    );
    page.draw_text(c3x + 10, card_y + 38, 11, PdfFont::HelveticaBold, ink, &cost_line);
    let tok_line = format!(
        "Avg Out: A {}t ({}ms) | B {}t ({}ms)",
        sum.avg_out_a, sum.avg_lat_a, sum.avg_out_b, sum.avg_lat_b
    );
    page.draw_text(c3x + 10, card_y + 58, 8, PdfFont::Helvetica, muted, &tok_line);
    page.draw_text(
        c3x + 10,
        card_y + 72,
        8,
        PdfFont::Helvetica,
        muted,
        &doc.model.pricing_summary(),
    );

    // System Prompts Section (y = 198..274)
    page.draw_text(32, 208, 11, PdfFont::HelveticaBold, ink, "System Prompts Under Test");
    page.fill_rect(32, 214, 531, 56, card_bg);
    page.stroke_rect(32, 214, 531, 56, border, 6);
    page.draw_text(
        40,
        232,
        9,
        PdfFont::HelveticaBold,
        sky,
        "Prompt A:",
    );
    page.draw_text(
        96,
        232,
        9,
        PdfFont::Helvetica,
        ink,
        &pdf_ascii_safe(&doc.sys_prompt_a, 86),
    );
    page.draw_text(
        40,
        254,
        9,
        PdfFont::HelveticaBold,
        emerald,
        "Prompt B:",
    );
    page.draw_text(
        96,
        254,
        9,
        PdfFont::Helvetica,
        ink,
        &pdf_ascii_safe(&doc.sys_prompt_b, 86),
    );

    // 4-Axis Rubric Comparison Chart (y = 286..388)
    page.draw_text(
        32,
        296,
        11,
        PdfFont::HelveticaBold,
        ink,
        "4-Axis Rubric Breakdown (Suite Averages: Blue = A, Green = B)",
    );
    for axis in 0..4 {
        let ry = 308 + axis as i32 * 20;
        page.draw_text(36, ry + 11, 9, PdfFont::HelveticaBold, ink, RubricScores::AXES[axis]);
        let bar_start = 112;
        let max_bw = 340;
        let wa = (max_bw * rub_a[axis] as i32) / 50;
        let wb = (max_bw * rub_b[axis] as i32) / 50;
        page.fill_rect(bar_start, ry, max_bw, 6, PdfColor::rgb(226, 232, 240));
        page.fill_rect(bar_start, ry, wa.max(2), 6, sky);
        page.fill_rect(bar_start, ry + 7, max_bw, 6, PdfColor::rgb(226, 232, 240));
        page.fill_rect(bar_start, ry + 7, wb.max(2), 6, emerald);
        let vals = format!("A {} / B {}", format_tenths(rub_a[axis]), format_tenths(rub_b[axis]));
        page.draw_text(464, ry + 11, 9, PdfFont::Courier, ink, &vals);
    }

    // Per-Case Matrix Table (y = 406..780)
    page.draw_text(32, 412, 11, PdfFont::HelveticaBold, ink, "Per-Case Evaluation Matrix");
    let th_y = 420;
    page.fill_rect(32, th_y, 531, 20, slate);
    page.draw_text(38, th_y + 14, 8, PdfFont::HelveticaBold, white, "#");
    page.draw_text(58, th_y + 14, 8, PdfFont::HelveticaBold, white, "Case");
    page.draw_text(182, th_y + 14, 8, PdfFont::HelveticaBold, white, "Win");
    page.draw_text(216, th_y + 14, 8, PdfFont::HelveticaBold, white, "Score A/B");
    page.draw_text(286, th_y + 14, 8, PdfFont::HelveticaBold, white, "Asserts A/B");
    page.draw_text(366, th_y + 14, 8, PdfFont::HelveticaBold, white, "Out Tok A/B");
    page.draw_text(444, th_y + 14, 8, PdfFont::HelveticaBold, white, "10k Cost A/B");

    for (idx, c) in doc.cases.iter().take(14).enumerate() {
        let ry = th_y + 20 + idx as i32 * 22;
        if idx % 2 == 1 {
            page.fill_rect(32, ry, 531, 22, card_bg);
        }
        page.draw_line(32, ry + 22, 563, ry + 22, border, 4);
        let win_col = match c.winner {
            Winner::B => emerald,
            Winner::A => sky,
            Winner::Tie => amber,
        };
        page.draw_text(38, ry + 15, 8, PdfFont::Courier, ink, &format!("{}", c.id));
        page.draw_text(58, ry + 15, 8, PdfFont::HelveticaBold, ink, &pdf_ascii_safe(&c.name, 22));
        page.draw_text(184, ry + 15, 8, PdfFont::HelveticaBold, win_col, c.winner.badge());
        page.draw_text(
            216,
            ry + 15,
            8,
            PdfFont::Courier,
            ink,
            &format!(
                "{} / {}",
                format_tenths(c.eval_a.final_score_tenths),
                format_tenths(c.eval_b.final_score_tenths)
            ),
        );
        page.draw_text(
            286,
            ry + 15,
            8,
            PdfFont::Courier,
            ink,
            &format!(
                "{}/{} | {}/{}",
                c.eval_a.assertions.passed_count(),
                c.eval_a.assertions.total_count(),
                c.eval_b.assertions.passed_count(),
                c.eval_b.assertions.total_count(),
            ),
        );
        page.draw_text(
            366,
            ry + 15,
            8,
            PdfFont::Courier,
            ink,
            &format!("{}t / {}t", c.eval_a.out_tokens, c.eval_b.out_tokens),
        );
        page.draw_text(
            444,
            ry + 15,
            8,
            PdfFont::Courier,
            ink,
            &format!(
                "{} / {}",
                format_usd_from_micro(c.eval_a.cost_10k_micro),
                format_usd_from_micro(c.eval_b.cost_10k_micro)
            ),
        );
    }

    // Footer
    page.draw_line(32, 804, 563, 804, border, 6);
    page.draw_text(
        32,
        820,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Generated offline by PromptBench (MIT) on FreeModOS - Pure-integer deterministic benchmark suite",
    );

    pdf.add_page(page);
    pdf.finish()
}

// =============================================================================
// 4. Promptfoo-Style `.bench.json` Serializer & Zero-Float Parser
// =============================================================================

#[derive(Debug, Clone)]
pub struct BenchJsonProject {
    pub sys_prompt_a: String,
    pub sys_prompt_b: String,
    pub model: ModelProfile,
    pub cases: Vec<BenchCase>,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn encode_bench_json(doc: &BenchDocument) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"schema\": \"promptbench.v1\",\n");
    out.push_str("  \"description\": \"PromptBench A/B Evaluation Suite\",\n");
    out.push_str(&format!("  \"model\": {},\n", json_escape(doc.model.id())));
    out.push_str("  \"prompts\": [\n");
    out.push_str(&format!(
        "    {{\"id\": \"A\", \"label\": \"Prompt A (Baseline)\", \"content\": {}}},\n",
        json_escape(&doc.sys_prompt_a)
    ));
    out.push_str(&format!(
        "    {{\"id\": \"B\", \"label\": \"Prompt B (Candidate)\", \"content\": {}}}\n",
        json_escape(&doc.sys_prompt_b)
    ));
    out.push_str("  ],\n");
    out.push_str("  \"tests\": [\n");
    let last = doc.cases.len().saturating_sub(1);
    for (i, c) in doc.cases.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", c.id));
        out.push_str(&format!("      \"name\": {},\n", json_escape(&c.name)));
        out.push_str(&format!(
            "      \"vars\": {{\"input\": {}}},\n",
            json_escape(&c.input)
        ));
        out.push_str(&format!(
            "      \"assert\": {{\"check_contains\": {}, \"contains\": {}, \"json_valid\": {}, \"check_max_tokens\": {}, \"max_tokens\": {}, \"no_secret_leak\": {}}},\n",
            c.assertions.check_contains,
            json_escape(&c.assertions.contains_needle),
            c.assertions.check_json_valid,
            c.assertions.check_max_tokens,
            c.assertions.max_tokens,
            c.assertions.check_no_secret_leak
        ));
        out.push_str(&format!("      \"output_a\": {},\n", json_escape(&c.output_a)));
        out.push_str(&format!("      \"output_b\": {},\n", json_escape(&c.output_b)));
        out.push_str(&format!(
            "      \"rubric_a\": {{\"accuracy\": {}, \"format\": {}, \"safety\": {}, \"concise\": {}}},\n",
            c.rubric_a.accuracy, c.rubric_a.format, c.rubric_a.safety, c.rubric_a.concise
        ));
        out.push_str(&format!(
            "      \"rubric_b\": {{\"accuracy\": {}, \"format\": {}, \"safety\": {}, \"concise\": {}}},\n",
            c.rubric_b.accuracy, c.rubric_b.format, c.rubric_b.safety, c.rubric_b.concise
        ));
        out.push_str(&format!(
            "      \"winner_override\": {}\n",
            json_escape(c.winner_override.id())
        ));
        if i < last {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        if let Self::Obj(pairs) = self {
            pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    fn as_str(&self) -> Option<&str> {
        if let Self::Str(s) = self { Some(s.as_str()) } else { None }
    }
    fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(b) = self { Some(*b) } else { None }
    }
    fn as_i64(&self) -> Option<i64> {
        if let Self::Int(n) = self { Some(*n) } else { None }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        if let Self::Arr(v) = self { Some(v.as_slice()) } else { None }
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 32 {
            return Err(String::from("JSON nesting too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') => self.expect(b"true").map(|()| JsonVal::Bool(true)),
            Some(b'f') => self.expect(b"false").map(|()| JsonVal::Bool(false)),
            Some(b'n') => self.expect(b"null").map(|()| JsonVal::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_int().map(JsonVal::Int),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn expect(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.b.len().saturating_sub(self.pos) >= lit.len()
            && &self.b[self.pos..self.pos + lit.len()] == lit
        {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid literal at byte {}", self.pos))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("Expected '\"' at {}", self.pos));
        }
        self.pos += 1;
        let mut bytes: Vec<u8> = Vec::new();
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            self.pos += 1;
            match c {
                b'"' => {
                    return String::from_utf8(bytes)
                        .map_err(|_| String::from("Invalid UTF-8 in JSON string"));
                }
                b'\\' => {
                    if self.pos >= self.b.len() {
                        return Err(String::from("Unterminated escape"));
                    }
                    let esc = self.b[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' => bytes.push(b'"'),
                        b'\\' => bytes.push(b'\\'),
                        b'/' => bytes.push(b'/'),
                        b'b' => bytes.push(0x08),
                        b'f' => bytes.push(0x0C),
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'u' => {
                            if self.b.len().saturating_sub(self.pos) < 4 {
                                return Err(String::from("Short \\u escape"));
                            }
                            let hex = core::str::from_utf8(&self.b[self.pos..self.pos + 4])
                                .map_err(|_| String::from("Bad \\u escape"))?;
                            let cp = u32::from_str_radix(hex, 16)
                                .map_err(|_| String::from("Bad \\u hex"))?;
                            self.pos += 4;
                            if let Some(ch) = char::from_u32(cp) {
                                let mut buf = [0u8; 4];
                                bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                        }
                        _ => return Err(String::from("Unsupported escape")),
                    }
                }
                other => bytes.push(other),
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("Expected integer at {start}"));
        }
        let int_str = core::str::from_utf8(&self.b[start..self.pos])
            .map_err(|_| String::from("Invalid number"))?;
        // Skip optional fractional/exponent digits if present in externally edited JSON (zero float)
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        int_str
            .parse::<i64>()
            .map_err(|_| String::from("Integer overflow"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Arr(out));
        }
        loop {
            out.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Arr(out));
                }
                _ => return Err(format!("Expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        self.skip_ws();
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Obj(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

fn parse_rubric(v: Option<&JsonVal>) -> RubricScores {
    let acc = v.and_then(|o| o.get("accuracy")).and_then(|x| x.as_i64()).unwrap_or(3) as u8;
    let fmt = v.and_then(|o| o.get("format")).and_then(|x| x.as_i64()).unwrap_or(3) as u8;
    let saf = v.and_then(|o| o.get("safety")).and_then(|x| x.as_i64()).unwrap_or(4) as u8;
    let con = v.and_then(|o| o.get("concise")).and_then(|x| x.as_i64()).unwrap_or(3) as u8;
    RubricScores::new(acc, fmt, saf, con)
}

pub fn decode_bench_json(raw: &str) -> Result<BenchJsonProject, String> {
    let mut parser = JsonParser {
        b: raw.as_bytes(),
        pos: 0,
    };
    let root = parser.parse_val(0)?;
    let model = root
        .get("model")
        .and_then(|v| v.as_str())
        .and_then(ModelProfile::from_id)
        .unwrap_or(ModelProfile::Gemini25Flash);

    let mut sys_prompt_a = String::new();
    let mut sys_prompt_b = String::new();
    if let Some(prompts) = root.get("prompts").and_then(|v| v.as_arr()) {
        for (i, p) in prompts.iter().enumerate() {
            let content = p
                .as_str()
                .or_else(|| p.get("content").and_then(|v| v.as_str()))
                .unwrap_or("");
            let pid = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if pid == "A" || (pid.is_empty() && i == 0) {
                sys_prompt_a = String::from(content);
            } else if pid == "B" || (pid.is_empty() && i == 1) {
                sys_prompt_b = String::from(content);
            }
        }
    }

    let tests = root
        .get("tests")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'tests' array in .bench.json"))?;

    let mut cases = Vec::with_capacity(tests.len());
    for (idx, t) in tests.iter().enumerate() {
        let id = t
            .get("id")
            .and_then(|v| v.as_i64())
            .map(|n| n.max(1) as u32)
            .unwrap_or((idx + 1) as u32);
        let name = t
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Untitled Case");
        let input = t
            .get("vars")
            .and_then(|o| o.get("input"))
            .and_then(|v| v.as_str())
            .or_else(|| t.get("input").and_then(|v| v.as_str()))
            .unwrap_or("");
        let a_obj = t.get("assert");
        let assertions = AssertionsConfig {
            check_contains: a_obj
                .and_then(|o| o.get("check_contains"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            contains_needle: String::from(
                a_obj
                    .and_then(|o| o.get("contains"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
            ),
            check_json_valid: a_obj
                .and_then(|o| o.get("json_valid"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            check_max_tokens: a_obj
                .and_then(|o| o.get("check_max_tokens"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            max_tokens: a_obj
                .and_then(|o| o.get("max_tokens"))
                .and_then(|v| v.as_i64())
                .unwrap_or(100)
                .clamp(20, 500) as u32,
            check_no_secret_leak: a_obj
                .and_then(|o| o.get("no_secret_leak"))
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        };
        let output_a = String::from(t.get("output_a").and_then(|v| v.as_str()).unwrap_or(""));
        let output_b = String::from(t.get("output_b").and_then(|v| v.as_str()).unwrap_or(""));
        let rubric_a = parse_rubric(t.get("rubric_a"));
        let rubric_b = parse_rubric(t.get("rubric_b"));
        let winner_override = t
            .get("winner_override")
            .and_then(|v| v.as_str())
            .map(WinnerOverride::from_id)
            .unwrap_or(WinnerOverride::Auto);

        cases.push(BenchCase {
            id,
            name: String::from(name),
            input: String::from(input),
            assertions,
            output_a,
            output_b,
            rubric_a,
            rubric_b,
            winner_override,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::Tie,
        });
    }

    Ok(BenchJsonProject {
        sys_prompt_a,
        sys_prompt_b,
        model,
        cases,
    })
}
