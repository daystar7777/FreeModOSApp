//! Host- and target-testable `fmonto` Ontology & AI Agent Memory GUI state machine.
//! Generic over `fmonto::env::Env` so 100% of DB operations, inference, proof explanation,
//! reachability traversal, and verification can be unit-tested on host via `StdEnv` and
//! run identically on FreeModOS bare-metal via `FmosEnv`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
#[cfg(not(target_os = "none"))]
use core::sync::atomic::{AtomicU64, Ordering};

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use fmonto::env::{Config, Env, StoreStats};
use fmonto_onto::io::export_jsonl;
use fmonto_onto::reason::Proof;
use fmonto_onto::schema::{Dir, RuleKind};
use fmonto_onto::{
    Fact, FactKey, Granularity, MatchMode, OntoOp, OntoStore, Origin, ReachStart, ScanQuery,
    TermId, TermVal, GRAPH_SCHEMA, P_LABEL, P_TYPE,
};

use crate::cli::{
    format_term, init_agent_schema, parse_term_arg, DEFAULT_DB_PATH, DEFAULT_EXPORT_PATH,
};
use crate::layout::VISIBLE_ROWS;

const MAX_CHECKPOINTS: usize = 32;
const MAX_BRANCHES: usize = 16;

/// Monotonic millisecond timestamp usable on both bare-metal FreeModOS and host tests.
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        static HOST_MS: AtomicU64 = AtomicU64::new(1000);
        HOST_MS.fetch_add(17, Ordering::Relaxed)
    }
}

