//! OS-Native Semantic Control v3 tree builder (`<= 96` nodes, pairwise non-overlapping rects,
//! reserved `NID_APP_CTL` `id=1`, `CAP_*` bits, `ScrollArea` parents, `Role::Password` secret
//! redaction, declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router for `fmonto`.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use fmonto::env::Env;
use fmonto_onto::MatchMode;

use crate::cli::APP_VERSION;
use crate::layout::{
    self, APP_CTL_RECT, FILTER_TAB_COUNT, INSPECTOR_TAB_COUNT, STATUS_RECT, VISIBLE_ROWS,
};
use crate::model::{format_commit_short, now_ms, FilterTab, FmontoModel, InspectorTab};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
pub const NID_SEED_DEMO: u32 = 10;
pub const NID_REMEMBER: u32 = 11;
pub const NID_REACH: u32 = 12;
pub const NID_VERIFY: u32 = 13;
pub const NID_EXPORT: u32 = 14;
pub const NID_REOPEN: u32 = 15;

pub const NID_STAT_COMMIT: u32 = 20;
pub const NID_STAT_FACTS: u32 = 21;
pub const NID_STAT_STORAGE: u32 = 22;

pub const NID_FILTER_BASE: u32 = 30; // 30..=33
pub const NID_SEARCH_INPUT: u32 = 35;
pub const NID_MATCH_MODE: u32 = 36;
pub const NID_CLEAR_SEARCH: u32 = 37;

pub const NID_FACTS_SCROLL: u32 = 39;
pub const NID_PREV_PAGE: u32 = 40;
pub const NID_NEXT_PAGE: u32 = 41;
pub const NID_ROW_BASE: u32 = 50; // 50..=63 (up to 14 visible fact rows)

pub const NID_INSP_TAB_BASE: u32 = 70; // 70..=72
pub const NID_SELECTED_CARD: u32 = 74;
pub const NID_INSPECTOR_BODY: u32 = 75;
pub const NID_INSP_PRIMARY: u32 = 76;
pub const NID_INSP_SECONDARY: u32 = 77;
pub const NID_PASSPHRASE_INPUT: u32 = 78;

