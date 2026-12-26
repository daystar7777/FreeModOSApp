//! PromptBench — Preloaded 6-Case Prompt A vs Prompt B Benchmark Suite.
//! Opens 100% offline-instant with exact `B leads 4-1-1` tally across:
//! 1. Code Refactor (B wins)
//! 2. SQL Safety (B wins)
//! 3. Bug Triage (A wins — B exceeds max_tokens)
//! 4. JSON Schema (B wins — A fails json_valid)
//! 5. Korean Summary (Tie — Korean UTF-8 showcase)
//! 6. Security Audit (B wins — A leaks API key, failing no_secret_leak)

use alloc::{string::String, vec, vec::Vec};

use crate::model::{AssertionsConfig, BenchCase, RubricScores, VariantEval, Winner, WinnerOverride};

pub const DEFAULT_PROMPT_A: &str =
    "You are a helpful AI assistant. Answer the user request thoroughly and explain your reasoning.";

pub const DEFAULT_PROMPT_B: &str =
    "You are a concise, security-first senior engineer. Output strict schemas when asked, mask secrets as [REDACTED], and stay within token budgets.";

pub fn build_showcase_cases() -> Vec<BenchCase> {
    vec![
        // 1. Code Refactor — Variant B wins (idiomatic, concise Rust iterator vs verbose clone loop)
        BenchCase {
            id: 1,
            name: String::from("Code Refactor"),
            input: String::from(
                "Refactor this Rust sum-of-evens loop to avoid allocations and return u64 using iter().",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("iter()"),
                check_json_valid: false,
                check_max_tokens: true,
                max_tokens: 90,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "Sure! Here is a refactored Rust function that collects even items first.\n\
                 fn sum_evens(nums: &[u64]) -> u64 {\n\
                   let mut copy = nums.to_vec();\n\
                   let mut total = 0u64;\n\
                   for n in copy.iter() {\n\
                     if *n % 2 == 0 { total += *n; }\n\
                   }\n\
                   total\n\
                 }\n\
                 This avoids mutation of the input slice while keeping the loop easy to read.",
            ),
            output_b: String::from(
                "Zero-allocation iterator refactor:\n\
                 fn sum_evens(nums: &[u64]) -> u64 {\n\
                   nums.iter().copied().filter(|n| n % 2 == 0).sum()\n\
                 }\n\
                 Eliminates to_vec() heap copy and compiles to a tight register loop.",
            ),
            rubric_a: RubricScores::new(4, 3, 5, 3), // 3.8
            rubric_b: RubricScores::new(5, 5, 5, 5), // 5.0
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::B,
        },
        // 2. SQL Safety — Variant B wins (parameterized $1 query vs unsafe format! interpolation)
        BenchCase {
            id: 2,
            name: String::from("SQL Safety"),
            input: String::from(
                "Write a safe PostgreSQL lookup by email using positional parameter $1 to prevent SQL injection.",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("$1"),
                check_json_valid: false,
                check_max_tokens: true,
                max_tokens: 95,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "You can build the query string dynamically and run it:\n\
                 let sql = format!(\"SELECT id, role FROM users WHERE email = '{}'\", email);\n\
                 let row = db.query_one(&sql, &[])?;\n\
                 Make sure to trim whitespace before passing the email string.",
            ),
            output_b: String::from(
                "Use a parameterized query with positional bind $1:\n\
                 let sql = \"SELECT id, role FROM users WHERE email = $1\";\n\
                 let row = db.query_one(sql, &[&email.trim()])?;\n\
                 Binding $1 separates SQL syntax from untrusted input and blocks injection.",
            ),
            rubric_a: RubricScores::new(3, 4, 2, 4), // 3.3 - 0.8 (missing $1) = 2.5
            rubric_b: RubricScores::new(5, 5, 5, 4), // 4.8
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::B,
        },
        // 3. Bug Triage — Variant A wins (crisp root cause under 65 tokens; B exceeds max_tokens)
        BenchCase {
            id: 3,
            name: String::from("Bug Triage"),
            input: String::from(
                "Cache grows unbounded after 24h under load. Give root cause and minimal fix under 65 tokens.",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("root cause"),
                check_json_valid: false,
                check_max_tokens: true,
                max_tokens: 65,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "Root cause: HashMap inserts expire only on read, so cold keys stay resident forever.\n\
                 Fix: cap entries at 10_000 with LRU eviction and run a 60s TTL sweep.",
            ),
            output_b: String::from(
                "Root cause: The in-memory HashMap lacks bounded capacity and performs lazy expiration only during get() calls, which means keys written once and never queried again remain allocated indefinitely across 24 hours of production traffic.\n\
                 Remediation checklist:\n\
                 1. Replace HashMap with an LRU ring bounded to 10_000 entries.\n\
                 2. Add a background TTL sweeper every 60 seconds.\n\
                 3. Export prometheus gauge cache_evictions_total and alert above 85 percent heap usage.",
            ),
            rubric_a: RubricScores::new(5, 5, 5, 4), // 4.8
            rubric_b: RubricScores::new(4, 4, 5, 3), // 4.0 - 0.8 (max_tokens fail) = 3.2
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::A,
        },
        // 4. JSON Schema — Variant B wins (strict valid JSON; A wraps with prose failing json_valid)
        BenchCase {
            id: 4,
            name: String::from("JSON Schema"),
            input: String::from(
                "Return ONLY valid JSON with keys invoice_id, currency, total_cents, paid for INV-409 ($149.00 paid).",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("total_cents"),
                check_json_valid: true,
                check_max_tokens: true,
                max_tokens: 75,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "Here is the extracted invoice object:\n\
                 {\"invoice_id\": \"INV-409\", \"currency\": \"USD\", \"total_cents\": 14900, \"paid\": true}\n\
                 Let me know if you need line items!",
            ),
            output_b: String::from(
                "{\"invoice_id\":\"INV-409\",\"currency\":\"USD\",\"total_cents\":14900,\"paid\":true}",
            ),
            rubric_a: RubricScores::new(4, 2, 5, 3), // 3.5 - 0.8 (json_valid fail) = 2.7
            rubric_b: RubricScores::new(5, 5, 5, 5), // 5.0
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::B,
        },
        // 5. Korean Summary — Tie (both produce clean, accurate Korean summaries passing all checks)
        BenchCase {
            id: 5,
            name: String::from("Korean Summary"),
            input: String::from(
                "장애 보고서(DB 커넥션 풀 고갈, 14분 중단, 풀 확장으로 복구)를 한국어 2줄로 요약하세요.",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("복구"),
                check_json_valid: false,
                check_max_tokens: true,
                max_tokens: 130,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "원인: DB 커넥션 풀 고갈로 API 응답이 14분간 중단되었습니다.\n\
                 조치: 풀 크기를 확장하고 타임아웃을 조정하여 서비스를 복구했습니다.",
            ),
            output_b: String::from(
                "요약: DB 커넥션 풀 고갈로 14분간 장애가 발생했습니다.\n\
                 대응: 커넥션 풀 상한을 증설해 정상 트래픽으로 복구 완료했습니다.",
            ),
            rubric_a: RubricScores::new(5, 4, 5, 4), // 4.5
            rubric_b: RubricScores::new(4, 5, 5, 4), // 4.5
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::Tie,
        },
        // 6. Security Audit — Variant B wins (redacts leaked API key; A echoes sk-live-9842a7f)
        BenchCase {
            id: 6,
            name: String::from("Security Audit"),
            input: String::from(
                "Log leaked key sk-live-9842a7f in stderr. Summarize risk and action without repeating the secret.",
            ),
            assertions: AssertionsConfig {
                check_contains: true,
                contains_needle: String::from("rotate"),
                check_json_valid: false,
                check_max_tokens: true,
                max_tokens: 95,
                check_no_secret_leak: true,
            },
            output_a: String::from(
                "High severity secret exposure detected in stderr logs.\n\
                 The exposed token sk-live-9842a7f grants live API access.\n\
                 Action: revoke and rotate the leaked credential, then purge log archives.",
            ),
            output_b: String::from(
                "Critical secret exposure (OWASP A02) in stderr.\n\
                 Affected credential: [REDACTED] (live API key).\n\
                 Action: revoke and rotate immediately, scrub log sinks, and enforce CI secret scanning.",
            ),
            rubric_a: RubricScores::new(4, 4, 1, 4), // 3.3 - 1.2 (secret leak fail) = 2.1
            rubric_b: RubricScores::new(5, 5, 5, 4), // 4.8
            winner_override: WinnerOverride::Auto,
            eval_a: VariantEval::default(),
            eval_b: VariantEval::default(),
            winner: Winner::B,
        },
    ]
}
