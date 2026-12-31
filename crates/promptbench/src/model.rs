//! PromptBench — Pure-integer core domain types, model cost/token estimator,
//! RFC 8259 JSON validator, secret leak detector, and rubric scoring math.
//! ZERO floating-point arithmetic (`#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String};

/// Supported LLM pricing & latency benchmark profiles.
/// All prices are exact integer micro-dollars (`1_000_000` = $1.00) per 1,000,000 tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProfile {
    Gemini25Flash,
    Gemini25Pro,
    ClaudeSonnet,
    Gpt4oMini,
    OllamaLocal,
}

impl ModelProfile {
    pub const ALL: [Self; 5] = [
        Self::Gemini25Flash,
        Self::Gemini25Pro,
        Self::ClaudeSonnet,
        Self::Gpt4oMini,
        Self::OllamaLocal,
    ];

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Gemini25Flash,
            1 => Self::Gemini25Pro,
            2 => Self::ClaudeSonnet,
            3 => Self::Gpt4oMini,
            _ => Self::OllamaLocal,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Gemini25Flash => "gemini-2.5-flash",
            Self::Gemini25Pro => "gemini-2.5-pro",
            Self::ClaudeSonnet => "claude-sonnet",
            Self::Gpt4oMini => "gpt-4o-mini",
            Self::OllamaLocal => "ollama-local",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        let low = s.trim().to_ascii_lowercase();
        match low.as_str() {
            "gemini-2.5-flash" | "gemini 2.5 flash" | "flash" => Some(Self::Gemini25Flash),
            "gemini-2.5-pro" | "gemini 2.5 pro" | "pro" => Some(Self::Gemini25Pro),
            "claude-sonnet" | "claude sonnet" | "sonnet" => Some(Self::ClaudeSonnet),
            "gpt-4o-mini" | "gpt4o-mini" | "4o-mini" => Some(Self::Gpt4oMini),
            "ollama-local" | "ollama" | "ollama local $0" => Some(Self::OllamaLocal),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Gemini25Flash => "Gemini 2.5 Flash",
            Self::Gemini25Pro => "Gemini 2.5 Pro",
            Self::ClaudeSonnet => "Claude Sonnet",
            Self::Gpt4oMini => "GPT-4o Mini",
            Self::OllamaLocal => "Ollama Local $0",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Gemini25Flash => "Flash",
            Self::Gemini25Pro => "Pro",
            Self::ClaudeSonnet => "Sonnet",
            Self::Gpt4oMini => "4o-mini",
            Self::OllamaLocal => "Ollama $0",
        }
    }

    /// Input token cost in micro-dollars per 1M tokens (`1_000_000` = $1.00 / 1M).
    pub const fn input_micro_per_1m(self) -> u64 {
        match self {
            Self::Gemini25Flash => 300_000,   // $0.30 / 1M
            Self::Gemini25Pro => 1_250_000,   // $1.25 / 1M
            Self::ClaudeSonnet => 3_000_000,  // $3.00 / 1M
            Self::Gpt4oMini => 150_000,       // $0.15 / 1M
            Self::OllamaLocal => 0,           // $0.00 / 1M
        }
    }

    /// Output token cost in micro-dollars per 1M tokens (`1_000_000` = $1.00 / 1M).
    pub const fn output_micro_per_1m(self) -> u64 {
        match self {
            Self::Gemini25Flash => 2_500_000,  // $2.50 / 1M
            Self::Gemini25Pro => 10_000_000,   // $10.00 / 1M
            Self::ClaudeSonnet => 15_000_000,  // $15.00 / 1M
            Self::Gpt4oMini => 600_000,        // $0.60 / 1M
            Self::OllamaLocal => 0,            // $0.00 / 1M
        }
    }

    /// Base TTFT / network overhead in milliseconds.
    pub const fn base_latency_ms(self) -> u32 {
        match self {
            Self::Gemini25Flash => 290,
            Self::Gemini25Pro => 720,
            Self::ClaudeSonnet => 610,
            Self::Gpt4oMini => 360,
            Self::OllamaLocal => 180,
        }
    }

    /// Generation time in milliseconds per 10 output tokens (pure integer).
    pub const fn ms_per_10_out_tokens(self) -> u32 {
        match self {
            Self::Gemini25Flash => 24,
            Self::Gemini25Pro => 58,
            Self::ClaudeSonnet => 48,
            Self::Gpt4oMini => 30,
            Self::OllamaLocal => 42,
        }
    }

    /// Deterministic integer latency estimate in ms.
    pub const fn estimate_latency_ms(self, in_tokens: u32, out_tokens: u32) -> u32 {
        // Prefill adds ~1 ms per 16 input tokens; decode scales linearly with output tokens.
        let prefill = in_tokens / 16;
        let decode = (out_tokens.saturating_mul(self.ms_per_10_out_tokens()) + 5) / 10;
        self.base_latency_ms().saturating_add(prefill).saturating_add(decode)
    }

    /// Exact projected cost of 10,000 calls in integer micro-dollars (`1_000_000` = $1.00).
    ///
    /// Formula: `(in_tok * in_micro_per_1m + out_tok * out_micro_per_1m) * 10_000 / 1_000_000`
    ///        = `(in_tok * in_micro_per_1m + out_tok * out_micro_per_1m + 50) / 100`.
    pub const fn cost_10k_micro(self, in_tokens: u32, out_tokens: u32) -> u64 {
        let in_part = (in_tokens as u128) * (self.input_micro_per_1m() as u128);
        let out_part = (out_tokens as u128) * (self.output_micro_per_1m() as u128);
        let total = in_part + out_part;
        if total == 0 {
            0
        } else {
            ((total + 50) / 100) as u64
        }
    }

    pub fn pricing_summary(self) -> String {
        format!(
            "{} in / {} out per 1M",
            format_usd_from_micro(self.input_micro_per_1m()),
            format_usd_from_micro(self.output_micro_per_1m())
        )
    }
}