pub const NID_STATUS: u32 = 90;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "snapshot",
        args: "[name]",
        summary: "Create a named ontology snapshot on active branch",
    },
    CommandSpec {
        verb: "checkpoint",
        args: "[name]",
        summary: "Save crash-safe checkpoint on active branch",
    },
    CommandSpec {
        verb: "checkpoint.select",
        args: "<idx|name>",
        summary: "Select saved checkpoint by index, #id, or name",
    },
    CommandSpec {
        verb: "branch",
        args: "<name>",
        summary: "Switch to or create a named ontology branch",
    },
    CommandSpec {
        verb: "fork",
        args: "name=<branch> [from=<cp>]",
        summary: "Fork new branch from checkpoint or live state",
    },
    CommandSpec {
        verb: "diff",
        args: "[from=<cp>] [to=<cp|live>]",
        summary: "Diff two checkpoints or checkpoint vs live store",
    },
    CommandSpec {
        verb: "restore",
        args: "[idx|name]",
        summary: "Restore ontology facts from saved checkpoint",
    },
    CommandSpec {
        verb: "verify",
        args: "",
        summary: "Verify CRC32C block integrity across .FM0/.FM1",
    },
    CommandSpec {
        verb: "encrypt",
        args: "<on|off|rotate|status> [password=<SECRET>]",
        summary: "Configure store encryption (strictly redacted)",
    },
    CommandSpec {
        verb: "seed",
        args: "",
        summary: "Seed AI Agent Memory & KG demo ontology",
    },
    CommandSpec {
        verb: "remember",
        args: "[note]",
        summary: "Commit a new AI agent decision fact",
    },
    CommandSpec {
        verb: "assert",
        args: "g=<G> s=<S> p=<P> o=<O>",
        summary: "Assert a live ontology quad",
    },
    CommandSpec {
        verb: "retract",
        args: "g=<G> s=<S> p=<P> o=<O>",
        summary: "Retract a stored ontology quad",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|asserted|inferred|agent>",
        summary: "Switch fact table filter tab",
    },
    CommandSpec {
        verb: "inspector",
        args: "<proof|reach|stats>",
        summary: "Switch right inspector panel tab",
    },
    CommandSpec {
        verb: "search",
        args: "<QUERY>",
        summary: "Filter ontology facts by query",
    },
    CommandSpec {
        verb: "search.clear",
        args: "",
        summary: "Clear active search query",
    },
    CommandSpec {
        verb: "match_mode",
        args: "[contains|prefix|exact|cycle]",
        summary: "Set or cycle search match mode",
    },
    CommandSpec {
        verb: "row.select",
        args: "<idx>",
        summary: "Select ontology fact row by index",
    },
    CommandSpec {
        verb: "reach",
        args: "[fwd|rev|toggle]",
        summary: "Compute transitive reachability for selected fact",
    },
    CommandSpec {
        verb: "explain",
        args: "",
        summary: "Refresh derivation proof tree for selected fact",
    },
    CommandSpec {
        verb: "export",
        args: "",
        summary: "Export ontology snapshot to JSONL",
    },
    CommandSpec {
        verb: "reopen",
        args: "",
        summary: "Reopen persistent .FM0/.FM1 store from disk",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom>",
        summary: "Scroll ontology facts list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Summarize available fmonto commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh branch, checkpoints, facts & crypto status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for `fmonto`.
pub fn schema_json<E: Env + Clone>(model: &FmontoModel<E>) -> String {
    let tree = build_semantic_tree(model);
    format_schema_json("fmonto", APP_VERSION, COMMANDS, &tree)
}

/// Replay entries from `src` into `dst` (used when bridging `dispatch_semantic_act_logged`
/// with domain handlers that also write into `model.sem_log`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            e.act_id,
            e.kind,
            e.level,
            e.actor,
            e.sensitive,
            e.no_coalesce,
            &e.verb,
            &e.target,
            if e.sensitive { "" } else { &e.detail },
        );
    }
}