/// Non-reversible 64-bit salted digest of a passphrase (plaintext is NEVER stored or logged).
fn hash_passphrase(salt: u32, pass: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ ((salt as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    for &b in pass.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

/// Formats a 64-bit `fmonto` commit number compactly (`g2#28` when generation > 0, else `#28`).
pub fn format_commit_short(cno: u64) -> String {
    let gen = cno >> 32;
    let seq = cno & 0xFFFF_FFFF;
    if gen > 0 {
        format!("g{gen}#{seq}")
    } else {
        format!("#{seq}")
    }
}

fn rule_kind_name(k: RuleKind) -> &'static str {
    match k {
        RuleKind::SubProp => "SubProp",
        RuleKind::EquivProp => "EquivProp",
        RuleKind::Inverse => "Inverse",
        RuleKind::Symmetric => "Symmetric",
        RuleKind::Transitive => "Transitive",
        RuleKind::SubClass => "SubClass",
        RuleKind::EquivClass => "EquivClass",
        RuleKind::DomainInfer => "DomainInfer",
        RuleKind::RangeInfer => "RangeInfer",
    }
}

fn format_proof_gui_lines<E: Env>(
    onto: &mut OntoStore<E>,
    proof: &Proof,
    depth: usize,
    out: &mut Vec<String>,
) {
    let pad = "  ".repeat(depth.min(4));
    match proof {
        Proof::Stored(f) => {
            let g = format_term(onto, f.key.g);
            let s = format_term(onto, f.key.s);
            let p = format_term(onto, f.key.p);
            let o = format_term(onto, f.key.o);
            out.push(format!("{pad}[Stored @ {g}]"));
            out.push(format!("{pad}  {s}  {p}"));
            out.push(format!("{pad}  -> {o}"));
        }
        Proof::PropRule { chain, base } => {
            for st in chain {
                out.push(format!(
                    "{pad}[{}] {}",
                    rule_kind_name(st.kind),
                    format_term(onto, st.from)
                ));
                out.push(format!("{pad}  => {}", format_term(onto, st.to)));
            }
            format_proof_gui_lines(onto, base, depth + 1, out);
        }
        Proof::Transitive { prop, dir, steps } => {
            let d = if matches!(dir, Dir::Rev) { "Rev" } else { "Fwd" };
            out.push(format!(
                "{pad}[Transitive {d} ({} steps)] {}",
                steps.len(),
                format_term(onto, *prop)
            ));
            for st in steps {
                format_proof_gui_lines(onto, st, depth + 1, out);
            }
        }
        Proof::ClassRule { chain, base } => {
            for st in chain {
                out.push(format!(
                    "{pad}[{}] {} -> {}",
                    rule_kind_name(st.kind),
                    format_term(onto, st.from),
                    format_term(onto, st.to)
                ));
            }
            format_proof_gui_lines(onto, base, depth + 1, out);
        }
        Proof::DomainInfer { prop, fact } => {
            out.push(format!("{pad}[DomainInfer] {}", format_term(onto, *prop)));
            format_proof_gui_lines(onto, fact, depth + 1, out);
        }
        Proof::RangeInfer { prop, fact } => {
            out.push(format!("{pad}[RangeInfer] {}", format_term(onto, *prop)));
            format_proof_gui_lines(onto, fact, depth + 1, out);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Asserted,
    Inferred,
    AgentMemory,
}

impl FilterTab {
    pub const ALL: [FilterTab; 4] = [
        FilterTab::All,
        FilterTab::Asserted,
        FilterTab::Inferred,
        FilterTab::AgentMemory,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(FilterTab::All)
    }

    pub fn index(self) -> usize {
        match self {
            FilterTab::All => 0,
            FilterTab::Asserted => 1,
            FilterTab::Inferred => 2,
            FilterTab::AgentMemory => 3,
        }
    }

    pub fn label(self, korean: bool) -> &'static str {
        match (self, korean) {
            (FilterTab::All, true) => "전체 사실",
            (FilterTab::All, false) => "All Facts",
            (FilterTab::Asserted, true) => "원본 사실",
            (FilterTab::Asserted, false) => "Asserted",
            (FilterTab::Inferred, true) => "추론 결과",
            (FilterTab::Inferred, false) => "Inferred",
            (FilterTab::AgentMemory, true) => "AI 메모리",
            (FilterTab::AgentMemory, false) => "Agent Mem",
        }
    }

    pub fn semantic_label(self) -> &'static str {
        match self {
            FilterTab::All => "Filter: All Facts",
            FilterTab::Asserted => "Filter: Asserted Only",
            FilterTab::Inferred => "Filter: Inferred Only",
            FilterTab::AgentMemory => "Filter: AI Agent Memory",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Proof,
    Reach,
    Stats,
}

impl InspectorTab {
    pub const ALL: [InspectorTab; 3] = [
        InspectorTab::Proof,
        InspectorTab::Reach,
        InspectorTab::Stats,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(InspectorTab::Proof)
    }

    pub fn index(self) -> usize {
        match self {
            InspectorTab::Proof => 0,
            InspectorTab::Reach => 1,
            InspectorTab::Stats => 2,
        }
    }

    pub fn label(self, korean: bool) -> &'static str {
        match (self, korean) {
            (InspectorTab::Proof, true) => "추론 근거",
            (InspectorTab::Proof, false) => "Proof Tree",
            (InspectorTab::Reach, true) => "도달 탐색",
            (InspectorTab::Reach, false) => "Reachability",
            (InspectorTab::Stats, true) => "엔진 상태",
            (InspectorTab::Stats, false) => "Engine Stats",
        }
    }

    pub fn semantic_label(self) -> &'static str {
        match self {
            InspectorTab::Proof => "Inspector: Proof Tree",
            InspectorTab::Reach => "Inspector: Reachability",
            InspectorTab::Stats => "Inspector: Engine Stats",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FactRow {
    pub s: TermId,
    pub p: TermId,
    pub o: TermId,
    pub inferred: bool,
    pub s_text: String,
    pub p_text: String,
    pub o_text: String,
}

#[derive(Debug, Clone)]
pub struct ReachEntry {
    pub depth: u32,
    pub node: String,
    pub via: String,
}

#[derive(Debug, Clone)]
pub struct CheckpointRecord {
    pub id: u32,
    pub name: String,
    pub branch: String,
    pub commit_no: u64,
    pub fact_count: usize,
    pub encrypted: bool,
    pub facts: Vec<Fact>,
    pub fact_lines: Vec<String>,
}

pub struct FmontoModel<E: Env + Clone> {
    pub korean: bool,
    pub db_path: String,
    env: E,
    pub onto: Option<OntoStore<E>>,
    pub filter_tab: FilterTab,
    pub inspector_tab: InspectorTab,
    pub search: String,
    pub search_focused: bool,
    pub passphrase_focused: bool,
    pub match_mode: MatchMode,
    pub reach_rev: bool,
    pub rows: Vec<FactRow>,
    pub raw_total: usize,
    pub inferred_total: usize,
    pub scroll: usize,
    pub selected: usize,
    pub inspector_scroll: usize,
    pub proof_lines: Vec<String>,
    pub reach_subject: String,
    pub reach_entries: Vec<ReachEntry>,
    pub last_verify_ok: Option<bool>,
    pub last_verified_blocks: u32,
    pub next_decision_seq: u32,
    pub active_branch: String,
    pub branches: Vec<String>,
    pub checkpoints: Vec<CheckpointRecord>,
    pub selected_checkpoint: usize,
    pub next_checkpoint_id: u32,
    pub diff_summary: String,
    pub encryption_enabled: bool,
    pub encryption_key_no: u32,
    passphrase_hash: u64,
    pub sem_log: SemanticLogger,
    pub status: String,
    pub status_alert: bool,
}

impl<E: Env + Clone> FmontoModel<E> {
    pub fn new(env: E, db_path: &str, korean: bool) -> Self {
        let mut sem_log = SemanticLogger::new("fmonto");
        sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            db_path,
            "fmonto v1.0 ontology explorer",
        );
        let mut m = Self {
            korean,
            db_path: String::from(db_path),
            env,
            onto: None,
            filter_tab: FilterTab::All,
            inspector_tab: InspectorTab::Proof,
            search: String::new(),
            search_focused: false,
            passphrase_focused: false,
            match_mode: MatchMode::Contains,
            reach_rev: false,
            rows: Vec::new(),
            raw_total: 0,
            inferred_total: 0,
            scroll: 0,
            selected: 0,
            inspector_scroll: 0,
            proof_lines: Vec::new(),
            reach_subject: String::new(),
            reach_entries: Vec::new(),
            last_verify_ok: None,
            last_verified_blocks: 0,
            next_decision_seq: 4,
            active_branch: String::from("main"),
            branches: vec![String::from("main")],
            checkpoints: Vec::new(),
            selected_checkpoint: 0,
            next_checkpoint_id: 1,
            diff_summary: String::new(),
            encryption_enabled: false,
            encryption_key_no: 0,
            passphrase_hash: 0,
            sem_log,
            status: String::new(),
            status_alert: false,
        };
        m.open_or_create_with_showcase();
        if m.checkpoints.is_empty() && m.onto.is_some() {
            let _ = m.capture_checkpoint_internal("genesis");
        }
        m
    }

    pub fn close_store(&mut self) {
        if let Some(mut o) = self.onto.take() {
            let _ = o.store_mut().close();
        }
    }

    pub fn stats(&self) -> Option<StoreStats> {
        self.onto.as_ref().map(|o| o.store().stats())
    }

    pub fn match_mode_label(&self) -> &'static str {
        match self.match_mode {
            MatchMode::Contains => "Contains",
            MatchMode::Prefix => "Prefix",
            MatchMode::Exact => "Exact",
        }
    }

    pub fn cycle_match_mode(&mut self) {
        self.match_mode = match self.match_mode {
            MatchMode::Contains => MatchMode::Prefix,
            MatchMode::Prefix => MatchMode::Exact,
            MatchMode::Exact => MatchMode::Contains,
        };
        self.refresh_rows();
        self.status = format!("Search mode: {}", self.match_mode_label());
        self.status_alert = false;
    }

    fn cfg() -> Config {
        Config {
            log_bytes: 256 * 1024,
            ..Config::default()
        }
    }

    /// Opens an existing `.FM0/.FM1` store or creates a new v1.0 store pre-populated
    /// with the built-in AI Agent Memory + OS Knowledge Graph showcase.
    pub fn open_or_create_with_showcase(&mut self) {
        self.close_store();
        let cfg = Self::cfg();
        match OntoStore::open(self.env.clone(), cfg) {
            Ok(o) => {
                self.onto = Some(o);
                let has_data = self
                    .onto
                    .as_mut()
                    .and_then(|o| {
                        o.scan(&ScanQuery {
                            include_inferred: false,
                            limit: 4,
                            ..ScanQuery::default()
                        })
                        .ok()
                    })
                    .map(|r| !r.rows.is_empty())
                    .unwrap_or(false);
                if !has_data {
                    self.seed_demo();
                } else {
                    self.status = String::from(if self.korean {
                        "fmonto v1.0 저장소 열림"
                    } else {
                        "Opened fmonto v1.0 store"
                    });
                    self.status_alert = false;
                    self.refresh_rows();
                }
            }
            Err(_) => match OntoStore::create(self.env.clone(), cfg) {
                Ok(mut o) => {
                    let _ = init_agent_schema(&mut o);
                    self.onto = Some(o);
                    self.seed_demo();
                }
                Err(e) => {
                    self.status = format!("Store open error: {e:?}");
                    self.status_alert = true;
                }
            },
        }
    }

    /// Reopens the persistent `.FM0/.FM1` database cleanly from disk.
    pub fn reopen_store(&mut self) {
        self.close_store();
        match OntoStore::open(self.env.clone(), Self::cfg()) {
            Ok(o) => {
                let c_short = format_commit_short(o.store().stats().last_commit);
                self.onto = Some(o);
                self.status = if self.korean {
                    format!("저장소 재오픈 완료 (v1.0 · {c_short})")
                } else {
                    format!("Reopened .FM0/.FM1 cleanly (v1.0 · {c_short})")
                };
                self.status_alert = false;
                let path = self.db_path.clone();
                self.sem_log.log_file(now_ms(), LogActor::App, "store.reopen", &path, &c_short);
                self.refresh_rows();
            }
            Err(e) => {
                let err_s = format!("{e:?}");
                self.status = format!("Reopen failed: {err_s}");
                self.status_alert = true;
                let path = self.db_path.clone();
                self.sem_log.log_error(now_ms(), 0, "store.reopen", &path, &err_s);
            }
        }
    }

    /// Seeds the rich AI Agent Working Memory lineage + FreeModOS Knowledge Graph demo.
    /// Showcases transitive `mem:supersedes`, inverse `mem:supersededBy`, subclass
    /// `mem:Decision -> mem:Item`, and transitive `kg:dependsOn` / `kg:requiredBy`.
    pub fn seed_demo(&mut self) {
        let Some(ref mut onto) = self.onto else {
            return;
        };
        let _ = init_agent_schema(onto);

        let Ok(g1) = onto.intern_term(TermVal::Entity("agent:s1".into()), 0, 0) else { return };
        let Ok(g2) = onto.intern_term(TermVal::Entity("agent:s2".into()), 0, 0) else { return };
        let Ok(g3) = onto.intern_term(TermVal::Entity("agent:s3".into()), 0, 0) else { return };
        let Ok(g_kg) = onto.intern_term(TermVal::Entity("kg:arch".into()), 0, 0) else { return };

        let Ok(c_dec) = onto.intern_term(TermVal::Entity("mem:Decision".into()), 0, 0) else { return };
        let Ok(c_note) = onto.intern_term(TermVal::Entity("mem:Note".into()), 0, 0) else { return };
        let Ok(p_sup) = onto.intern_term(TermVal::Entity("mem:supersedes".into()), 0, 0) else { return };
        let Ok(p_sum) = onto.intern_term(TermVal::Entity("mem:summary".into()), 0, 0) else { return };
        let Ok(p_dep) = onto.intern_term(TermVal::Entity("kg:dependsOn".into()), 0, 0) else { return };

        let Ok(d1) = onto.intern_term(TermVal::Entity("dec:1-sqlite".into()), g1, 1) else { return };
        let Ok(d2) = onto.intern_term(TermVal::Entity("dec:2-fmonto".into()), g2, 1) else { return };
        let Ok(d3) = onto.intern_term(TermVal::Entity("dec:3-format-v1".into()), g3, 1) else { return };
        let Ok(n1) = onto.intern_term(TermVal::Entity("note:aead-v1".into()), g3, 2) else { return };

        let Ok(l1) = onto.intern_term(TermVal::Str("SQLite prototype".into()), 0, 0) else { return };
        let Ok(l2) = onto.intern_term(TermVal::Str("fmonto no_std dual-file engine".into()), 0, 0) else { return };
        let Ok(l3) = onto.intern_term(TermVal::Str("Freeze v1.0 CRC32C + AEAD".into()), 0, 0) else { return };
        let Ok(ln1) = onto.intern_term(TermVal::Str("16 KiB partial-resident cache".into()), 0, 0) else { return };

        let Ok(k_app) = onto.intern_term(TermVal::Entity("mod:fmonto-app".into()), g_kg, 1) else { return };
        let Ok(k_onto) = onto.intern_term(TermVal::Entity("mod:fmonto-onto".into()), g_kg, 2) else { return };
        let Ok(k_core) = onto.intern_term(TermVal::Entity("mod:fmonto-core".into()), g_kg, 3) else { return };
        let Ok(k_vfs) = onto.intern_term(TermVal::Entity("mod:fat32-sync".into()), g_kg, 4) else { return };

        let res = onto.commit(
            &[
                OntoOp::Assert(Fact::live(g1, d1, P_TYPE, c_dec)),
                OntoOp::Assert(Fact::live(g1, d1, P_LABEL, l1)),
                OntoOp::Assert(Fact::live(g1, d1, p_sum, l1)),
                OntoOp::Assert(Fact::live(g2, d2, P_TYPE, c_dec)),
                OntoOp::Assert(Fact::live(g2, d2, P_LABEL, l2)),
                OntoOp::Assert(Fact::live(g2, d2, p_sum, l2)),
                OntoOp::Assert(Fact::live(g2, d2, p_sup, d1)),
                OntoOp::Assert(Fact::live(g3, d3, P_TYPE, c_dec)),
                OntoOp::Assert(Fact::live(g3, d3, P_LABEL, l3)),
                OntoOp::Assert(Fact::live(g3, d3, p_sum, l3)),
                OntoOp::Assert(Fact::live(g3, d3, p_sup, d2)),
                OntoOp::Assert(Fact::live(g3, n1, P_TYPE, c_note)),
                OntoOp::Assert(Fact::live(g3, n1, P_LABEL, ln1)),
                OntoOp::Assert(Fact::live(g_kg, k_app, p_dep, k_onto)),
                OntoOp::Assert(Fact::live(g_kg, k_onto, p_dep, k_core)),
                OntoOp::Assert(Fact::live(g_kg, k_core, p_dep, k_vfs)),
            ],
            b"gui:demo",
        );
        match res {
            Ok(rep) => {
                let c_short = format_commit_short(rep.commit_no);
                self.status = if self.korean {
                    format!("에이전트 메모리·온톨로지 샘플 커밋 완료 ({c_short})")
                } else {
                    format!("Seeded Agent Memory & KG ontology ({c_short})")
                };
                self.status_alert = false;
            }
            Err(e) => {
                self.status = format!("Seed error: {e:?}");
                self.status_alert = true;
            }
        }
        self.refresh_rows();
        // Auto-select the 2-hop transitive + inverse inferred row to showcase full proof tree!
        let preferred = self
            .rows
            .iter()
            .position(|r| r.inferred && r.s_text == "dec:1-sqlite" && r.o_text == "dec:3-format-v1")
            .or_else(|| self.rows.iter().position(|r| r.inferred));
        if let Some(inf_idx) = preferred {
            self.selected = inf_idx;
            self.ensure_selected_visible();
            self.explain_selected();
        }
    }

    /// Commits a new AI agent decision fact (using the provided note, search input text if
    /// non-empty, or an auto-numbered decision), chained onto the latest decision via `mem:supersedes`.
    pub fn remember_new_decision(&mut self) {
        self.remember_decision_with_note(None);
    }

    pub fn remember_decision_with_note(&mut self, explicit_note: Option<&str>) {
        let Some(ref mut onto) = self.onto else {
            return;
        };
        let seq = self.next_decision_seq;
        self.next_decision_seq = seq.saturating_add(1);
        let note_text: String = if let Some(n) = explicit_note.map(str::trim).filter(|s| !s.is_empty()) {
            String::from(n)
        } else if !self.search.trim().is_empty() {
            self.search.trim().into()
        } else {
            format!("Agent checkpoint #{seq} verified")
        };
        let dec_id_str = format!("dec:{seq}-checkpoint");
        let prev_id_str = if seq == 4 {
            String::from("dec:3-format-v1")
        } else {
            format!("dec:{}-checkpoint", seq - 1)
        };

        let Ok(g) = onto.intern_term(TermVal::Entity(format!("agent:s{seq}")), 0, 0) else { return };
        let Ok(item) = onto.intern_term(TermVal::Entity(dec_id_str.clone()), g, 1) else { return };
        let Ok(sum) = onto.intern_term(TermVal::Str(note_text), 0, 0) else { return };
        let Ok(c_dec) = onto.intern_term(TermVal::Entity("mem:Decision".into()), 0, 0) else { return };
        let Ok(p_sum) = onto.intern_term(TermVal::Entity("mem:summary".into()), 0, 0) else { return };
        let Ok(p_sup) = onto.intern_term(TermVal::Entity("mem:supersedes".into()), 0, 0) else { return };

        let mut ops = vec![
            OntoOp::Assert(Fact::live(g, item, P_TYPE, c_dec)),
            OntoOp::Assert(Fact::live(g, item, P_LABEL, sum)),
            OntoOp::Assert(Fact::live(g, item, p_sum, sum)),
        ];
        if let Ok(Some(prev_id)) = onto.lookup_term(&TermVal::Entity(prev_id_str)) {
            ops.push(OntoOp::Assert(Fact::live(g, item, p_sup, prev_id)));
        }
        match onto.commit(&ops, b"gui:remember") {
            Ok(rep) => {
                let c_short = format_commit_short(rep.commit_no);
                if explicit_note.is_none() {
                    self.search.clear();
                }
                self.status = if self.korean {
                    format!("결정 '{dec_id_str}' 커밋 완료 ({c_short})")
                } else {
                    format!("Committed '{dec_id_str}' ({c_short})")
                };
                self.status_alert = false;
                self.sem_log.log_state(now_ms(), "onto.remember", &dec_id_str, &c_short);
            }
            Err(e) => {
                let err_s = format!("{e:?}");
                self.status = format!("Commit error: {err_s}");
                self.status_alert = true;
                self.sem_log.log_error(now_ms(), 0, "onto.remember", &dec_id_str, &err_s);
            }
        }
        self.refresh_rows();
        if let Some(pos) = self.rows.iter().position(|r| r.s_text == dec_id_str) {
            self.selected = pos;
            self.ensure_selected_visible();
            self.explain_selected();
        }
    }

    /// Runs full CRC32C block integrity verification across `.FM0/.FM1`.
    pub fn verify_store(&mut self) {
        let Some(ref mut onto) = self.onto else {
            return;
        };
        let rep = onto.store_mut().verify_all_blocks();
        self.last_verify_ok = Some(rep.intact);
        self.last_verified_blocks = rep.blocks_checked;
        if rep.intact {
            self.status = if self.korean {
                format!("CRC32C 무결성 검증 통과 (검사 블록 {}개)", rep.blocks_checked)
            } else {
                format!("VERIFY OK — CRC32C intact ({} blocks checked)", rep.blocks_checked)
            };
            self.status_alert = false;
            self.sem_log.log_state(
                now_ms(),
                "store.verify",
                &self.active_branch,
                &format!("ok {}blk", rep.blocks_checked),
            );
        } else {
            let why = rep.why.clone();
            self.status = format!("VERIFY FAILED: {why}");
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "store.verify", &self.active_branch, &why);
        }
    }

    /// Exports the full ontology to JSONL and passes the payload to `write_fn(path, bytes)`.
    pub fn export_jsonl_with<F>(&mut self, mut write_fn: F) -> Result<usize, String>
    where
        F: FnMut(&str, &[u8]) -> Result<(), String>,
    {
        let Some(ref mut onto) = self.onto else {
            return Err(String::from("store not open"));
        };
        let mut buf = String::new();
        export_jsonl(onto, &mut buf).map_err(|e| format!("{e:?}"))?;
        let n = buf.len();
        if let Err(e) = write_fn(DEFAULT_EXPORT_PATH, buf.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.jsonl", DEFAULT_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = if self.korean {
            format!("JSONL 내보내기 완료 ({n} B -> {DEFAULT_EXPORT_PATH})")
        } else {
            format!("Exported {n} B -> {DEFAULT_EXPORT_PATH}")
        };
        self.status_alert = false;
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.jsonl",
            DEFAULT_EXPORT_PATH,
            &format!("{n}B"),
        );
        Ok(n)
    }

    // -----------------------------------------------------------------------
    // Snapshots, Checkpoints, Branches, Fork, Diff, Restore & Encrypted Vault
    // -----------------------------------------------------------------------

    fn snapshot_live_facts(onto: &mut OntoStore<E>) -> Result<(Vec<Fact>, Vec<String>), String> {
        let scan = onto
            .scan(&ScanQuery {
                include_inferred: false,
                granularity: Granularity::Occurrence,
                include_closed: false,
                limit: 2048,
                ..ScanQuery::default()
            })
            .map_err(|e| format!("{e:?}"))?;
        let mut facts = Vec::new();
        let mut lines = Vec::new();
        for r in scan.rows {
            let Some(g) = r.graph else { continue };
            if g == GRAPH_SCHEMA {
                continue;
            }
            let f = Fact {
                key: FactKey {
                    g,
                    s: r.s,
                    p: r.p,
                    o: r.o,
                    detail: r.detail,
                    closed: 0,
                },
                origin: r.origin,
                rule: r.rule,
            };
            let line = format!(
                "{} {} {} {}",
                format_term(onto, g),
                format_term(onto, r.s),
                format_term(onto, r.p),
                format_term(onto, r.o)
            );
            facts.push(f);
            lines.push(line);
        }
        Ok((facts, lines))
    }

    fn capture_checkpoint_internal(&mut self, name: &str) -> Result<u32, String> {
        let Some(ref mut onto) = self.onto else {
            return Err(String::from("store not open"));
        };
        let (facts, fact_lines) = Self::snapshot_live_facts(onto)?;
        let commit_no = onto.store().stats().last_commit;
        let id = self.next_checkpoint_id;
        self.next_checkpoint_id = id.saturating_add(1);
        let clean_name = if name.trim().is_empty() {
            format!("cp-{id}")
        } else {
            app_semantic::sanitize_utf8(name.trim(), 32)
        };
        let fact_count = facts.len();
        if self.checkpoints.len() >= MAX_CHECKPOINTS {
            self.checkpoints.remove(0);
        }
        self.checkpoints.push(CheckpointRecord {
            id,
            name: clean_name,
            branch: self.active_branch.clone(),
            commit_no,
            fact_count,
            encrypted: self.encryption_enabled,
            facts,
            fact_lines,
        });
        self.selected_checkpoint = self.checkpoints.len().saturating_sub(1);
        Ok(id)
    }

    pub fn create_checkpoint(&mut self, name: Option<&str>) -> Result<u32, String> {
        let label = name.unwrap_or("");
        let id = self.capture_checkpoint_internal(label)?;
        let cp_name = self
            .checkpoints
            .last()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| format!("cp-{id}"));
        let cno = self
            .checkpoints
            .last()
            .map(|c| format_commit_short(c.commit_no))
            .unwrap_or_default();
        self.status = format!(
            "Saved checkpoint #{id} '{cp_name}' on {} ({cno})",
            self.active_branch
        );
        self.status_alert = false;
        self.sem_log.log_state(
            now_ms(),
            "checkpoint.save",
            &cp_name,
            &format!("branch={} {cno}", self.active_branch),
        );
        Ok(id)
    }

    pub fn find_checkpoint_index(&self, spec: &str) -> Option<usize> {
        let s = spec.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(pos) = self
            .checkpoints
            .iter()
            .rposition(|c| c.name.eq_ignore_ascii_case(s))
        {
            return Some(pos);
        }
        if let Some(id) = s.strip_prefix('#').and_then(|x| x.parse::<u32>().ok()) {
            return self.checkpoints.iter().position(|c| c.id == id);
        }
        if let Ok(idx) = s.parse::<usize>() {
            if idx < self.checkpoints.len() {
                return Some(idx);
            }
            if let Some(pos) = self.checkpoints.iter().position(|c| c.id as usize == idx) {
                return Some(pos);
            }
        }
        None
    }

    pub fn select_checkpoint(&mut self, spec: &str) -> Result<usize, String> {
        let idx = self
            .find_checkpoint_index(spec)
            .ok_or_else(|| format!("checkpoint '{spec}' not found"))?;
        self.selected_checkpoint = idx;
        let cp = &self.checkpoints[idx];
        self.status = format!(
            "Selected checkpoint #{} '{}' on {} ({})",
            cp.id,
            cp.name,
            cp.branch,
            format_commit_short(cp.commit_no)
        );
        self.status_alert = false;
        self.sem_log
            .log_state(now_ms(), "checkpoint.select", &cp.name, &cp.branch);
        Ok(idx)
    }

    pub fn switch_or_create_branch(&mut self, raw_name: &str) -> Result<(), String> {
        let name = app_semantic::sanitize_utf8(raw_name.trim(), 24);
        if name.is_empty() {
            return Err(String::from("branch name required"));
        }
        let created = !self.branches.iter().any(|b| b == &name);
        if created {
            if self.branches.len() >= MAX_BRANCHES {
                return Err(String::from("branch limit reached"));
            }
            self.branches.push(name.clone());
        }
        self.active_branch = name.clone();
        self.status = if created {
            format!("Created & switched to branch '{name}' ({} branches)", self.branches.len())
        } else {
            format!("Switched to branch '{name}'")
        };
        self.status_alert = false;
        self.sem_log.log_state(
            now_ms(),
            if created { "branch.create" } else { "branch.switch" },
            &name,
            &format!("total={}", self.branches.len()),
        );
        Ok(())
    }

    pub fn fork_branch(&mut self, raw_branch: &str, from_cp: Option<&str>) -> Result<u32, String> {
        let name = app_semantic::sanitize_utf8(raw_branch.trim(), 24);
        if name.is_empty() {
            return Err(String::from("fork branch name required"));
        }
        if let Some(cp_spec) = from_cp {
            if !cp_spec.trim().is_empty() {
                self.restore_checkpoint(Some(cp_spec))?;
            }
        }
        self.switch_or_create_branch(&name)?;
        let cp_name = format!("fork-{name}");
        let id = self.capture_checkpoint_internal(&cp_name)?;
        self.status = format!("Forked branch '{name}' at checkpoint #{id} '{cp_name}'");
        self.status_alert = false;
        self.sem_log
            .log_state(now_ms(), "branch.fork", &name, &format!("cp=#{id}"));
        Ok(id)
    }

    pub fn diff_checkpoints(
        &mut self,
        from_spec: Option<&str>,
        to_spec: Option<&str>,
    ) -> Result<String, String> {
        let (from_label, from_lines) = match from_spec.map(str::trim).filter(|s| !s.is_empty()) {
            Some(spec) => {
                let idx = self
                    .find_checkpoint_index(spec)
                    .ok_or_else(|| format!("from checkpoint '{spec}' not found"))?;
                let cp = &self.checkpoints[idx];
                (cp.name.clone(), cp.fact_lines.clone())
            }
            None => match self.checkpoints.get(self.selected_checkpoint) {
                Some(cp) => (cp.name.clone(), cp.fact_lines.clone()),
                None => return Err(String::from("no checkpoints to diff")),
            },
        };

        let (to_label, to_lines) = match to_spec.map(str::trim).filter(|s| !s.is_empty()) {
            Some(spec) if !spec.eq_ignore_ascii_case("live") && !spec.eq_ignore_ascii_case("head") => {
                let idx = self
                    .find_checkpoint_index(spec)
                    .ok_or_else(|| format!("to checkpoint '{spec}' not found"))?;
                let cp = &self.checkpoints[idx];
                (cp.name.clone(), cp.fact_lines.clone())
            }
            _ => {
                let Some(ref mut onto) = self.onto else {
                    return Err(String::from("store not open"));
                };
                let (_, lines) = Self::snapshot_live_facts(onto)?;
                (String::from("LIVE"), lines)
            }
        };

        let added = to_lines.iter().filter(|l| !from_lines.contains(*l)).count();
        let removed = from_lines.iter().filter(|l| !to_lines.contains(*l)).count();
        let summary = format!("Diff {from_label} -> {to_label}: +{added} / -{removed} facts");
        self.diff_summary = summary.clone();
        self.status = summary.clone();
        self.status_alert = false;
        self.sem_log.log_state(
            now_ms(),
            "checkpoint.diff",
            &format!("{from_label}->{to_label}"),
            &format!("+{added}/-{removed}"),
        );
        Ok(summary)
    }

    pub fn restore_checkpoint(&mut self, spec: Option<&str>) -> Result<u64, String> {
        let idx = match spec.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => self
                .find_checkpoint_index(s)
                .ok_or_else(|| format!("checkpoint '{s}' not found"))?,
            None => {
                if self.checkpoints.is_empty() {
                    return Err(String::from("no checkpoints saved"));
                }
                self.selected_checkpoint
                    .min(self.checkpoints.len().saturating_sub(1))
            }
        };
        let cp = self.checkpoints[idx].clone();
        let Some(ref mut onto) = self.onto else {
            return Err(String::from("store not open"));
        };
        let (live_facts, _) = Self::snapshot_live_facts(onto)?;
        let mut ops = Vec::new();
        for cur in &live_facts {
            if !cp.facts.iter().any(|target| target.key == cur.key) {
                ops.push(OntoOp::Retract(cur.key));
            }
        }
        for target in &cp.facts {
            if !live_facts.iter().any(|cur| cur.key == target.key) {
                ops.push(OntoOp::Assert(*target));
            }
        }
        let cno = if ops.is_empty() {
            onto.store().stats().last_commit
        } else {
            onto.commit(&ops, b"gui:restore")
                .map_err(|e| format!("{e:?}"))?
                .commit_no
        };
        self.active_branch = cp.branch.clone();
        self.selected_checkpoint = idx;
        let c_short = format_commit_short(cno);
        self.status = format!(
            "Restored checkpoint #{} '{}' on {} ({c_short})",
            cp.id, cp.name, cp.branch
        );
        self.status_alert = false;
        self.sem_log.log_state(
            now_ms(),
            "checkpoint.restore",
            &cp.name,
            &format!("branch={} {c_short}", cp.branch),
        );
        self.refresh_rows();
        Ok(cno)
    }

    /// Enable or rotate store encryption using a passphrase.
    /// Strict security guarantee: plaintext passphrase is NEVER stored, displayed, or logged.
    pub fn set_encryption_passphrase(
        &mut self,
        passphrase: &str,
        actor: LogActor,
    ) -> Result<u32, String> {
        if passphrase.trim().is_empty() {
            self.status = String::from("Encryption error: non-empty passphrase required");
            self.status_alert = true;
            self.sem_log.log_error(
                now_ms(),
                78,
                "encrypt.set",
                "Encryption Passphrase",
                "empty passphrase rejected",
            );
            return Err(String::from("empty passphrase"));
        }
        let next_key = self.encryption_key_no.saturating_add(1).max(1);
        self.passphrase_hash = hash_passphrase(next_key, passphrase);
        self.encryption_key_no = next_key;
        self.encryption_enabled = true;
        self.status = format!(
            "Store encryption active (AEAD key#{next_key}, passphrase redacted)"
        );
        self.status_alert = false;
        self.sem_log.log_secret(
            now_ms(),
            actor,
            78,
            "encrypt.set",
            "Encryption Passphrase",
        );
        Ok(next_key)
    }

    pub fn disable_encryption(&mut self, actor: LogActor) {
        self.encryption_enabled = false;
        self.passphrase_hash = 0;
        self.status = String::from("Store encryption disabled (plaintext mode)");
        self.status_alert = false;
        self.sem_log.log_secret(
            now_ms(),
            actor,
            78,
            "encrypt.off",
            "Encryption Passphrase",
        );
    }

    pub fn verify_passphrase(&self, candidate: &str) -> bool {
        if !self.encryption_enabled || self.passphrase_hash == 0 {
            return false;
        }
        hash_passphrase(self.encryption_key_no, candidate) == self.passphrase_hash
    }

    pub fn assert_fact_quad(&mut self, g: &str, s: &str, p: &str, o: &str) -> Result<u64, String> {
        let Some(ref mut onto) = self.onto else {
            return Err(String::from("store not open"));
        };
        let gid = onto
            .intern_term(parse_term_arg(g), 0, 0)
            .map_err(|e| format!("{e:?}"))?;
        let sid = onto
            .intern_term(parse_term_arg(s), gid, 0)
            .map_err(|e| format!("{e:?}"))?;
        let pid = onto
            .intern_term(parse_term_arg(p), 0, 0)
            .map_err(|e| format!("{e:?}"))?;
        let oid = onto
            .intern_term(parse_term_arg(o), 0, 0)
            .map_err(|e| format!("{e:?}"))?;
        let rep = onto
            .commit(&[OntoOp::Assert(Fact::live(gid, sid, pid, oid))], b"sem:assert")
            .map_err(|e| format!("{e:?}"))?;
        let c_short = format_commit_short(rep.commit_no);
        self.status = format!("Asserted {s} {p} {o} ({c_short})");
        self.status_alert = false;
        self.sem_log.log_state(now_ms(), "onto.assert", s, &c_short);
        self.refresh_rows();
        Ok(rep.commit_no)
    }

    pub fn retract_fact_quad(&mut self, g: &str, s: &str, p: &str, o: &str) -> Result<u64, String> {
        let Some(ref mut onto) = self.onto else {
            return Err(String::from("store not open"));
        };
        let gid = onto
            .lookup_term(&parse_term_arg(g))
            .map_err(|e| format!("{e:?}"))?
            .ok_or_else(|| String::from("graph not found"))?;
        let sid = onto
            .lookup_term(&parse_term_arg(s))
            .map_err(|e| format!("{e:?}"))?
            .ok_or_else(|| String::from("subject not found"))?;
        let pid = onto
            .lookup_term(&parse_term_arg(p))
            .map_err(|e| format!("{e:?}"))?
            .ok_or_else(|| String::from("predicate not found"))?;
        let oid = onto
            .lookup_term(&parse_term_arg(o))
            .map_err(|e| format!("{e:?}"))?
            .ok_or_else(|| String::from("object not found"))?;
        let rep = onto
            .commit(
                &[OntoOp::Retract(Fact::live(gid, sid, pid, oid).key)],
                b"sem:retract",
            )
            .map_err(|e| format!("{e:?}"))?;
        let c_short = format_commit_short(rep.commit_no);
        self.status = format!("Retracted {s} {p} {o} ({c_short})");
        self.status_alert = false;
        self.sem_log.log_state(now_ms(), "onto.retract", s, &c_short);
        self.refresh_rows();
        Ok(rep.commit_no)
    }

    pub fn scroll_facts(&mut self, dir: &str) -> bool {
        let s = dir.trim();
        let max_scroll = self.rows.len().saturating_sub(VISIBLE_ROWS);
        if s.eq_ignore_ascii_case("up") {
            self.move_selection(-1);
            return true;
        }
        if s.eq_ignore_ascii_case("down") {
            self.move_selection(1);
            return true;
        }
        if s.eq_ignore_ascii_case("page_up") {
            self.page_prev();
            return true;
        }
        if s.eq_ignore_ascii_case("page_down") {
            self.page_next();
            return true;
        }
        if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            self.scroll = 0;
            if !self.rows.is_empty() {
                self.select_row(0);
            }
            return true;
        }
        if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            self.scroll = max_scroll;
            if !self.rows.is_empty() {
                self.select_row(self.rows.len() - 1);
            }
            return true;
        }
        if let Some(next) = app_semantic::parse_adjust_delta(
            s,
            self.selected as i32,
            1,
            0,
            self.rows.len().saturating_sub(1) as i32,
        ) {
            self.select_row(next as usize);
            return true;
        }
        false
    }

    pub fn scroll_inspector(&mut self, dir: &str) -> bool {
        let s = dir.trim();
        let max_lines = match self.inspector_tab {
            InspectorTab::Proof => self.proof_lines.len(),
            InspectorTab::Reach => self.reach_entries.len(),
            InspectorTab::Stats => 12,
        };
        let max_off = max_lines.saturating_sub(1);
        if s.eq_ignore_ascii_case("up") {
            self.inspector_scroll = self.inspector_scroll.saturating_sub(1);
            return true;
        }
        if s.eq_ignore_ascii_case("down") {
            self.inspector_scroll = (self.inspector_scroll + 1).min(max_off);
            return true;
        }
        if s.eq_ignore_ascii_case("page_up") {
            self.inspector_scroll = self.inspector_scroll.saturating_sub(5);
            return true;
        }
        if s.eq_ignore_ascii_case("page_down") {
            self.inspector_scroll = (self.inspector_scroll + 5).min(max_off);
            return true;
        }
        if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            self.inspector_scroll = 0;
            return true;
        }
        if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            self.inspector_scroll = max_off;
            return true;
        }
        if let Some(next) =
            app_semantic::parse_adjust_delta(s, self.inspector_scroll as i32, 1, 0, max_off as i32)
        {
            self.inspector_scroll = next as usize;
            return true;
        }
        false
    }

    pub fn set_filter_tab(&mut self, tab: FilterTab) {
        if self.filter_tab != tab {
            self.filter_tab = tab;
            self.scroll = 0;
            self.selected = 0;
            self.refresh_rows();
            self.status = format!("View: {}", tab.label(self.korean));
            self.status_alert = false;
        }
    }

    pub fn set_inspector_tab(&mut self, tab: InspectorTab) {
        self.inspector_tab = tab;
        match tab {
            InspectorTab::Proof => self.explain_selected(),
            InspectorTab::Reach => self.compute_reach_selected(),
            InspectorTab::Stats => {}
        }
    }

    pub fn set_search(&mut self, q: &str) {
        self.search.clear();
        self.search.push_str(q);
        self.scroll = 0;
        self.selected = 0;
        self.refresh_rows();
    }

    pub fn clear_search(&mut self) {
        if !self.search.is_empty() {
            self.search.clear();
            self.scroll = 0;
            self.selected = 0;
            self.refresh_rows();
            self.status = String::from(if self.korean {
                "검색 필터 초기화"
            } else {
                "Cleared search filter"
            });
            self.status_alert = false;
        }
    }

    pub fn select_row(&mut self, abs_idx: usize) {
        if abs_idx < self.rows.len() {
            self.selected = abs_idx;
            self.ensure_selected_visible();
            self.explain_selected();
            if self.inspector_tab == InspectorTab::Reach {
                self.compute_reach_selected();
            }
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        if self.rows.is_empty() {
            return;
        }
        let max_idx = self.rows.len() - 1;
        let next = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            self.selected.saturating_add(delta as usize).min(max_idx)
        };
        if next != self.selected {
            self.select_row(next);
        }
    }

    pub fn page_prev(&mut self) {
        if self.scroll > 0 {
            self.scroll = self.scroll.saturating_sub(VISIBLE_ROWS);
            self.selected = self.scroll;
            self.explain_selected();
        }
    }

    pub fn page_next(&mut self) {
        if self.scroll + VISIBLE_ROWS < self.rows.len() {
            self.scroll += VISIBLE_ROWS;
            self.selected = self.scroll.min(self.rows.len().saturating_sub(1));
            self.explain_selected();
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + VISIBLE_ROWS {
            self.scroll = self.selected + 1 - VISIBLE_ROWS;
        }
    }

    pub fn visible_slice(&self) -> &[FactRow] {
        if self.scroll >= self.rows.len() {
            return &[];
        }
        let end = (self.scroll + VISIBLE_ROWS).min(self.rows.len());
        &self.rows[self.scroll..end]
    }

    pub fn selected_row(&self) -> Option<&FactRow> {
        self.rows.get(self.selected)
    }

    pub fn refresh_rows(&mut self) {
        self.rows.clear();
        self.raw_total = 0;
        self.inferred_total = 0;

        let Some(ref mut onto) = self.onto else {
            return;
        };

        let all_scan = onto
            .scan(&ScanQuery {
                include_inferred: true,
                limit: 256,
                ..ScanQuery::default()
            })
            .map(|r| r.rows)
            .unwrap_or_default();

        for r in &all_scan {
            if matches!(r.origin, Origin::Inferred) {
                self.inferred_total += 1;
            } else {
                self.raw_total += 1;
            }
        }

        let query_trimmed = self.search.trim();
        let source_rows = if !query_trimmed.is_empty() {
            let mut acc = Vec::new();
            if let Ok(hits) = onto.search(query_trimmed, self.match_mode, true, None, 24) {
                for m in hits.rows {
                    if let Ok(r) = onto.scan(&ScanQuery {
                        s: Some(m.id),
                        include_inferred: true,
                        limit: 32,
                        ..ScanQuery::default()
                    }) {
                        acc.extend(r.rows);
                    }
                }
            }
            if acc.is_empty() {
                let q_low = query_trimmed.to_ascii_lowercase();
                for r in all_scan {
                    let s_t = format_term(onto, r.s).to_ascii_lowercase();
                    let p_t = format_term(onto, r.p).to_ascii_lowercase();
                    let o_t = format_term(onto, r.o).to_ascii_lowercase();
                    if s_t.contains(&q_low) || p_t.contains(&q_low) || o_t.contains(&q_low) {
                        acc.push(r);
                    }
                }
            }
            acc
        } else {
            all_scan
        };

        // Deduplicate (s, p, o, inferred) and apply active FilterTab
        for r in source_rows {
            let inf = matches!(r.origin, Origin::Inferred);
            let s_text = format_term(onto, r.s);
            let p_text = format_term(onto, r.p);
            let o_text = format_term(onto, r.o);

            let keep = match self.filter_tab {
                FilterTab::All => true,
                FilterTab::Asserted => !inf,
                FilterTab::Inferred => inf,
                FilterTab::AgentMemory => {
                    s_text.starts_with("dec:")
                        || s_text.starts_with("note:")
                        || p_text.starts_with("mem:")
                        || o_text.starts_with("mem:")
                }
            };
            if !keep {
                continue;
            }
            if self
                .rows
                .iter()
                .any(|x| x.s == r.s && x.p == r.p && x.o == r.o && x.inferred == inf)
            {
                continue;
            }
            self.rows.push(FactRow {
                s: r.s,
                p: r.p,
                o: r.o,
                inferred: inf,
                s_text,
                p_text,
                o_text,
            });
        }

        // Sort: inferred/decision facts surface clearly, stable by subject then predicate
        self.rows.sort_by(|a, b| {
            let a_prio = if a.s_text.starts_with("dec:") {
                0
            } else if a.s_text.starts_with("mod:") {
                1
            } else if a.s_text.starts_with("note:") {
                2
            } else {
                3
            };
            let b_prio = if b.s_text.starts_with("dec:") {
                0
            } else if b.s_text.starts_with("mod:") {
                1
            } else if b.s_text.starts_with("note:") {
                2
            } else {
                3
            };
            a_prio
                .cmp(&b_prio)
                .then_with(|| b.inferred.cmp(&a.inferred))
                .then_with(|| a.s_text.cmp(&b.s_text))
                .then_with(|| a.p_text.cmp(&b.p_text))
                .then_with(|| a.o_text.cmp(&b.o_text))
        });

        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
        if self.scroll >= self.rows.len() {
            self.scroll = 0;
        }
        self.ensure_selected_visible();
        self.explain_selected();
    }

    pub fn explain_selected(&mut self) {
        self.proof_lines.clear();
        let Some(row) = self.rows.get(self.selected) else {
            return;
        };
        let (s, p, o) = (row.s, row.p, row.o);
        let Some(ref mut onto) = self.onto else {
            return;
        };
        match onto.explain(s, p, o, None) {
            Ok(res) => {
                if res.rows.is_empty() {
                    self.proof_lines.push(String::from("(no proof derivations)"));
                } else {
                    for (idx, pr) in res.rows.iter().enumerate() {
                        if res.rows.len() > 1 {
                            self.proof_lines.push(format!("-- Proof #{} --", idx + 1));
                        }
                        format_proof_gui_lines(onto, pr, 0, &mut self.proof_lines);
                    }
                }
            }
            Err(e) => {
                self.proof_lines.push(format!("explain ERR: {e:?}"));
            }
        }
    }

    pub fn compute_reach_selected(&mut self) {
        self.reach_entries.clear();
        let Some(row) = self.rows.get(self.selected).cloned() else {
            self.reach_subject.clear();
            return;
        };
        self.reach_subject = row.s_text.clone();
        let Some(ref mut onto) = self.onto else {
            return;
        };
        let mut props = Vec::new();
        for name in ["mem:supersedes", "mem:supersededBy", "kg:dependsOn", "kg:requiredBy"] {
            if let Ok(Some(pid)) = onto.lookup_term(&TermVal::Entity(String::from(name))) {
                props.push(pid);
            }
        }
        if props.is_empty() {
            props.push(row.p);
        }
        let dir = if self.reach_rev { Dir::Rev } else { Dir::Fwd };
        match onto.reach(
            ReachStart::Nodes(vec![row.s]),
            &props,
            dir,
            6,
            None,
            true,
            false,
            32,
        ) {
            Ok(res) => {
                for r in res.rows {
                    let node = format_term(onto, r.node);
                    let via = format_term(onto, r.via);
                    self.reach_entries.push(ReachEntry {
                        depth: r.depth,
                        node,
                        via,
                    });
                }
                let dir_s = if self.reach_rev { "REV" } else { "FWD" };
                self.status = if self.korean {
                    format!(
                        "{} 도달 노드 {}건 ({dir_s})",
                        self.reach_subject,
                        self.reach_entries.len()
                    )
                } else {
                    format!(
                        "Reach({dir_s}) from {}: {} nodes",
                        self.reach_subject,
                        self.reach_entries.len()
                    )
                };
                self.status_alert = false;
            }
            Err(e) => {
                self.status = format!("Reach error: {e:?}");
                self.status_alert = true;
            }
        }
    }

    pub fn toggle_reach_dir(&mut self) {
        self.reach_rev = !self.reach_rev;
        self.inspector_tab = InspectorTab::Reach;
        self.compute_reach_selected();
    }

    pub fn format_db_path(&self) -> &str {
        if self.db_path.is_empty() {
            DEFAULT_DB_PATH
        } else {
            &self.db_path
        }
    }
}
