//! Embedded crash-safe `fmonto` v1.0 (`.FM0/.FM1` CRC32C) persistence, checkpointing,
//! branch forking (`herd:forkedFrom` transitive ontology!), and full interactive controller
//! for `AgentHerd`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use fmonto::env::{Config, Env, StoreStats};
use fmonto_onto::{
    Fact, OntoOp, OntoStore, ScanQuery, TermVal, C_ACYCLIC, C_CLASS, C_TRANSITIVE, GRAPH_SCHEMA,
    P_INVERSE_OF, P_LABEL, P_TYPE,
};

use crate::model::{
    format_commit_short, AgentLane, AgentRole, CheckpointMeta, DagTask, LaneState, ModelProfile,
    SwarmState, TaskStatus, WorkspaceTab, DEFAULT_BUNDLE_PATH, MAX_LANES, MAX_TASKS,
};
use crate::os_bridge::OsBridge;

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub struct HerdController<E: Env + Clone> {
    pub korean: bool,
    pub db_path: String,
    env: E,
    pub onto: Option<OntoStore<E>>,
    pub swarm: SwarmState,
    pub active_tab: WorkspaceTab,
    pub selected_lane: usize,
    pub selected_task: usize,
    pub selected_diff_file: usize,
    pub selected_diff_line: usize,
    pub selected_cp: usize,
    pub input_text: String,
    pub input_focused: bool,
    pub bus_target_idx: usize,
    pub bus_topic_idx: usize,
    pub last_verify_ok: Option<bool>,
    pub last_verified_blocks: u32,
    pub status: String,
    pub status_alert: bool,
    pub sem_log: SemanticLogger,
}

pub const BUS_TOPICS: [&str; 5] = [
    "task.delegate",
    "hitl.approve",
    "review.feedback",
    "harness.checkpoint",
    "harness.snapshot.save",
];