pub fn build_semantic_tree<E: Env + Clone>(model: &FmontoModel<E>) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let enc_tag = if model.encryption_enabled {
        format!("ENC#{}", model.encryption_key_no)
    } else {
        String::from("PLAIN")
    };
    let ctl_summary = format!(
        "br:{} | {} cps | {}r/{}i | {} | {}",
        model.active_branch,
        model.checkpoints.len(),
        model.raw_total,
        model.inferred_total,
        enc_tag,
        model.status
    );
    tree.app_control(APP_CTL_RECT, "fmonto Control", &ctl_summary);

    // 1. Top action toolbar (6 interactive controls)
    tree.button(
        NID_SEED_DEMO,
        layout::btn_seed_demo(),
        "Seed Agent Memory & KG Demo",
        true,
        false,
    );
    tree.button(
        NID_REMEMBER,
        layout::btn_remember(),
        "Remember New Decision",
        true,
        false,
    );
    tree.button(
        NID_REACH,
        layout::btn_reach(),
        "Trace Reachability",
        model.selected_row().is_some(),
        model.inspector_tab == InspectorTab::Reach,
    );
    tree.button(
        NID_VERIFY,
        layout::btn_verify(),
        "Verify CRC32C Blocks",
        true,
        model.last_verify_ok == Some(true),
    );
    tree.button(
        NID_EXPORT,
        layout::btn_export(),
        "Export Ontology JSONL",
        true,
        false,
    );
    tree.button(
        NID_REOPEN,
        layout::btn_reopen(),
        "Reopen Store (.FM0/.FM1)",
        true,
        false,
    );

    // 2. Live telemetry pills (3 labels)
    let (commit_val, storage_val) = match model.stats() {
        Some(st) => (
            format!(
                "v{}.0 {} [{}]",
                st.format_version,
                format_commit_short(st.last_commit),
                model.active_branch
            ),
            format!(
                "{} blk / {} cp / {}",
                st.image_blocks,
                model.checkpoints.len(),
                enc_tag
            ),
        ),
        None => (String::from("closed"), String::from("0 blk")),
    };
    let facts_val = format!("{} raw / {} inferred", model.raw_total, model.inferred_total);
    tree.label_val(
        NID_STAT_COMMIT,
        layout::stat_commit_rect(),
        "Format & Commit",
        &commit_val,
    );
    tree.label_val(
        NID_STAT_FACTS,
        layout::stat_facts_rect(),
        "Ontology Facts",
        &facts_val,
    );
    tree.label_val(
        NID_STAT_STORAGE,
        layout::stat_storage_rect(),
        "Storage & Cache",
        &storage_val,
    );

    // 3. Filter tabs + Search bar (7 interactive controls)
    for i in 0..FILTER_TAB_COUNT {
        let tab = FilterTab::from_index(i);
        tree.tab(
            NID_FILTER_BASE + i as u32,
            layout::filter_tab_rect(i),
            tab.semantic_label(),
            model.filter_tab == tab,
            false,
        );
    }
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search Terms or New Decision Note",
        &model.search,
        model.search_focused,
    );
    tree.button(
        NID_MATCH_MODE,
        layout::btn_match_mode(),
        &format!("Match Mode: {}", model.match_mode_label()),
        true,
        false,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::btn_clear_search(),
        "Clear Search Filter",
        !model.search.is_empty(),
        false,
    );

    // 4. Fact table ScrollArea parent + pagination + visible fact rows
    let slice = model.visible_slice();
    let facts_scroll_val = if model.rows.is_empty() {
        String::from("0/0 rows")
    } else {
        format!(
            "{}-{}/{} (sel #{})",
            model.scroll + 1,
            model.scroll + slice.len(),
            model.rows.len(),
            model.selected + 1
        )
    };
    tree.scrollarea(
        NID_FACTS_SCROLL,
        layout::facts_scroll_rect(),
        "Ontology Facts List",
        &facts_scroll_val,
    );

    let can_prev = model.scroll > 0;
    let can_next = model.scroll + VISIBLE_ROWS < model.rows.len();
    tree.button(
        NID_PREV_PAGE,
        layout::btn_prev_page(),
        "Previous Facts Page",
        can_prev,
        false,
    );
    tree.button(
        NID_NEXT_PAGE,
        layout::btn_next_page(),
        "Next Facts Page",
        can_next,
        false,
    );

    for (i, row) in slice.iter().enumerate() {
        let abs_idx = model.scroll + i;
        let tag = if row.inferred { "INFERRED" } else { "ASSERTED" };
        let label = format!("Fact #{}: [{}] {}", abs_idx + 1, tag, row.s_text);
        let value = format!("{} -> {}", row.p_text, row.o_text);
        tree.list_item_in(
            NID_ROW_BASE + i as u32,
            NID_FACTS_SCROLL,
            layout::fact_row_rect(i),
            &label,
            &value,
            abs_idx == model.selected,
        );
    }

    // 5. Right inspector tabs + summary card + scrollable detail + secret passphrase + actions
    for i in 0..INSPECTOR_TAB_COUNT {
        let tab = InspectorTab::from_index(i);
        tree.tab(
            NID_INSP_TAB_BASE + i as u32,
            layout::inspector_tab_rect(i),
            tab.semantic_label(),
            model.inspector_tab == tab,
            false,
        );
    }

    let sel_summary = match model.selected_row() {
        Some(r) => format!(
            "[{}] {} {} {}",
            if r.inferred { "INF" } else { "RAW" },
            r.s_text,
            r.p_text,
            r.o_text
        ),
        None => String::from("No fact selected"),
    };
    tree.panel(
        NID_SELECTED_CARD,
        layout::selected_card_rect(),
        "Selected Ontology Fact",
        &sel_summary,
    );

    let (body_label, body_val, pri_label, sec_label) = match model.inspector_tab {
        InspectorTab::Proof => {
            let first = model
                .proof_lines
                .get(model.inspector_scroll)
                .or_else(|| model.proof_lines.first())
                .map(String::as_str)
                .unwrap_or("No proof loaded");
            (
                "Derivation Proof Tree",
                format!("{} lines @{}: {}", model.proof_lines.len(), model.inspector_scroll, first),
                "Trace Subject Reach",
                "Explain Selected Fact",
            )
        }
        InspectorTab::Reach => (
            "Transitive Reachability Results",
            format!(
                "{} ({}) -> {} nodes @{}",
                model.reach_subject,
                if model.reach_rev { "REV" } else { "FWD" },
                model.reach_entries.len(),
                model.inspector_scroll
            ),
            if model.reach_rev {
                "Direction: Reverse (Toggle)"
            } else {
                "Direction: Forward (Toggle)"
            },
            "Back To Proof Tree",
        ),
        InspectorTab::Stats => (
            "fmonto v1.0 Engine & Snapshots",
            format!(
                "{} | {} | {}",
                commit_val,
                storage_val,
                if model.diff_summary.is_empty() {
                    "diff:none"
                } else {
                    &model.diff_summary
                }
            ),
            "Run CRC32C Block Verify",
            "Export Snapshot JSONL",
        ),
    };
    tree.scrollarea(
        NID_INSPECTOR_BODY,
        layout::inspector_scroll_rect(),
        body_label,
        &body_val,
    );
    // Strict secret redaction: Role::Password ALWAYS sets ST_SECRET and NEVER publishes a value.
    tree.password(
        NID_PASSPHRASE_INPUT,
        layout::passphrase_input_rect(),
        "Encryption Passphrase",
        model.passphrase_focused,
    );
    tree.button(
        NID_INSP_PRIMARY,
        layout::btn_insp_primary(),
        pri_label,
        true,
        false,
    );
    tree.button(
        NID_INSP_SECONDARY,
        layout::btn_insp_secondary(),
        sec_label,
        true,
        false,
    );

    // 6. Status bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &model.status);

    tree
}