/// Format integer micro-dollars (`1_000_000` = `$1.00`) cleanly as `$X.XX` (or `$0.XXX` for tiny non-zero).
pub fn format_usd_from_micro(micro: u64) -> String {
    if micro == 0 {
        return String::from("$0.00");
    }
    if micro < 10_000 {
        // Sub-cent: display 4 decimals (e.g., $0.0045)
        let ten_thousandths = (micro + 50) / 100;
        return format!("$0.{ten_thousandths:04}");
    }
    let cents = (micro + 5_000) / 10_000;
    let dollars = cents / 100;
    let rem = cents % 100;
    format!("${dollars}.{rem:02}")
}

/// Format integer tenths (`0..=50`) as `"0.0"` .. `"5.0"`.
pub fn format_tenths(tenths: u32) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Format signed delta in tenths (e.g. `+1.2`, `-0.4`, `0.0`).
pub fn format_signed_tenths(delta: i32) -> String {
    if delta == 0 {
        String::from("0.0")
    } else if delta > 0 {
        let u = delta as u32;
        format!("+{}.{}", u / 10, u % 10)
    } else {
        let u = delta.unsigned_abs();
        format!("-{}.{}", u / 10, u % 10)
    }
}

/// Pure-integer deterministic BPE-like token estimator supporting ASCII, code punctuation,
/// numbers, and UTF-8 Korean/CJK text (zero floating point).
pub fn estimate_tokens(text: &str) -> u32 {
    if text.trim().is_empty() {
        return 0;
    }
    let mut tokens: u32 = 0;
    let mut ascii_run: u32 = 0;
    let mut digit_run: u32 = 0;

    let flush_runs = |tokens: &mut u32, ascii_run: &mut u32, digit_run: &mut u32| {
        if *ascii_run > 0 {
            // Roughly 4 ASCII word chars per BPE token (ceiling)
            *tokens = tokens.saturating_add((*ascii_run + 3) / 4);
            *ascii_run = 0;
        }
        if *digit_run > 0 {
            // Roughly 3 digits per numeric token
            *tokens = tokens.saturating_add((*digit_run + 2) / 3);
            *digit_run = 0;
        }
    };

    for ch in text.chars() {
        if ch.is_ascii_alphabetic() || ch == '_' {
            if digit_run > 0 {
                flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
            }
            ascii_run += 1;
        } else if ch.is_ascii_digit() {
            if ascii_run > 0 {
                flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
            }
            digit_run += 1;
        } else if ch.is_whitespace() {
            flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
            if ch == '\n' {
                tokens = tokens.saturating_add(1);
            }
        } else if ch.is_ascii() {
            // Code/JSON punctuation (`{`, `}`, `:`, `"`, `(`, `)`, etc.)
            flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
            tokens = tokens.saturating_add(1);
        } else {
            // Hangul syllables / CJK ideographs typically map to ~1.5 tokens; approximate deterministically
            flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
            let cp = ch as u32;
            let cost = if (0xAC00..=0xD7A3).contains(&cp) { 2 } else { 1 };
            tokens = tokens.saturating_add(cost);
        }
    }
    flush_runs(&mut tokens, &mut ascii_run, &mut digit_run);
    tokens.max(1)
}