impl<E: Env + Clone> HerdController<E> {
    pub fn new(env: E, db_path: &str, korean: bool) -> Self {
        let mut c = Self {
            korean,
            db_path: String::from(db_path),
            env,
            onto: None,
            swarm: SwarmState::showcase(),
            active_tab: WorkspaceTab::Cockpit,
            selected_lane: 2, // Start focused on active Coder-A lane (or HITL lane)
            selected_task: 2,
            selected_diff_file: 0,
            selected_diff_line: 3, // Highlight annotated line in os_bridge.rs
            selected_cp: 0,
            input_text: String::new(),
            input_focused: false,
            bus_target_idx: 0,
            bus_topic_idx: 0,
            last_verify_ok: None,
            last_verified_blocks: 0,
            status: String::new(),
            status_alert: false,
            sem_log: SemanticLogger::new("agentherd"),
        };
        c.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "agentherd",
            &format!("db={db_path} lanes={}", c.swarm.lanes.len()),
        );
        c.open_or_init_store();
        c
    }

    fn cfg() -> Config {
        Config {
            log_bytes: 512 * 1024,
            ..Config::default()
        }
    }

    fn intern_durable(
        onto: &mut OntoStore<E>,
        val: TermVal,
        g: u64,
        line: i64,
    ) -> Result<u64, String> {
        for _ in 0..8 {
            match onto.intern_term(val.clone(), g, line) {
                Ok(id) => return Ok(id),
                Err(fmonto_onto::OntoError::Store(fmonto::Error::Wait)) => {
                    let _ = onto.store_mut().flush_background();
                }
                Err(e) => return Err(format!("{e:?}")),
            }
        }
        let _ = onto.store_mut().flush_background();
        onto.intern_term(val, g, line).map_err(|e| format!("{e:?}"))
    }

    /// Commits ontology ops with automatic `fmonto` background log compaction if the
    /// log reaches watermark (`Error::Wait`), guaranteeing unlimited sequential checkpoints.
    fn commit_durable(
        onto: &mut OntoStore<E>,
        ops: &[OntoOp],
        tag: &[u8],
    ) -> Result<fmonto_onto::CommitReport, String> {
        for _ in 0..8 {
            match onto.commit(ops, tag) {
                Ok(rep) => {
                    let _ = onto.store_mut().flush_background();
                    return Ok(rep);
                }
                Err(fmonto_onto::OntoError::Store(fmonto::Error::Wait)) => {
                    let _ = onto.store_mut().flush_background();
                }
                Err(e) => return Err(format!("{e:?}")),
            }
        }
        let _ = onto.store_mut().flush_background();
        onto.commit(ops, tag).map_err(|e| format!("{e:?}"))
    }

    pub fn close_store(&mut self) {
        if let Some(mut o) = self.onto.take() {
            let _ = o.store_mut().close();
        }
    }

    pub fn stats(&self) -> Option<StoreStats> {
        self.onto.as_ref().map(|o| o.store().stats())
    }

    fn init_herd_schema(onto: &mut OntoStore<E>) -> Result<u64, String> {
        let c_cp = onto.intern_term(TermVal::Entity("herd:Checkpoint".into()), 0, 0).map_err(|e| format!("{e:?}"))?;
        let p_fork = onto.intern_term(TermVal::Entity("herd:forkedFrom".into()), 0, 0).map_err(|e| format!("{e:?}"))?;
        let p_child = onto.intern_term(TermVal::Entity("herd:hasFork".into()), 0, 0).map_err(|e| format!("{e:?}"))?;
        let rep = onto
            .commit(
                &[
                    OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_cp, P_TYPE, C_CLASS)),
                    OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_fork, P_TYPE, C_TRANSITIVE)),
                    OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_fork, P_TYPE, C_ACYCLIC)),
                    OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_child, P_INVERSE_OF, p_fork)),
                ],
                b"herd:schema",
            )
            .map_err(|e| format!("{e:?}"))?;
        Ok(rep.commit_no)
    }

    fn persist_active_head(&mut self, cp_id: &str) {
        let Some(ref mut onto) = self.onto else { return };
        let Ok(g_head) = Self::intern_durable(onto, TermVal::Entity("herd:head".into()), 0, 0) else { return };
        let Ok(s_head) = Self::intern_durable(onto, TermVal::Entity("herd:State".into()), 0, 0) else { return };
        let Ok(p_head) = Self::intern_durable(onto, TermVal::Entity("herd:activeHead".into()), 0, 0) else { return };
        let Ok(o_cp) = Self::intern_durable(onto, TermVal::Entity(String::from(cp_id)), 0, 0) else { return };
        let _ = Self::commit_durable(
            onto,
            &[OntoOp::ReplaceGraph {
                g: g_head,
                facts: vec![Fact::live(g_head, s_head, p_head, o_cp)],
            }],
            b"herd:head",
        );
    }

    fn load_active_head(&mut self) -> Option<String> {
        let onto = self.onto.as_mut()?;
        let s_head = onto.lookup_term(&TermVal::Entity("herd:State".into())).ok()??;
        let p_head = onto.lookup_term(&TermVal::Entity("herd:activeHead".into())).ok()??;
        let sc = onto
            .scan(&ScanQuery {
                s: Some(s_head),
                p: Some(p_head),
                include_inferred: false,
                limit: 4,
                ..ScanQuery::default()
            })
            .ok()?;
        let row = sc.rows.first()?;
        match onto.get_term(row.o).ok()??.val {
            TermVal::Entity(s) => Some(s),
            _ => None,
        }
    }

    /// Opens existing `.FM0/.FM1` store and restores the active HEAD checkpoint if present,
    /// otherwise creates a fresh v1.0 store and commits initial showcase checkpoints.
    pub fn open_or_init_store(&mut self) {
        self.close_store();
        match OntoStore::open(self.env.clone(), Self::cfg()) {
            Ok(o) => {
                self.onto = Some(o);
                self.load_checkpoints_from_store();
                let target_id = self
                    .load_active_head()
                    .or_else(|| self.swarm.checkpoints.last().map(|c| c.id.clone()));
                if let Some(tid) = target_id {
                    let found_idx = self.swarm.checkpoints.iter().position(|c| c.id == tid);
                    let _ = self.restore_checkpoint_by_id(&tid);
                    self.selected_cp = found_idx.unwrap_or_else(|| self.swarm.checkpoints.len().saturating_sub(1));
                    let cp_name = self
                        .swarm
                        .checkpoints
                        .get(self.selected_cp)
                        .map(|c| c.name.clone())
                        .unwrap_or(tid);
                    self.status = if self.korean {
                        format!("fmonto v1.0 체크포인트 '{cp_name}' 자동 복원 완료")
                    } else {
                        format!("Restored active fmonto checkpoint '{cp_name}'")
                    };
                    self.status_alert = false;
                    self.sem_log.log_file(
                        now_ms(),
                        LogActor::App,
                        "tm.open_restore",
                        &self.db_path,
                        &cp_name,
                    );
                } else {
                    self.seed_initial_checkpoints();
                }
            }
            Err(_) => match OntoStore::create(self.env.clone(), Self::cfg()) {
                Ok(mut o) => {
                    let _ = Self::init_herd_schema(&mut o);
                    self.onto = Some(o);
                    self.seed_initial_checkpoints();
                }
                Err(e) => {
                    self.status = format!("fmonto init error: {e:?}");
                    self.status_alert = true;
                    self.sem_log.log_error(
                        now_ms(),
                        0,
                        "tm.init",
                        &self.db_path,
                        &format!("{e:?}"),
                    );
                }
            },
        }
    }

    fn seed_initial_checkpoints(&mut self) {
        let _ = self.save_checkpoint("plan-locked", "Stage 0 plan & ABI frozen; Stage 1 active");
        self.status = if self.korean {
            String::from("AgentHerd 준비 완료 — fmonto v1.0 정전 안전 저장소 활성")
        } else {
            String::from("AgentHerd ready — fmonto v1.0 crash-safe store active")
        };
        self.status_alert = false;
    }

    pub fn reopen_store(&mut self) {
        self.open_or_init_store();
    }

    /// Commits a crash-safe named checkpoint into embedded `fmonto` v1.0 (`.FM0/.FM1`).
    pub fn save_checkpoint(&mut self, name: &str, note: &str) -> Result<String, String> {
        let clean_name: String = name
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .take(32)
            .collect();
        let cp_name = if clean_name.is_empty() {
            format!("cp-{:02}", self.swarm.next_cp_seq)
        } else {
            clean_name
        };
        let cp_id = format!("cp:{:02}-{cp_name}", self.swarm.next_cp_seq);
        let parent_id = self.swarm.active_checkpoint.clone();
        self.swarm.next_cp_seq = self.swarm.next_cp_seq.saturating_add(1);
        self.swarm.active_checkpoint = cp_id.clone();

        let snap_payload = self.swarm.encode_snapshot();
        let meta_line = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            cp_name,
            self.swarm.active_branch,
            parent_id,
            self.swarm.lanes.len(),
            self.swarm.done_task_count(),
            self.swarm.tasks.len(),
            self.swarm.total_tokens(),
            note.replace('|', " "),
        );

        let commit_no = if let Some(ref mut onto) = self.onto {
            let commit_res: Result<u64, String> = (|| {
                let g = Self::intern_durable(onto, TermVal::Entity(format!("herd:{}", self.swarm.active_branch)), 0, 0)?;
                let cp_ent = Self::intern_durable(onto, TermVal::Entity(cp_id.clone()), g, 1)?;
                let c_cp = Self::intern_durable(onto, TermVal::Entity("herd:Checkpoint".into()), 0, 0)?;
                let p_meta = Self::intern_durable(onto, TermVal::Entity("herd:meta".into()), 0, 0)?;
                let p_chunk = Self::intern_durable(onto, TermVal::Entity("herd:snapChunk".into()), 0, 0)?;
                let p_fork = Self::intern_durable(onto, TermVal::Entity("herd:forkedFrom".into()), 0, 0)?;
                let t_lbl = Self::intern_durable(onto, TermVal::Str(cp_name.clone()), 0, 0)?;
                let t_meta = Self::intern_durable(onto, TermVal::Str(meta_line), 0, 0)?;

                let mut ops = vec![
                    OntoOp::Assert(Fact::live(g, cp_ent, P_TYPE, c_cp)),
                    OntoOp::Assert(Fact::live(g, cp_ent, P_LABEL, t_lbl)),
                    OntoOp::Assert(Fact::live(g, cp_ent, p_meta, t_meta)),
                ];
                // Split snapshot payload into UTF-8-safe <= 480-byte chunks (strictly under fmonto MAX_KEY=1024)
                let mut chunk_idx: i64 = 0;
                let mut cur = String::new();
                for ch in snap_payload.chars() {
                    if cur.len() + ch.len_utf8() > 480 {
                        let t_c = Self::intern_durable(onto, TermVal::Str(core::mem::take(&mut cur)), 0, 0)?;
                        let mut fact = Fact::live(g, cp_ent, p_chunk, t_c);
                        fact.key.detail = chunk_idx;
                        ops.push(OntoOp::Assert(fact));
                        chunk_idx += 1;
                    }
                    cur.push(ch);
                }
                if !cur.is_empty() {
                    let t_c = Self::intern_durable(onto, TermVal::Str(cur), 0, 0)?;
                    let mut fact = Fact::live(g, cp_ent, p_chunk, t_c);
                    fact.key.detail = chunk_idx;
                    ops.push(OntoOp::Assert(fact));
                }
                if !parent_id.is_empty() && parent_id != cp_id {
                    if let Ok(Some(parent_term)) = onto.lookup_term(&TermVal::Entity(parent_id.clone())) {
                        ops.push(OntoOp::Assert(Fact::live(g, cp_ent, p_fork, parent_term)));
                    }
                }
                let rep = Self::commit_durable(onto, &ops, b"herd:checkpoint")?;
                Ok(rep.commit_no)
            })();
            match commit_res {
                Ok(cno) => cno,
                Err(e) => {
                    self.sem_log.log_error(now_ms(), 0, "tm.save", &cp_name, &e);
                    return Err(e);
                }
            }
        } else {
            0
        };

        self.swarm.checkpoints.push(CheckpointMeta {
            id: cp_id.clone(),
            name: cp_name.clone(),
            branch: self.swarm.active_branch.clone(),
            parent_id,
            commit_no,
            lane_count: self.swarm.lanes.len(),
            done_tasks: self.swarm.done_task_count(),
            total_tasks: self.swarm.tasks.len(),
            total_tokens: self.swarm.total_tokens(),
            note: String::from(note),
            tier2_fmsave_ref: String::new(),
        });
        self.persist_active_head(&cp_id);
        self.selected_cp = self.swarm.checkpoints.len().saturating_sub(1);
        self.status = if self.korean {
            format!("체크포인트 '{cp_name}' 저장 완료 ({})", format_commit_short(commit_no))
        } else {
            format!("Saved checkpoint '{cp_name}' ({})", format_commit_short(commit_no))
        };
        self.status_alert = false;
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "tm.save",
            &cp_id,
            &format!("branch={} commit={commit_no}", self.swarm.active_branch),
        );
        Ok(cp_id)
    }

    pub fn load_checkpoints_from_store(&mut self) {
        self.swarm.checkpoints.clear();
        let Some(ref mut onto) = self.onto else { return };
        let Ok(Some(p_meta)) = onto.lookup_term(&TermVal::Entity("herd:meta".into())) else { return };
        let Ok(scan) = onto.scan(&ScanQuery {
            p: Some(p_meta),
            include_inferred: false,
            limit: 64,
            ..ScanQuery::default()
        }) else {
            return;
        };
        let commit_no = onto.store().stats().last_commit;
        for row in scan.rows {
            let id = match onto.get_term(row.s).ok().flatten() {
                Some(m) => match m.val {
                    TermVal::Entity(s) => s,
                    _ => continue,
                },
                None => continue,
            };
            let meta_s = match onto.get_term(row.o).ok().flatten() {
                Some(m) => match m.val {
                    TermVal::Str(s) => s,
                    _ => continue,
                },
                None => continue,
            };
            let p: Vec<&str> = meta_s.split('|').collect();
            if p.len() >= 8 {
                self.swarm.checkpoints.push(CheckpointMeta {
                    id,
                    name: String::from(p[0]),
                    branch: String::from(p[1]),
                    parent_id: String::from(p[2]),
                    commit_no,
                    lane_count: p[3].parse().unwrap_or(0),
                    done_tasks: p[4].parse().unwrap_or(0),
                    total_tasks: p[5].parse().unwrap_or(0),
                    total_tokens: p[6].parse().unwrap_or(0),
                    note: String::from(p[7]),
                    tier2_fmsave_ref: String::new(),
                });
            }
        }
        self.swarm.checkpoints.sort_by(|a, b| a.id.cmp(&b.id));
        if let Ok(Some(p_fm)) = onto.lookup_term(&TermVal::Entity("herd:fmsaveRef".into())) {
            if let Ok(fm_scan) = onto.scan(&ScanQuery {
                p: Some(p_fm),
                include_inferred: false,
                limit: 64,
                ..ScanQuery::default()
            }) {
                for row in fm_scan.rows {
                    let s_id = match onto.get_term(row.s).ok().flatten().map(|m| m.val) {
                        Some(TermVal::Entity(s)) => s,
                        _ => continue,
                    };
                    let ref_s = match onto.get_term(row.o).ok().flatten().map(|m| m.val) {
                        Some(TermVal::Str(s)) => s,
                        _ => continue,
                    };
                    if let Some(cp) = self.swarm.checkpoints.iter_mut().find(|c| c.id == s_id) {
                        cp.tier2_fmsave_ref = ref_s;
                    }
                }
            }
        }
        let max_seq = self
            .swarm
            .checkpoints
            .iter()
            .filter_map(|c| c.id.strip_prefix("cp:"))
            .filter_map(|s| s.split('-').next())
            .filter_map(|n| n.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        self.swarm.next_cp_seq = self.swarm.next_cp_seq.max(max_seq + 1);
    }

    /// Restores the entire swarm state from a persisted `fmonto` checkpoint ID or name.
    pub fn restore_checkpoint_by_id(&mut self, query: &str) -> Result<(), String> {
        let Some(target) = self
            .swarm
            .checkpoints
            .iter()
            .find(|c| c.id == query || c.name == query)
            .cloned()
        else {
            let err = format!("checkpoint not found: {query}");
            self.sem_log.log_error(now_ms(), 0, "tm.restore", query, &err);
            return Err(err);
        };

        let snap_res: Result<String, String> = (|| {
            let onto = self.onto.as_mut().ok_or("store closed")?;
            let cp_ent = onto
                .lookup_term(&TermVal::Entity(target.id.clone()))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("checkpoint entity missing")?;
            let p_chunk = onto
                .lookup_term(&TermVal::Entity("herd:snapChunk".into()))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("snapChunk predicate missing")?;
            let sc = onto
                .scan(&ScanQuery {
                    s: Some(cp_ent),
                    p: Some(p_chunk),
                    include_inferred: false,
                    limit: 256,
                    ..ScanQuery::default()
                })
                .map_err(|e| format!("{e:?}"))?;
            if sc.rows.is_empty() {
                return Err(String::from("snapshot chunks missing"));
            }
            let mut chunks: Vec<(i64, String)> = Vec::with_capacity(sc.rows.len());
            for row in sc.rows {
                if let Some(m) = onto.get_term(row.o).map_err(|e| format!("{e:?}"))? {
                    if let TermVal::Str(s) = m.val {
                        chunks.push((row.detail, s));
                    }
                }
            }
            chunks.sort_by_key(|(idx, _)| *idx);
            let mut joined = String::new();
            for (_, part) in chunks {
                joined.push_str(&part);
            }
            Ok(joined)
        })();
        let snap_raw = match snap_res {
            Ok(s) => s,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "tm.restore", &target.id, &e);
                return Err(e);
            }
        };

        let saved_cps = self.swarm.checkpoints.clone();
        let next_seq = self.swarm.next_cp_seq;
        let mut restored = match SwarmState::decode_snapshot(&snap_raw, saved_cps) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "tm.restore", &target.id, &e);
                return Err(e);
            }
        };
        restored.next_cp_seq = next_seq.max(restored.next_cp_seq);
        restored.active_checkpoint = target.id.clone();
        self.swarm = restored;
        self.persist_active_head(&target.id);
        self.clamp_selections();
        self.status = if self.korean {
            format!("체크포인트 '{}' (branch={}) 복원 완료", target.name, target.branch)
        } else {
            format!("Restored checkpoint '{}' (branch={})", target.name, target.branch)
        };
        self.status_alert = false;
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "tm.restore",
            &target.id,
            &format!("branch={}", target.branch),
        );
        Ok(())
    }

    pub fn restore_selected_checkpoint(&mut self) {
        if let Some(cp) = self.swarm.checkpoints.get(self.selected_cp).cloned() {
            if let Err(e) = self.restore_checkpoint_by_id(&cp.id) {
                self.status = format!("Restore failed: {e}");
                self.status_alert = true;
            }
        } else {
            self.status = String::from("No checkpoint selected");
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "tm.restore", "none", "no checkpoint selected");
        }
    }

    /// Forks an independent experiment branch from the selected checkpoint (recording
    /// `herd:forkedFrom` transitive lineage in `fmonto`).
    pub fn fork_from_selected(&mut self, custom_branch: Option<&str>) -> Result<String, String> {
        let Some(src) = self.swarm.checkpoints.get(self.selected_cp).cloned() else {
            let err = String::from("no checkpoint selected");
            self.sem_log.log_error(now_ms(), 0, "tm.fork", custom_branch.unwrap_or("auto"), &err);
            return Err(err);
        };
        self.restore_checkpoint_by_id(&src.id)?;
        let branch_name = match custom_branch {
            Some(b) if !b.trim().is_empty() => String::from(b.trim()),
            _ => format!("fork-{}", self.swarm.next_cp_seq),
        };
        self.swarm.active_branch = branch_name.clone();
        let cp_name = format!("{branch_name}-init");
        let note = format!("Forked from {} ({})", src.name, src.branch);
        let id = self.save_checkpoint(&cp_name, &note)?;
        self.swarm.push_bus_message(
            "agentherd",
            "all",
            "harness.fork",
            format!("Forked branch '{branch_name}' from {}", src.name),
            false,
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "tm.fork",
            &branch_name,
            &format!("from={} cp={id}", src.name),
        );
        Ok(id)
    }

    pub fn verify_store(&mut self) -> bool {
        let Some(ref mut onto) = self.onto else {
            self.status = String::from("Store not open");
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "tm.verify", &self.db_path, "store not open");
            return false;
        };
        let rep = onto.store_mut().verify_all_blocks();
        self.last_verify_ok = Some(rep.intact);
        self.last_verified_blocks = rep.blocks_checked;
        if rep.intact {
            self.status = if self.korean {
                format!("CRC32C 무결성 검증 통과 (블록 {}개)", rep.blocks_checked)
            } else {
                format!("VERIFY OK — CRC32C intact ({} blocks)", rep.blocks_checked)
            };
            self.status_alert = false;
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "tm.verify",
                &self.db_path,
                &format!("ok blocks={}", rep.blocks_checked),
            );
            true
        } else {
            self.status = format!("VERIFY FAILED: {}", rep.why);
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "tm.verify", &self.db_path, &rep.why);
            false
        }
    }

    pub fn export_bundle(&mut self, bridge: &mut dyn OsBridge, path: Option<&str>) -> Result<usize, String> {
        let target = path.unwrap_or(DEFAULT_BUNDLE_PATH);
        let snap = self.swarm.encode_snapshot();
        if let Err(e) = bridge.write_file(target, snap.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "tm.export", target, &e);
            return Err(e);
        }
        self.status = if self.korean {
            format!("번들 내보내기 완료 ({} B -> {target})", snap.len())
        } else {
            format!("Exported swarm bundle ({} B -> {target})", snap.len())
        };
        self.status_alert = false;
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "tm.export",
            target,
            &format!("{}B", snap.len()),
        );
        Ok(snap.len())
    }

    pub fn import_bundle(&mut self, bridge: &dyn OsBridge, path: Option<&str>) -> Result<(), String> {
        let target = path.unwrap_or(DEFAULT_BUNDLE_PATH);
        let raw = match bridge.read_file(target) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "tm.import", target, &e);
                return Err(e);
            }
        };
        let saved_cps = self.swarm.checkpoints.clone();
        let restored = match SwarmState::decode_snapshot(&raw, saved_cps) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "tm.import", target, &e);
                return Err(e);
            }
        };
        self.swarm = restored;
        self.clamp_selections();
        let _ = self.save_checkpoint("imported-bundle", &format!("Imported from {target}"));
        self.status = if self.korean {
            format!("번들 가져오기 및 복원 완료 ({target})")
        } else {
            format!("Imported & restored bundle from {target}")
        };
        self.status_alert = false;
        self.sem_log.log_file(now_ms(), LogActor::App, "tm.import", target, "restored");
        Ok(())
    }

    // === Cockpit / Herdr Lane Actions ===

    pub fn spawn_lane(&mut self, name_opt: Option<&str>, role: AgentRole, profile: ModelProfile) -> Result<String, String> {
        if self.swarm.lanes.len() >= MAX_LANES {
            self.status = format!("Max {MAX_LANES} parallel lanes reached");
            self.status_alert = true;
            self.sem_log.log_error(
                now_ms(),
                0,
                "lane.spawn",
                name_opt.unwrap_or("auto"),
                &self.status,
            );
            return Err(self.status.clone());
        }
        let n = self.swarm.next_lane_num;
        self.swarm.next_lane_num = n.saturating_add(1);
        let id = format!("w{n}:p1");
        let name = match name_opt {
            Some(s) if !s.trim().is_empty() => String::from(s.trim()),
            _ => format!("{}-{n}", role.name()),
        };
        let wt = format!("wt/{}-{}", role.name().to_ascii_lowercase(), n);
        let mut lane = AgentLane {
            id: id.clone(),
            name: name.clone(),
            role,
            profile,
            worktree: wt.clone(),
            state: LaneState::Idle,
            current_task: String::from("Ready for assignment"),
            hitl_reason: String::new(),
            tokens_in: 0,
            tokens_out: 0,
            turns: 0,
            max_turns: 16,
            loop_strikes: 0,
            terminal_lines: Vec::new(),
        };
        lane.push_log(format!("[fmmux {id}] spawned {} ({}) in {wt}", name, profile.profile_id()));
        self.swarm.lanes.push(lane);
        self.selected_lane = self.swarm.lanes.len() - 1;
        self.swarm.push_bus_message(
            "agentherd",
            id.clone(),
            "lane.spawn",
            format!("Spawned {name} profile={} wt={wt}", profile.profile_id()),
            false,
        );
        self.status = if self.korean {
            format!("워커 레인 '{name}' ({id}) 생성 완료")
        } else {
            format!("Spawned worker lane '{name}' ({id})")
        };
        self.status_alert = false;
        self.sem_log.log_cmd(
            now_ms(),
            LogActor::App,
            0,
            "lane.spawn",
            &id,
            &format!("{name} {}", profile.profile_id()),
        );
        Ok(id)
    }

    pub fn remove_selected_lane(&mut self) {
        if self.swarm.lanes.len() <= 1 {
            self.status = String::from("Cannot remove last remaining lane");
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "lane.kill", "last", &self.status);
            return;
        }
        if self.selected_lane < self.swarm.lanes.len() {
            let removed = self.swarm.lanes.remove(self.selected_lane);
            self.clamp_selections();
            self.swarm.push_bus_message(
                "agentherd",
                "all",
                "lane.kill",
                format!("Closed lane {} ({})", removed.id, removed.name),
                false,
            );
            self.status = if self.korean {
                format!("레인 {} ({}) 종료됨", removed.id, removed.name)
            } else {
                format!("Terminated lane {} ({})", removed.id, removed.name)
            };
            self.status_alert = false;
            self.sem_log.log_cmd(
                now_ms(),
                LogActor::App,
                0,
                "lane.kill",
                &removed.id,
                &removed.name,
            );
        }
    }

    pub fn approve_selected_hitl(&mut self, bridge: &mut dyn OsBridge) {
        let Some(lane) = self.swarm.lanes.get_mut(self.selected_lane) else { return };
        let lane_id = lane.id.clone();
        let name = lane.name.clone();
        if lane.state != LaneState::Blocked {
            self.status = format!("Lane {name} is not HITL-blocked");
            self.status_alert = false;
            self.sem_log.log_state(now_ms(), "lane.approve", &lane_id, "not blocked");
            return;
        }
        lane.state = LaneState::Working;
        lane.hitl_reason.clear();
        lane.loop_strikes = 0;
        lane.push_log("[HITL APPROVED] Human operator granted permission -> resuming turn");

        for t in &mut self.swarm.tasks {
            if t.lane_id == lane_id && t.status == TaskStatus::Blocked {
                t.status = TaskStatus::Running;
            }
        }
        let res = bridge.bus_send(&lane_id, "hitl.approved", "operator approved execution");
        self.swarm.push_bus_message(
            "operator",
            lane_id.clone(),
            "hitl.approved",
            format!("Approved {name} to resume"),
            res.exit_code == 0,
        );
        self.status = if self.korean {
            format!("HITL 승인 완료 — {name} 작업 재개")
        } else {
            format!("HITL approved — {name} resumed (WORKING)")
        };
        self.status_alert = false;
        self.sem_log.log_cmd(
            now_ms(),
            LogActor::App,
            0,
            "lane.approve",
            &lane_id,
            &format!("resumed {name}"),
        );
    }

    pub fn ack_selected_done(&mut self) {
        let Some(lane) = self.swarm.lanes.get_mut(self.selected_lane) else { return };
        let lane_id = lane.id.clone();
        let name = lane.name.clone();
        let next_state;
        match lane.state {
            LaneState::Done => {
                lane.state = LaneState::Idle;
                next_state = "idle";
                lane.push_log("[ack] Completion reviewed -> IDLE (ready for next prompt)");
                self.status = if self.korean {
                    format!("{name} 완료 확인 -> 대기(IDLE)")
                } else {
                    format!("Acknowledged {name} -> IDLE")
                };
            }
            LaneState::Working => {
                lane.state = LaneState::Done;
                next_state = "done";
                lane.push_log("[turn] Turn finished -> DONE (awaiting review)");
                self.status = format!("{name} marked DONE");
            }
            LaneState::Idle => {
                lane.state = LaneState::Working;
                next_state = "working";
                lane.push_log("[wake] Lane activated -> WORKING");
                self.status = format!("{name} activated -> WORKING");
            }
            LaneState::Blocked => {
                next_state = "blocked";
                self.status = format!("{name} is HITL-blocked — use Approve HITL");
            }
        }
        self.status_alert = false;
        self.sem_log.log_state(now_ms(), "lane.ack", &lane_id, next_state);
    }

    pub fn cycle_selected_profile(&mut self) {
        let Some(lane) = self.swarm.lanes.get_mut(self.selected_lane) else { return };
        let lane_id = lane.id.clone();
        lane.profile = lane.profile.cycle();
        let pid = lane.profile.profile_id();
        let name = lane.name.clone();
        lane.push_log(format!("[router] Switched X-FMOS-Profile -> {pid} (zero-secret)"));
        self.status = format!("{name} model route -> {pid}");
        self.status_alert = false;
        self.sem_log.log_state(now_ms(), "lane.model", &lane_id, pid);
    }

    pub fn send_prompt_to_selected(&mut self, bridge: &mut dyn OsBridge, prompt_override: Option<&str>) {
        let text = match prompt_override {
            Some(p) if !p.trim().is_empty() => String::from(p.trim()),
            _ if !self.input_text.trim().is_empty() => String::from(self.input_text.trim()),
            _ => String::from("Run cargo check and report status"),
        };
        let Some(lane) = self.swarm.lanes.get_mut(self.selected_lane) else { return };
        let lane_id = lane.id.clone();
        let name = lane.name.clone();
        let prof = lane.profile.profile_id();

        // Optional real shell command execution if prefixed with `!`
        if let Some(shell_cmd) = text.strip_prefix('!') {
            let trimmed_cmd = shell_cmd.trim();
            let res = bridge.run_shell(trimmed_cmd);
            lane.push_log(format!("$ {trimmed_cmd}"));
            for ln in res.output.lines().take(5) {
                lane.push_log(String::from(ln));
            }
            lane.push_log(format!("[exit={}]", res.exit_code));
            self.input_text.clear();
            self.status = format!("Executed shell in {name} (exit={})", res.exit_code);
            self.status_alert = res.exit_code != 0;
            self.sem_log.log_cmd(now_ms(), LogActor::App, 0, "lane.shell", &lane_id, trimmed_cmd);
            if res.exit_code != 0 {
                self.sem_log.log_error(
                    now_ms(),
                    0,
                    "lane.shell",
                    &lane_id,
                    &format!("exit={}", res.exit_code),
                );
            }
            return;
        }

        lane.state = LaneState::Working;
        lane.current_task = text.clone();
        lane.turns = lane.turns.saturating_add(1);
        lane.tokens_in = lane.tokens_in.saturating_add((text.len() as u64) * 3 + 220);
        lane.tokens_out = lane.tokens_out.saturating_add(180);
        lane.push_log(format!("[prompt -> {prof}] {text}"));

        let bus_res = bridge.bus_send(&lane_id, "agent.prompt", &text);
        if bus_res.exit_code == 0 {
            lane.push_log("[fmos-bus] Delivered to live peer");
        }
        self.swarm.push_bus_message("operator", lane_id.clone(), "agent.prompt", text.clone(), bus_res.exit_code == 0);
        self.input_text.clear();
        self.status = if self.korean {
            format!("{name}에게 프롬프트 전달 완료 ({prof})")
        } else {
            format!("Dispatched prompt to {name} ({prof})")
        };
        self.status_alert = false;
        self.sem_log.log_cmd(now_ms(), LogActor::App, 0, "lane.prompt", &lane_id, &text);
    }

    // === UltraWork DAG Actions ===

    pub fn run_ultrawork_step(&mut self) {
        self.swarm.ultrawork_active = true;
        let msg = self.swarm.ultrawork_step();
        self.status = msg;
        self.status_alert = self.status.contains("Budget Guard") || self.status.contains("LoopGuard");
        self.sem_log.log_cmd(
            now_ms(),
            LogActor::App,
            0,
            "dag.step",
            &self.swarm.active_branch,
            &self.status,
        );
        if self.status_alert {
            self.sem_log.log_error(now_ms(), 0, "dag.guard", &self.swarm.active_branch, &self.status);
        }
    }

    pub fn add_dag_task(&mut self, title_opt: Option<&str>) {
        if self.swarm.tasks.len() >= MAX_TASKS {
            self.status = format!("Max {MAX_TASKS} DAG tasks reached");
            self.status_alert = true;
            self.sem_log.log_error(now_ms(), 0, "dag.add", "max_tasks", &self.status);
            return;
        }
        let n = self.swarm.next_task_num;
        self.swarm.next_task_num = n.saturating_add(1);
        let id = format!("T{n}");
        let title = match title_opt {
            Some(s) if !s.trim().is_empty() => String::from(s.trim()),
            _ if !self.input_text.trim().is_empty() => String::from(self.input_text.trim()),
            _ => format!("Verify Submodule #{n}"),
        };
        let lane_id = self
            .swarm
            .lanes
            .get(self.selected_lane)
            .map(|l| l.id.clone())
            .unwrap_or_else(|| String::from("w3:p1"));
        let dep = self.swarm.tasks.get(self.selected_task).map(|t| t.id.clone());
        let stage = self
            .swarm
            .tasks
            .get(self.selected_task)
            .map(|t| (t.stage + 1).min(2))
            .unwrap_or(1);
        self.swarm.tasks.push(DagTask {
            id: id.clone(),
            title: title.clone(),
            stage,
            lane_id,
            depends_on: dep.into_iter().collect(),
            status: TaskStatus::Pending,
            gate_cmd: String::from("cargo test && check_elf"),
            tokens_used: 0,
        });
        self.swarm.refresh_dag_readiness();
        self.selected_task = self.swarm.tasks.len() - 1;
        self.input_text.clear();
        self.status = format!("Added DAG task {id}: {title}");
        self.status_alert = false;
        self.sem_log.log_cmd(now_ms(), LogActor::App, 0, "dag.add", &id, &title);
    }

    // === AgentBus Live Control ===

    /// Parses clean logical name from `fmos-bus whoami` output
    /// (e.g. `logical=anon-u1000-u;guest_id=0;pid=28;...` -> `anon-u1000-u`).
    pub fn parse_bus_identity(raw: &str) -> String {
        let first = raw.lines().next().unwrap_or("").trim();
        for part in first.split(';') {
            if let Some(val) = part.trim().strip_prefix("logical=") {
                let v = val.trim();
                if !v.is_empty() {
                    return v.chars().take(28).collect();
                }
            }
        }
        if first.is_empty() {
            String::from("guest")
        } else {
            first.chars().take(28).collect()
        }
    }

    pub fn probe_fmos_bus(&mut self, bridge: &mut dyn OsBridge) {
        let who = bridge.bus_whoami();
        if who.exit_code == 0 && !who.output.is_empty() {
            self.swarm.bus_online = true;
            let raw_who = who.output.lines().next().unwrap_or("guest").trim();
            self.swarm.bus_identity = Self::parse_bus_identity(raw_who);
            let peers_r = bridge.bus_peers();
            if peers_r.exit_code == 0 {
                let mut plist: Vec<String> = Vec::new();
                for ln in peers_r.output.lines() {
                    let t = ln.trim();
                    if t.is_empty() || t.starts_with("peers:") || t.starts_with("---") {
                        continue;
                    }
                    let peer_name = if let Some(rest) = t.strip_prefix("logical=") {
                        rest.split(';').next().unwrap_or(t).trim()
                    } else {
                        t.split_whitespace().next().unwrap_or(t).trim()
                    };
                    if !peer_name.is_empty() && !plist.iter().any(|x| x == peer_name) {
                        plist.push(String::from(peer_name));
                    }
                }
                if !plist.iter().any(|p| p == "host") {
                    plist.insert(0, String::from("host"));
                }
                if !plist.is_empty() {
                    self.swarm.bus_peers = plist;
                }
            }
            let tmux_r = bridge.bus_tmux_ls();
            let tmux_info = if tmux_r.exit_code == 0 && !tmux_r.output.is_empty() {
                tmux_r.output.lines().next().unwrap_or("")
            } else {
                "fmmux ready"
            };
            self.swarm.push_bus_message(
                "fmos-bus",
                "agentherd",
                "bus.probe",
                format!("ONLINE id={} peers={} ({tmux_info})", self.swarm.bus_identity, self.swarm.bus_peers.len()),
                true,
            );
            self.status = format!(
                "fmos-bus ONLINE ({}, {} peers)",
                self.swarm.bus_identity,
                self.swarm.bus_peers.len()
            );
            self.status_alert = false;
            self.sem_log.log_net(
                now_ms(),
                "bus.probe",
                &self.swarm.bus_identity,
                &format!("online peers={}", self.swarm.bus_peers.len()),
            );
        } else {
            self.swarm.bus_online = false;
            self.swarm.bus_identity = String::from("local-sandbox");
            self.swarm.push_bus_message(
                "fmos-bus",
                "agentherd",
                "bus.probe",
                format!("LOCAL-MODE ({})", if who.output.is_empty() { "host agentd detached" } else { &who.output }),
                false,
            );
            self.status = if self.korean {
                String::from("fmos-bus 로컬 샌드박스 모드 (호스트 브로커 미연결 — 내부 버스 활성)")
            } else {
                String::from("fmos-bus local sandbox mode (in-guest bus active)")
            };
            self.status_alert = false;
            self.sem_log.log_net(now_ms(), "bus.probe", "local-sandbox", "detached");
        }
    }

    pub fn send_bus_console_msg(&mut self, bridge: &mut dyn OsBridge, body_override: Option<&str>) {
        let to = self
            .swarm
            .bus_peers
            .get(self.bus_target_idx % self.swarm.bus_peers.len().max(1))
            .cloned()
            .unwrap_or_else(|| String::from("host"));
        let topic = BUS_TOPICS[self.bus_topic_idx % BUS_TOPICS.len()];
        let body = match body_override {
            Some(b) if !b.trim().is_empty() => String::from(b.trim()),
            _ if !self.input_text.trim().is_empty() => String::from(self.input_text.trim()),
            _ => format!("checkpoint={} branch={}", self.swarm.active_checkpoint, self.swarm.active_branch),
        };
        let res = bridge.bus_send(&to, topic, &body);
        self.swarm.push_bus_message(
            self.swarm.bus_identity.clone(),
            to.clone(),
            topic,
            body.clone(),
            res.exit_code == 0,
        );
        self.input_text.clear();
        self.status = format!(
            "Bus -> {to} [{topic}] ({})",
            if res.exit_code == 0 { "live-sent" } else { "queued-local" }
        );
        self.status_alert = false;
        self.sem_log.log_net(now_ms(), "bus.send", &to, &format!("[{topic}] {body}"));
    }

    pub fn poll_bus_inbox(&mut self, bridge: &mut dyn OsBridge) {
        let res = bridge.bus_recv_poll();
        if res.exit_code == 0 && !res.output.trim().is_empty() {
            let line = res.output.trim();
            self.swarm.push_bus_message("peer", "agentherd", "bus.recv", String::from(line), true);
            self.status = format!("Received bus message: {}", line.chars().take(48).collect::<String>());
            self.sem_log.log_net(now_ms(), "bus.poll", &self.swarm.bus_identity, line);
        } else {
            self.status = if self.korean {
                String::from("fmos-bus 수신함 비어 있음")
            } else {
                String::from("fmos-bus inbox empty")
            };
            self.sem_log.log_net(now_ms(), "bus.poll", &self.swarm.bus_identity, "empty");
        }
        self.status_alert = false;
    }

    /// Sends a Tier-2 `.fmsave` VM freeze/snapshot request over `fmos-bus` to `host`
    /// and tags the active checkpoint with the requested `.fmsave` reference.
    pub fn request_host_fmsave(&mut self, bridge: &mut dyn OsBridge, snap_name_opt: Option<&str>) {
        let snap_name = match snap_name_opt {
            Some(s) if !s.trim().is_empty() => String::from(s.trim()),
            _ => format!("{}-{}", self.swarm.active_branch, self.swarm.active_checkpoint.replace(':', "-")),
        };
        let payload = format!("name={snap_name}.fmsave branch={} cp={}", self.swarm.active_branch, self.swarm.active_checkpoint);
        let res = bridge.bus_send("host", "harness.snapshot.save", &payload);
        let fmsave_file = format!("{snap_name}.fmsave");
        if let Some(cp) = self.swarm.checkpoints.get_mut(self.selected_cp) {
            cp.tier2_fmsave_ref = fmsave_file.clone();
            let cp_id = cp.id.clone();
            if let Some(ref mut onto) = self.onto {
                if let (Ok(g), Ok(s), Ok(p), Ok(o)) = (
                    Self::intern_durable(onto, TermVal::Entity(format!("herd:fmsave:{cp_id}")), 0, 0),
                    Self::intern_durable(onto, TermVal::Entity(cp_id), 0, 0),
                    Self::intern_durable(onto, TermVal::Entity("herd:fmsaveRef".into()), 0, 0),
                    Self::intern_durable(onto, TermVal::Str(fmsave_file.clone()), 0, 0),
                ) {
                    let _ = Self::commit_durable(
                        onto,
                        &[OntoOp::ReplaceGraph {
                            g,
                            facts: vec![Fact::live(g, s, p, o)],
                        }],
                        b"herd:fmsave",
                    );
                }
            }
        }
        self.swarm.push_bus_message(
            self.swarm.bus_identity.clone(),
            "host",
            "harness.snapshot.save",
            payload,
            res.exit_code == 0,
        );
        self.status = if self.korean {
            format!("호스트 .fmsave 요청 전송: {fmsave_file}")
        } else {
            format!("Requested host Tier-2 VM snapshot: {fmsave_file}")
        };
        self.status_alert = false;
        self.sem_log.log_net(now_ms(), "bus.export_host", "host", &fmsave_file);
    }

    // === Orca Diff & Review Feedback Loop ===

    pub fn annotate_selected_diff_line(&mut self, note_override: Option<&str>) {
        let note = match note_override {
            Some(n) if !n.trim().is_empty() => String::from(n.trim()),
            _ if !self.input_text.trim().is_empty() => String::from(self.input_text.trim()),
            _ => String::from("Add explicit error handling & unit test for edge case"),
        };
        let mut logged_target: Option<String> = None;
        if let Some(df) = self.swarm.diffs.get_mut(self.selected_diff_file) {
            if let Some(dl) = df.lines.get_mut(self.selected_diff_line) {
                dl.note = Some(note.clone());
                dl.note_sent = false;
                self.input_text.clear();
                let loc = format!("{}:L{}", df.path, dl.line_no);
                self.status = format!("Annotated {loc}");
                self.status_alert = false;
                logged_target = Some(loc);
            }
        }
        if let Some(loc) = logged_target {
            self.sem_log.log_state(now_ms(), "diff.annotate", &loc, &note);
        }
    }

    /// Orca's signature workflow: compiles all unsent review annotations on the active diff
    /// file, dispatches them to the owning worker lane via `fmos-bus`, and wakes that lane!
    pub fn send_review_notes_to_agent(&mut self, bridge: &mut dyn OsBridge) -> usize {
        let Some(df) = self.swarm.diffs.get_mut(self.selected_diff_file) else { return 0 };
        let path = df.path.clone();
        let lane_id = df.lane_id.clone();
        let mut compiled: Vec<String> = Vec::new();
        for dl in &mut df.lines {
            if let Some(ref note) = dl.note {
                if !dl.note_sent {
                    compiled.push(format!("L{}: {note}", dl.line_no));
                    dl.note_sent = true;
                }
            }
        }
        if compiled.is_empty() {
            self.status = String::from("No unsent review annotations on this file");
            self.status_alert = false;
            self.sem_log.log_state(now_ms(), "diff.send_review", &path, "none");
            return 0;
        }
        let count = compiled.len();
        let body = format!("Review {path} ({count} notes): {}", compiled.join("; "));
        let res = bridge.bus_send(&lane_id, "review.feedback", &body);
        if let Some(lane) = self.swarm.lanes.iter_mut().find(|l| l.id == lane_id) {
            lane.state = LaneState::Working;
            lane.current_task = format!("Address {count} review notes in {path}");
            lane.push_log(format!("[orca-review] {body}"));
        }
        self.swarm.push_bus_message("reviewer", lane_id.clone(), "review.feedback", body, res.exit_code == 0);
        self.status = if self.korean {
            format!("리뷰 코멘트 {count}건을 {path} 담당 에이전트로 전송 완료")
        } else {
            format!("Sent {count} review note(s) on {path} -> owning agent")
        };
        self.status_alert = false;
        self.sem_log.log_net(
            now_ms(),
            "diff.send_review",
            &lane_id,
            &format!("{path} notes={count}"),
        );
        count
    }

    pub fn accept_selected_diff(&mut self) {
        let mut logged: Option<(String, bool)> = None;
        if let Some(df) = self.swarm.diffs.get_mut(self.selected_diff_file) {
            df.accepted = !df.accepted;
            let p = df.path.clone();
            let acc = df.accepted;
            self.status = if acc {
                format!("Accepted patch: {p}")
            } else {
                format!("Unmarked patch: {p}")
            };
            self.status_alert = false;
            logged = Some((p, acc));
        }
        if let Some((p, acc)) = logged {
            self.sem_log.log_state(
                now_ms(),
                "diff.accept",
                &p,
                if acc { "accepted" } else { "review" },
            );
        }
    }

    /// Scrolls/steps the currently active list (or tab selection) by `delta` rows.
    pub fn scroll_active_list(&mut self, delta: i32) {
        let step = |cur: &mut usize, len: usize| {
            if len == 0 {
                return;
            }
            if delta < 0 {
                *cur = cur.saturating_sub((-delta) as usize);
            } else if delta > 0 {
                *cur = (*cur + (delta as usize)).min(len - 1);
            }
        };
        match self.active_tab {
            WorkspaceTab::Cockpit => step(&mut self.selected_lane, self.swarm.lanes.len()),
            WorkspaceTab::UltraWork => step(&mut self.selected_task, self.swarm.tasks.len()),
            WorkspaceTab::AgentBus => step(&mut self.bus_target_idx, self.swarm.bus_peers.len()),
            WorkspaceTab::DiffReview => {
                let len = self
                    .swarm
                    .diffs
                    .get(self.selected_diff_file)
                    .map(|d| d.lines.len())
                    .unwrap_or(0);
                step(&mut self.selected_diff_line, len);
            }
            WorkspaceTab::TimeMachine => step(&mut self.selected_cp, self.swarm.checkpoints.len()),
        }
    }

    /// Parses a semantic scroll direction (`up`, `down`, `page_up`, `page_down`, `top`, `bottom`,
    /// `prev`, `next`, `+N`, `-N`) and applies it to the active tab's list.
    pub fn scroll_list_by_direction(&mut self, dir: &str) -> bool {
        let d = dir.trim();
        if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("prev") {
            self.scroll_active_list(-1);
        } else if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("next") {
            self.scroll_active_list(1);
        } else if d.eq_ignore_ascii_case("page_up") {
            self.scroll_active_list(-3);
        } else if d.eq_ignore_ascii_case("page_down") {
            self.scroll_active_list(3);
        } else if d.eq_ignore_ascii_case("top") || d.eq_ignore_ascii_case("home") {
            self.scroll_active_list(-1024);
        } else if d.eq_ignore_ascii_case("bottom") || d.eq_ignore_ascii_case("end") {
            self.scroll_active_list(1024);
        } else if let Ok(n) = d.parse::<i32>() {
            if n == 0 {
                return false;
            }
            self.scroll_active_list(n);
        } else {
            return false;
        }
        self.status = format!("Scrolled {} ({})", self.active_tab.label(self.korean), d);
        self.status_alert = false;
        self.sem_log.log_state(now_ms(), "scroll", self.active_tab.semantic_label(), d);
        true
    }

    pub fn clamp_selections(&mut self) {
        if self.selected_lane >= self.swarm.lanes.len() {
            self.selected_lane = self.swarm.lanes.len().saturating_sub(1);
        }
        if self.selected_task >= self.swarm.tasks.len() {
            self.selected_task = self.swarm.tasks.len().saturating_sub(1);
        }
        if self.selected_diff_file >= self.swarm.diffs.len() {
            self.selected_diff_file = self.swarm.diffs.len().saturating_sub(1);
        }
        if let Some(df) = self.swarm.diffs.get(self.selected_diff_file) {
            if self.selected_diff_line >= df.lines.len() {
                self.selected_diff_line = df.lines.len().saturating_sub(1);
            }
        } else {
            self.selected_diff_line = 0;
        }
        if self.selected_cp >= self.swarm.checkpoints.len() {
            self.selected_cp = self.swarm.checkpoints.len().saturating_sub(1);
        }
    }
}