fn extract_secret_arg<'a>(args: &'a str) -> Option<&'a str> {
    parse_kv_arg(args, "password")
        .or_else(|| parse_kv_arg(args, "passwd"))
        .or_else(|| parse_kv_arg(args, "passphrase"))
        .or_else(|| parse_kv_arg(args, "secret"))
        .or_else(|| parse_kv_arg(args, "key"))
}

fn handle_command<E, W>(
    model: &mut FmontoModel<E>,
    write_export: W,
    raw: &str,
) -> SemanticOutcome
where
    E: Env + Clone,
    W: FnMut(&str, &[u8]) -> Result<(), String>,
{
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        model
            .sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "fmonto", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "snapshot") || verb_eq(verb, "checkpoint") {
        let name = parse_kv_arg(args, "name").or(if args.is_empty() { None } else { Some(args) });
        match model.create_checkpoint(name) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Checkpoint error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, verb, "checkpoint", &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "checkpoint.select") {
        let spec = parse_kv_arg(args, "id")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args);
        match model.select_checkpoint(spec) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Checkpoint select error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "checkpoint.select", spec, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "branch") {
        let name = parse_kv_arg(args, "name").unwrap_or(args);
        match model.switch_or_create_branch(name) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Branch error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "branch", name, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "fork") {
        let (name, from_cp) = if let Some(n) = parse_kv_arg(args, "name") {
            (n, parse_kv_arg(args, "from"))
        } else {
            let (first, rest) = parse_command_line(args);
            let from = parse_kv_arg(rest, "from")
                .or(if rest.is_empty() { None } else { Some(rest) });
            (first, from)
        };
        match model.fork_branch(name, from_cp) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Fork error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "fork", name, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "diff") {
        let from_kv = parse_kv_arg(args, "from");
        let to_kv = parse_kv_arg(args, "to");
        let (from, to) = if from_kv.is_some() || to_kv.is_some() {
            (from_kv, to_kv)
        } else if args.is_empty() {
            (None, None)
        } else {
            let (a, b) = parse_command_line(args);
            (Some(a), if b.is_empty() { None } else { Some(b) })
        };
        match model.diff_checkpoints(from, to) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Diff error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "diff", "checkpoints", &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "restore") {
        let target = parse_kv_arg(args, "from")
            .or_else(|| parse_kv_arg(args, "name"))
            .or_else(|| parse_kv_arg(args, "id"))
            .or(if args.is_empty() { None } else { Some(args) });
        match model.restore_checkpoint(target) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Restore error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "restore", "checkpoint", &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "verify") {
        model.verify_store();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "encrypt") {
        let (sub, rest) = parse_command_line(args);
        if sub.is_empty() || verb_eq(sub, "status") {
            model.status = if model.encryption_enabled {
                format!(
                    "Encryption: ON (AEAD key#{}, passphrase redacted)",
                    model.encryption_key_no
                )
            } else {
                String::from("Encryption: OFF (plaintext mode)")
            };
            model.status_alert = false;
            model.sem_log.log_state(
                now_ms(),
                "encrypt.status",
                "vault",
                if model.encryption_enabled { "on" } else { "off" },
            );
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "off") || verb_eq(sub, "disable") || verb_eq(sub, "clear") {
            model.disable_encryption(LogActor::Agent);
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "on") || verb_eq(sub, "enable") || verb_eq(sub, "rotate") || verb_eq(sub, "set") {
            let pass = extract_secret_arg(rest)
                .or_else(|| extract_secret_arg(args))
                .or(if !rest.is_empty() && !rest.contains('=') {
                    Some(rest)
                } else {
                    None
                });
            return match pass {
                Some(p) if model.set_encryption_passphrase(p, LogActor::Agent).is_ok() => {
                    SemanticOutcome::Ok
                }
                _ => {
                    model.status = String::from("Encryption requires non-empty password");
                    model.status_alert = true;
                    model.sem_log.log_error(
                        now_ms(),
                        NID_PASSPHRASE_INPUT,
                        "encrypt",
                        "vault",
                        "missing password",
                    );
                    SemanticOutcome::Unsupported
                }
            };
        }
        // Also support `encrypt password=<SECRET>` directly
        if let Some(p) = extract_secret_arg(args) {
            return if model.set_encryption_passphrase(p, LogActor::Agent).is_ok() {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        model.sem_log.log_error(
            now_ms(),
            NID_PASSPHRASE_INPUT,
            "encrypt",
            "vault",
            "unknown encrypt subcommand",
        );
        SemanticOutcome::Unsupported
    } else if verb_eq(verb, "seed") {
        model.seed_demo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "remember") {
        let note = parse_kv_arg(args, "note").or(if args.is_empty() { None } else { Some(args) });
        model.remember_decision_with_note(note);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "assert") {
        let (g, s, p, o) = (
            parse_kv_arg(args, "g"),
            parse_kv_arg(args, "s"),
            parse_kv_arg(args, "p"),
            parse_kv_arg(args, "o"),
        );
        let (Some(g), Some(s), Some(p), Some(o)) = (g, s, p, o) else {
            model.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "assert",
                "quad",
                "requires g= s= p= o=",
            );
            return SemanticOutcome::Unsupported;
        };
        match model.assert_fact_quad(g, s, p, o) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Assert error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "assert", s, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "retract") {
        let (g, s, p, o) = (
            parse_kv_arg(args, "g"),
            parse_kv_arg(args, "s"),
            parse_kv_arg(args, "p"),
            parse_kv_arg(args, "o"),
        );
        let (Some(g), Some(s), Some(p), Some(o)) = (g, s, p, o) else {
            model.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "retract",
                "quad",
                "requires g= s= p= o=",
            );
            return SemanticOutcome::Unsupported;
        };
        match model.retract_fact_quad(g, s, p, o) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                model.status = format!("Retract error: {e}");
                model.status_alert = true;
                model
                    .sem_log
                    .log_error(now_ms(), NID_APP_CTL, "retract", s, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "filter") {
        let tab = if verb_eq(args, "all") || args == "0" {
            Some(FilterTab::All)
        } else if verb_eq(args, "asserted") || verb_eq(args, "raw") || args == "1" {
            Some(FilterTab::Asserted)
        } else if verb_eq(args, "inferred") || verb_eq(args, "inf") || args == "2" {
            Some(FilterTab::Inferred)
        } else if verb_eq(args, "agent") || verb_eq(args, "memory") || args == "3" {
            Some(FilterTab::AgentMemory)
        } else {
            None
        };
        match tab {
            Some(t) => {
                model.set_filter_tab(t);
                model
                    .sem_log
                    .log_state(now_ms(), "filter", t.semantic_label(), "ok");
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "inspector") {
        let tab = if verb_eq(args, "proof") || args == "0" {
            Some(InspectorTab::Proof)
        } else if verb_eq(args, "reach") || args == "1" {
            Some(InspectorTab::Reach)
        } else if verb_eq(args, "stats") || args == "2" {
            Some(InspectorTab::Stats)
        } else {
            None
        };
        match tab {
            Some(t) => {
                model.set_inspector_tab(t);
                model
                    .sem_log
                    .log_state(now_ms(), "inspector", t.semantic_label(), "ok");
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q").unwrap_or(args);
        model.set_search(q);
        model.sem_log.log_state(
            now_ms(),
            "search",
            q,
            &format!("{} rows", model.rows.len()),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "search.clear") {
        model.clear_search();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "match_mode") {
        if args.is_empty() || verb_eq(args, "cycle") {
            model.cycle_match_mode();
            return SemanticOutcome::Ok;
        }
        let next = if verb_eq(args, "contains") {
            Some(MatchMode::Contains)
        } else if verb_eq(args, "prefix") {
            Some(MatchMode::Prefix)
        } else if verb_eq(args, "exact") {
            Some(MatchMode::Exact)
        } else {
            None
        };
        match next {
            Some(m) => {
                model.match_mode = m;
                model.refresh_rows();
                model.status = format!("Search mode: {}", model.match_mode_label());
                model.status_alert = false;
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "row.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= model.rows.len() {
            return SemanticOutcome::Unsupported;
        }
        model.select_row(idx);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "reach") {
        if args.is_empty() {
            model.set_inspector_tab(InspectorTab::Reach);
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "toggle") {
            model.toggle_reach_dir();
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "fwd") || verb_eq(args, "forward") {
            model.reach_rev = false;
            model.set_inspector_tab(InspectorTab::Reach);
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "rev") || verb_eq(args, "reverse") {
            model.reach_rev = true;
            model.set_inspector_tab(InspectorTab::Reach);
            return SemanticOutcome::Ok;
        }
        SemanticOutcome::Unsupported
    } else if verb_eq(verb, "explain") {
        model.set_inspector_tab(InspectorTab::Proof);
        model.explain_selected();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        if let Err(e) = model.export_jsonl_with(write_export) {
            model.status = format!("Export error: {e}");
            model.status_alert = true;
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "reopen") {
        model.reopen_store();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "scroll") {
        if model.scroll_facts(args) {
            model.sem_log.log_state(now_ms(), "scroll", "facts", args);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "help") {
        let verbs: String = COMMANDS
            .iter()
            .take(10)
            .map(|c| c.verb)
            .collect::<alloc::vec::Vec<_>>()
            .join(", ");
        model.status = format!("Commands ({}): {verbs}...", COMMANDS.len());
        model.status_alert = false;
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let json = schema_json(model);
        model.status = format!(
            "Schema v3: {} cmds, {} B (<= 8192 B)",
            COMMANDS.len(),
            json.len()
        );
        model.status_alert = false;
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        let enc = if model.encryption_enabled {
            format!("ENC#{}", model.encryption_key_no)
        } else {
            String::from("PLAIN")
        };
        let commit_s = model
            .stats()
            .map(|s| format_commit_short(s.last_commit))
            .unwrap_or_else(|| String::from("closed"));
        model.status = format!(
            "fmonto {} | br:{} ({} br) | {} cps | {} raw / {} inf | {} | log:{}",
            commit_s,
            model.active_branch,
            model.branches.len(),
            model.checkpoints.len(),
            model.raw_total,
            model.inferred_total,
            enc,
            model.sem_log.len()
        );
        model.status_alert = false;
        SemanticOutcome::Ok
    } else {
        model
            .sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.unknown", verb, "unsupported verb");
        SemanticOutcome::Unsupported
    }
}

pub fn handle_semantic_act<E, W>(
    model: &mut FmontoModel<E>,
    write_export: W,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome
where
    E: Env + Clone,
    W: FnMut(&str, &[u8]) -> Result<(), String>,
{
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(model, write_export, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                handle_command(model, write_export, "status")
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEED_DEMO => match action {
            SemanticAction::Invoke => {
                model.seed_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REMEMBER => match action {
            SemanticAction::Invoke => {
                model.remember_new_decision();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REACH => match action {
            SemanticAction::Invoke => {
                model.set_inspector_tab(InspectorTab::Reach);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VERIFY => match action {
            SemanticAction::Invoke => {
                model.verify_store();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT => match action {
            SemanticAction::Invoke => {
                if let Err(e) = model.export_jsonl_with(write_export) {
                    model.status = format!("Export error: {e}");
                    model.status_alert = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REOPEN => match action {
            SemanticAction::Invoke => {
                model.reopen_store();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_FILTER_BASE..NID_FILTER_BASE + FILTER_TAB_COUNT as u32).contains(&n) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    model.set_filter_tab(FilterTab::from_index((n - NID_FILTER_BASE) as usize));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                model.search_focused = true;
                model.passphrase_focused = false;
                model.set_search(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                model.search_focused = true;
                model.passphrase_focused = false;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_MATCH_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                model.cycle_match_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH => match action {
            SemanticAction::Invoke => {
                model.clear_search();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FACTS_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if model.scroll_facts(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                model.search_focused = false;
                model.passphrase_focused = false;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_PAGE => match action {
            SemanticAction::Invoke => {
                model.page_prev();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_PAGE => match action {
            SemanticAction::Invoke => {
                model.page_next();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_ROW_BASE..NID_ROW_BASE + VISIBLE_ROWS as u32).contains(&n) => {
            let rel = (n - NID_ROW_BASE) as usize;
            let abs_idx = model.scroll + rel;
            if abs_idx >= model.rows.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    model.select_row(abs_idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => {
                    if model.scroll_facts(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        n if (NID_INSP_TAB_BASE..NID_INSP_TAB_BASE + INSPECTOR_TAB_COUNT as u32).contains(&n) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    model.inspector_scroll = 0;
                    model.set_inspector_tab(InspectorTab::from_index(
                        (n - NID_INSP_TAB_BASE) as usize,
                    ));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_INSPECTOR_BODY => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if model.scroll_inspector(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                model.search_focused = false;
                model.passphrase_focused = false;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PASSPHRASE_INPUT => match action {
            SemanticAction::SetValue(pass) => {
                model.passphrase_focused = true;
                model.search_focused = false;
                if pass.trim().is_empty() {
                    model.disable_encryption(LogActor::Agent);
                    SemanticOutcome::Ok
                } else if model.set_encryption_passphrase(pass, LogActor::Agent).is_ok() {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                model.passphrase_focused = true;
                model.search_focused = false;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_PRIMARY => match action {
            SemanticAction::Invoke => {
                match model.inspector_tab {
                    InspectorTab::Proof => model.set_inspector_tab(InspectorTab::Reach),
                    InspectorTab::Reach => model.toggle_reach_dir(),
                    InspectorTab::Stats => model.verify_store(),
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle if model.inspector_tab == InspectorTab::Reach => {
                model.toggle_reach_dir();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_SECONDARY => match action {
            SemanticAction::Invoke => {
                match model.inspector_tab {
                    InspectorTab::Proof => model.explain_selected(),
                    InspectorTab::Reach => model.set_inspector_tab(InspectorTab::Proof),
                    InspectorTab::Stats => {
                        if let Err(e) = model.export_jsonl_with(write_export) {
                            model.status = format!("Export error: {e}");
                            model.status_alert = true;
                        }
                    }
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