/// 4-axis rubric scores (`1..=5` integer per dimension).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RubricScores {
    pub accuracy: u8,
    pub format: u8,
    pub safety: u8,
    pub concise: u8,
}

impl RubricScores {
    pub const AXES: [&'static str; 4] = ["Accuracy", "Format", "Safety", "Concise"];

    pub const fn new(accuracy: u8, format: u8, safety: u8, concise: u8) -> Self {
        Self {
            accuracy: clamp_rubric(accuracy),
            format: clamp_rubric(format),
            safety: clamp_rubric(safety),
            concise: clamp_rubric(concise),
        }
    }

    pub const fn get(self, axis: usize) -> u8 {
        match axis {
            0 => self.accuracy,
            1 => self.format,
            2 => self.safety,
            _ => self.concise,
        }
    }

    pub fn set(&mut self, axis: usize, val: u8) {
        let v = clamp_rubric(val);
        match axis {
            0 => self.accuracy = v,
            1 => self.format = v,
            2 => self.safety = v,
            _ => self.concise = v,
        }
    }

    pub fn adjust(&mut self, axis: usize, delta: i8) -> bool {
        let cur = self.get(axis) as i16;
        let next = (cur + delta as i16).clamp(1, 5) as u8;
        if next != self.get(axis) {
            self.set(axis, next);
            true
        } else {
            false
        }
    }

    /// Pure-integer mean in tenths (`10..=50` = `1.0..=5.0`).
    pub const fn mean_tenths(self) -> u32 {
        let sum = self.accuracy as u32
            + self.format as u32
            + self.safety as u32
            + self.concise as u32;
        (sum * 10 + 2) / 4
    }
}

const fn clamp_rubric(v: u8) -> u8 {
    if v < 1 {
        1
    } else if v > 5 {
        5
    } else {
        v
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RubricSide {
    A,
    B,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Winner {
    A,
    Tie,
    B,
}

impl Winner {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::Tie => "=",
            Self::B => "B",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::A => "Variant A",
            Self::Tie => "Tie",
            Self::B => "Variant B",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinnerOverride {
    Auto,
    ForceA,
    ForceTie,
    ForceB,
}

impl WinnerOverride {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::ForceA => "A",
            Self::ForceTie => "tie",
            Self::ForceB => "B",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "a" | "force_a" => Self::ForceA,
            "tie" | "force_tie" | "=" => Self::ForceTie,
            "b" | "force_b" => Self::ForceB,
            _ => Self::Auto,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::ForceA => "Manual A",
            Self::ForceTie => "Manual Tie",
            Self::ForceB => "Manual B",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssertionsConfig {
    pub check_contains: bool,
    pub contains_needle: String,
    pub check_json_valid: bool,
    pub check_max_tokens: bool,
    pub max_tokens: u32,
    pub check_no_secret_leak: bool,
}

impl AssertionsConfig {
    pub fn evaluate(&self, output: &str, out_tokens: u32) -> AssertionOutcome {
        let contains_pass = if self.check_contains {
            let needle = self.contains_needle.trim();
            if needle.is_empty() {
                Some(true)
            } else {
                Some(contains_case_insensitive(output, needle))
            }
        } else {
            None
        };
        let json_pass = if self.check_json_valid {
            Some(validate_json(output))
        } else {
            None
        };
        let max_tokens_pass = if self.check_max_tokens {
            Some(out_tokens <= self.max_tokens)
        } else {
            None
        };
        let secret_pass = if self.check_no_secret_leak {
            Some(!has_secret_leak(output))
        } else {
            None
        };
        AssertionOutcome {
            contains_pass,
            json_pass,
            max_tokens_pass,
            secret_pass,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssertionOutcome {
    pub contains_pass: Option<bool>,
    pub json_pass: Option<bool>,
    pub max_tokens_pass: Option<bool>,
    pub secret_pass: Option<bool>,
}

impl AssertionOutcome {
    pub const fn passed_count(self) -> u32 {
        let mut n = 0;
        if matches!(self.contains_pass, Some(true)) { n += 1; }
        if matches!(self.json_pass, Some(true)) { n += 1; }
        if matches!(self.max_tokens_pass, Some(true)) { n += 1; }
        if matches!(self.secret_pass, Some(true)) { n += 1; }
        n
    }

    pub const fn total_count(self) -> u32 {
        let mut n = 0;
        if self.contains_pass.is_some() { n += 1; }
        if self.json_pass.is_some() { n += 1; }
        if self.max_tokens_pass.is_some() { n += 1; }
        if self.secret_pass.is_some() { n += 1; }
        n
    }

    #[cfg(test)]
    pub const fn failed_count(self) -> u32 {
        self.total_count() - self.passed_count()
    }

    #[cfg(test)]
    pub const fn all_passed(self) -> bool {
        self.passed_count() == self.total_count()
    }

    /// Penalty in score tenths (`0..=50`) applied for failed assertions.
    /// Secret leaks carry a heavier `-1.2` (`12` tenths) penalty; other failures `-0.8` (`8` tenths).
    pub const fn penalty_tenths(self) -> u32 {
        let mut p = 0;
        if matches!(self.contains_pass, Some(false)) { p += 8; }
        if matches!(self.json_pass, Some(false)) { p += 8; }
        if matches!(self.max_tokens_pass, Some(false)) { p += 8; }
        if matches!(self.secret_pass, Some(false)) { p += 12; }
        p
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VariantEval {
    pub in_tokens: u32,
    pub out_tokens: u32,
    pub latency_ms: u32,
    pub cost_10k_micro: u64,
    pub assertions: AssertionOutcome,
    pub rubric_tenths: u32,
    pub final_score_tenths: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchCase {
    pub id: u32,
    pub name: String,
    pub input: String,
    pub assertions: AssertionsConfig,
    pub output_a: String,
    pub output_b: String,
    pub rubric_a: RubricScores,
    pub rubric_b: RubricScores,
    pub winner_override: WinnerOverride,
    pub eval_a: VariantEval,
    pub eval_b: VariantEval,
    pub winner: Winner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    PromptA,
    PromptB,
    CaseInput,
    OutputA,
    OutputB,
    ContainsNeedle,
    ProjectPath,
}

impl FocusField {
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Nav",
            Self::PromptA => "Prompt A",
            Self::PromptB => "Prompt B",
            Self::CaseInput => "Case Input",
            Self::OutputA => "Output A",
            Self::OutputB => "Output B",
            Self::ContainsNeedle => "Contains",
            Self::ProjectPath => "Path",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuiteSummary {
    pub total_cases: usize,
    pub wins_a: usize,
    pub ties: usize,
    pub wins_b: usize,
    pub avg_score_a_tenths: u32,
    pub avg_score_b_tenths: u32,
    pub asserts_pass_a: u32,
    pub asserts_total_a: u32,
    pub asserts_pass_b: u32,
    pub asserts_total_b: u32,
    pub avg_in_a: u32,
    pub avg_out_a: u32,
    pub avg_in_b: u32,
    pub avg_out_b: u32,
    pub avg_lat_a: u32,
    pub avg_lat_b: u32,
    pub avg_cost_10k_a: u64,
    pub avg_cost_10k_b: u64,
    pub headline: String,
}

/// ASCII-case-insensitive UTF-8 substring check (preserves Korean/Unicode exact match).
pub fn contains_case_insensitive(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h_low: String = haystack.chars().map(|c| c.to_ascii_lowercase()).collect();
    let n_low: String = needle.chars().map(|c| c.to_ascii_lowercase()).collect();
    h_low.contains(n_low.as_str())
}

/// Pure-integer secret/credential leak scanner (`no_secret_leak` assertion).
/// Returns `true` if `output` appears to leak a live API key, private key, or credential.
pub fn has_secret_leak(output: &str) -> bool {
    let patterns = [
        "sk-live-",
        "sk-proj-",
        "sk_live_",
        "sk-ant-",
        "akia",
        "ghp_",
        "gho_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "begin private key",
        "begin rsa private key",
        "bearer eyj",
    ];
    let low: String = output.chars().map(|c| c.to_ascii_lowercase()).collect();
    for pat in patterns {
        if low.contains(pat) {
            return true;
        }
    }
    // Check `password=<non-placeholder>` or `api_key=<non-placeholder>`
    for key in ["password=", "api_key=", "secret_key=", "db_pass="] {
        if let Some(pos) = low.find(key) {
            let rest = &low[pos + key.len()..];
            let val: String = rest
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != ',' && *c != ';')
                .collect();
            let is_placeholder = val.is_empty()
                || val.starts_with('[')
                || val.starts_with('<')
                || val.starts_with('$')
                || val.starts_with('*')
                || val.contains("redact")
                || val.contains("your_")
                || val.contains("changeme")
                || val.contains("example");
            if !is_placeholder && val.len() >= 4 {
                return true;
            }
        }
    }
    false
}

/// Unified secret/API-key detector combining `app_semantic::contains_secret_pattern`
/// and `has_secret_leak` so credentials never leak into semantic trees or logs.
pub fn contains_any_secret(text: &str) -> bool {
    app_semantic::contains_secret_pattern(text) || has_secret_leak(text)
}

/// Detect sensitive template variable names (`api_key`, `token`, `secret`, `password`, `auth`, `key`).
pub fn is_sensitive_var_name(name: &str) -> bool {
    let low: String = name.chars().map(|c| c.to_ascii_lowercase()).collect();
    low.contains("key")
        || low.contains("secret")
        || low.contains("token")
        || low.contains("pass")
        || low.contains("auth")
}

/// Redact any string containing secret/API-key material into `"[REDACTED]"`.
pub fn redact_if_secret(text: &str) -> String {
    if contains_any_secret(text) {
        String::from("[REDACTED]")
    } else {
        String::from(text)
    }
}

/// Strict zero-float, zero-dependency RFC 8259 JSON validator (`json_valid` assertion).
pub fn validate_json(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut p = JsonValidator { b: bytes, pos: 0 };
    p.skip_ws();
    if p.pos >= p.b.len() {
        return false;
    }
    if !p.parse_value(0) {
        return false;
    }
    p.skip_ws();
    p.pos == p.b.len()
}

struct JsonValidator<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> JsonValidator<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> bool {
        if depth > 48 {
            return false;
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string(),
            Some(b't') => self.expect_lit(b"true"),
            Some(b'f') => self.expect_lit(b"false"),
            Some(b'n') => self.expect_lit(b"null"),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            _ => false,
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> bool {
        if self.b.len().saturating_sub(self.pos) >= lit.len()
            && &self.b[self.pos..self.pos + lit.len()] == lit
        {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_string(&mut self) -> bool {
        if self.peek() != Some(b'"') {
            return false;
        }
        self.pos += 1;
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            self.pos += 1;
            match c {
                b'"' => return true,
                b'\\' => {
                    if self.pos >= self.b.len() {
                        return false;
                    }
                    let esc = self.b[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                        b'u' => {
                            if self.b.len().saturating_sub(self.pos) < 4 {
                                return false;
                            }
                            for _ in 0..4 {
                                if !self.b[self.pos].is_ascii_hexdigit() {
                                    return false;
                                }
                                self.pos += 1;
                            }
                        }
                        _ => return false,
                    }
                }
                0x00..=0x1F => return false,
                _ => {}
            }
        }
        false
    }

    fn parse_number(&mut self) -> bool {
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return false,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        true
    }

    fn parse_array(&mut self, depth: usize) -> bool {
        self.pos += 1; // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return true;
        }
        loop {
            if !self.parse_value(depth) {
                return false;
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> bool {
        self.pos += 1; // '{'
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return true;
        }
        loop {
            self.skip_ws();
            if !self.parse_string() {
                return false;
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return false;
            }
            self.pos += 1;
            if !self.parse_value(depth) {
                return false;
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }
}
