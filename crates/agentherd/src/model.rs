//! Pure-integer (`#![deny(clippy::float_arithmetic)]`) domain model for `AgentHerd`:
//! - Herdr semantic lane lifecycle (`Working / Blocked / Done / Idle`) + terminal capture
//! - OmO `UltraWork` DAG task scheduler + Zero-Secret `X-FMOS-Profile` multi-model routing
//! - Orca workspace diff viewer + inline line review annotations + Send-to-Agent feedback
//! - LoopGuard & Token Budget enforcement
//! - Lossless snapshot codec for `fmonto` v1.0 checkpoints, branch forks & portable bundles

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const APP_VERSION: &str = "1.0.0";
pub const DEFAULT_DB_PATH: &str = "/home/.appdata/agentherd/HERD";
pub const DEFAULT_BUNDLE_PATH: &str = "/home/.appdata/agentherd/swarm_bundle.herd";
pub const DEFAULT_EXPORT_JSON: &str = "/home/.appdata/agentherd/swarm_report.json";
pub const MAX_LANES: usize = 8;
pub const MAX_TASKS: usize = 12;
pub const MAX_BUS_MSGS: usize = 64;
pub const MAX_TERMINAL_LINES: usize = 36;
pub const MAX_LOOP_STRIKES: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTab {
    Cockpit,
    UltraWork,
    AgentBus,
    DiffReview,
    TimeMachine,
}

impl WorkspaceTab {
    pub const ALL: [WorkspaceTab; 5] = [
        WorkspaceTab::Cockpit,
        WorkspaceTab::UltraWork,
        WorkspaceTab::AgentBus,
        WorkspaceTab::DiffReview,
        WorkspaceTab::TimeMachine,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(WorkspaceTab::Cockpit)
    }

    pub fn index(self) -> usize {
        match self {
            WorkspaceTab::Cockpit => 0,
            WorkspaceTab::UltraWork => 1,
            WorkspaceTab::AgentBus => 2,
            WorkspaceTab::DiffReview => 3,
            WorkspaceTab::TimeMachine => 4,
        }
    }

    pub fn label(self, ko: bool) -> &'static str {
        match (self, ko) {
            (WorkspaceTab::Cockpit, true) => "1. 콕핏",
            (WorkspaceTab::Cockpit, false) => "1. Cockpit",
            (WorkspaceTab::UltraWork, true) => "2. UltraWork",
            (WorkspaceTab::UltraWork, false) => "2. UltraWork",
            (WorkspaceTab::AgentBus, true) => "3. AgentBus",
            (WorkspaceTab::AgentBus, false) => "3. AgentBus",
            (WorkspaceTab::DiffReview, true) => "4. Diff 리뷰",
            (WorkspaceTab::DiffReview, false) => "4. Diff Review",
            (WorkspaceTab::TimeMachine, true) => "5. 저장·복원",
            (WorkspaceTab::TimeMachine, false) => "5. TimeMachine",
        }
    }

    pub fn semantic_label(self) -> &'static str {
        match self {
            WorkspaceTab::Cockpit => "Tab 1: Herdr/Orca Cockpit & Lanes",
            WorkspaceTab::UltraWork => "Tab 2: OmO UltraWork DAG & Models",
            WorkspaceTab::AgentBus => "Tab 3: fmos-bus Live Control",
            WorkspaceTab::DiffReview => "Tab 4: Orca Diff & Review Notes",
            WorkspaceTab::TimeMachine => "Tab 5: fmonto Checkpoints & Fork",
        }
    }
}

/// Herdr-style semantic agent lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneState {
    Working,
    Blocked,
    Done,
    Idle,
}

impl LaneState {
    pub fn tag(self) -> &'static str {
        match self {
            LaneState::Working => "WORK",
            LaneState::Blocked => "HITL",
            LaneState::Done => "DONE",
            LaneState::Idle => "IDLE",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            LaneState::Working => "working",
            LaneState::Blocked => "blocked",
            LaneState::Done => "done",
            LaneState::Idle => "idle",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "working" | "work" => LaneState::Working,
            "blocked" | "hitl" => LaneState::Blocked,
            "done" => LaneState::Done,
            _ => LaneState::Idle,
        }
    }
}

/// OmO-style specialized multi-agent roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRole {
    Planner,
    Architect,
    Coder,
    Reviewer,
    Verifier,
}

impl AgentRole {
    pub fn name(self) -> &'static str {
        match self {
            AgentRole::Planner => "Planner",
            AgentRole::Architect => "Architect",
            AgentRole::Coder => "Coder",
            AgentRole::Reviewer => "Reviewer",
            AgentRole::Verifier => "Verifier",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "planner" | "sisyphus" => AgentRole::Planner,
            "architect" | "prometheus" => AgentRole::Architect,
            "reviewer" | "oracle" => AgentRole::Reviewer,
            "verifier" | "atlas" => AgentRole::Verifier,
            _ => AgentRole::Coder,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            AgentRole::Planner => AgentRole::Architect,
            AgentRole::Architect => AgentRole::Coder,
            AgentRole::Coder => AgentRole::Reviewer,
            AgentRole::Reviewer => AgentRole::Verifier,
            AgentRole::Verifier => AgentRole::Planner,
        }
    }
}

/// Zero-Secret Host LLM Gateway profiles (`X-FMOS-Profile` header, zero API keys in guest).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProfile {
    ClaudeOpus,
    Gpt5Arch,
    CodexFast,
    GeminiUi,
    OllamaLocal,
}

impl ModelProfile {
    pub fn profile_id(self) -> &'static str {
        match self {
            ModelProfile::ClaudeOpus => "claude-opus",
            ModelProfile::Gpt5Arch => "gpt5-arch",
            ModelProfile::CodexFast => "codex-fast",
            ModelProfile::GeminiUi => "gemini-ui",
            ModelProfile::OllamaLocal => "ollama-local",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ModelProfile::ClaudeOpus => "Claude Opus",
            ModelProfile::Gpt5Arch => "GPT-5 Arch",
            ModelProfile::CodexFast => "Codex Fast",
            ModelProfile::GeminiUi => "Gemini UI",
            ModelProfile::OllamaLocal => "Ollama Local",
        }
    }

    /// Approximate blended cost in micro-cents per 1,000 tokens (pure integer).
    pub fn microcents_per_1k(self) -> u64 {
        match self {
            ModelProfile::ClaudeOpus => 1_500,
            ModelProfile::Gpt5Arch => 1_000,
            ModelProfile::CodexFast => 350,
            ModelProfile::GeminiUi => 250,
            ModelProfile::OllamaLocal => 0,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            ModelProfile::ClaudeOpus => ModelProfile::Gpt5Arch,
            ModelProfile::Gpt5Arch => ModelProfile::CodexFast,
            ModelProfile::CodexFast => ModelProfile::GeminiUi,
            ModelProfile::GeminiUi => ModelProfile::OllamaLocal,
            ModelProfile::OllamaLocal => ModelProfile::ClaudeOpus,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-opus" | "claude" => ModelProfile::ClaudeOpus,
            "gpt5-arch" | "gpt" | "gpt5" => ModelProfile::Gpt5Arch,
            "codex-fast" | "codex" => ModelProfile::CodexFast,
            "gemini-ui" | "gemini" => ModelProfile::GeminiUi,
            "ollama-local" | "ollama" => ModelProfile::OllamaLocal,
            _ => ModelProfile::CodexFast,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentLane {
    pub id: String,
    pub name: String,
    pub role: AgentRole,
    pub profile: ModelProfile,
    pub worktree: String,
    pub state: LaneState,
    pub current_task: String,
    pub hitl_reason: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub turns: u32,
    pub max_turns: u32,
    pub loop_strikes: u8,
    pub terminal_lines: Vec<String>,
}

impl AgentLane {
    pub fn push_log(&mut self, line: impl Into<String>) {
        self.terminal_lines.push(line.into());
        if self.terminal_lines.len() > MAX_TERMINAL_LINES {
            let excess = self.terminal_lines.len() - MAX_TERMINAL_LINES;
            self.terminal_lines.drain(0..excess);
        }
    }

    pub fn total_tokens(&self) -> u64 {
        self.tokens_in.saturating_add(self.tokens_out)
    }

    pub fn cost_microcents(&self) -> u64 {
        (self.total_tokens().saturating_mul(self.profile.microcents_per_1k())) / 1_000
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,
    Ready,
    Running,
    Blocked,
    Done,
    Failed,
}

impl TaskStatus {
    pub fn tag(self) -> &'static str {
        match self {
            TaskStatus::Pending => "WAIT",
            TaskStatus::Ready => "READY",
            TaskStatus::Running => "RUN",
            TaskStatus::Blocked => "HITL",
            TaskStatus::Done => "DONE",
            TaskStatus::Failed => "FAIL",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TaskStatus::Pending => "pending",
            TaskStatus::Ready => "ready",
            TaskStatus::Running => "running",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Done => "done",
            TaskStatus::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ready" => TaskStatus::Ready,
            "running" | "run" => TaskStatus::Running,
            "blocked" | "hitl" => TaskStatus::Blocked,
            "done" => TaskStatus::Done,
            "failed" | "fail" => TaskStatus::Failed,
            _ => TaskStatus::Pending,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DagTask {
    pub id: String,
    pub title: String,
    pub stage: u8,
    pub lane_id: String,
    pub depends_on: Vec<String>,
    pub status: TaskStatus,
    pub gate_cmd: String,
    pub tokens_used: u64,
}

#[derive(Debug, Clone)]
pub struct BusMessage {
    pub seq: u32,
    pub from: String,
    pub to: String,
    pub topic: String,
    pub body: String,
    pub live_dispatched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Hunk,
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub line_no: u32,
    pub kind: DiffKind,
    pub text: String,
    pub note: Option<String>,
    pub note_sent: bool,
}

#[derive(Debug, Clone)]
pub struct DiffFile {
    pub path: String,
    pub lane_id: String,
    pub additions: u32,
    pub deletions: u32,
    pub accepted: bool,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone)]
pub struct CheckpointMeta {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub parent_id: String,
    pub commit_no: u64,
    pub lane_count: usize,
    pub done_tasks: usize,
    pub total_tasks: usize,
    pub total_tokens: u64,
    pub note: String,
    pub tier2_fmsave_ref: String,
}

#[derive(Debug, Clone)]
pub struct SwarmState {
    pub project_name: String,
    pub active_branch: String,
    pub active_checkpoint: String,
    pub token_budget: u64,
    pub ultrawork_active: bool,
    pub bus_online: bool,
    pub bus_identity: String,
    pub bus_peers: Vec<String>,
    pub next_lane_num: u32,
    pub next_task_num: u32,
    pub next_msg_seq: u32,
    pub next_cp_seq: u32,
    pub lanes: Vec<AgentLane>,
    pub tasks: Vec<DagTask>,
    pub messages: Vec<BusMessage>,
    pub diffs: Vec<DiffFile>,
    pub checkpoints: Vec<CheckpointMeta>,
}

impl SwarmState {
    /// Seeds a rich, realistic FreeModOS multi-agent engineering swarm showcasing:
    /// - 5 OmO/Herdr lanes (`Sisyphus` Done, `Prometheus` Done, `Coder-A` Working,
    ///   `Coder-B` Blocked on HITL approval, `Oracle` Idle)
    /// - 6-node 3-stage UltraWork DAG with real dependency edges
    /// - Initial `fmos-bus` coordination transcript
    /// - 2 realistic workspace diffs ready for Orca line-level review & Send-to-Agent
    pub fn showcase() -> Self {
        let lanes = vec![
            AgentLane {
                id: String::from("w1:p1"),
                name: String::from("Sisyphus"),
                role: AgentRole::Planner,
                profile: ModelProfile::ClaudeOpus,
                worktree: String::from("wt/plan-spec"),
                state: LaneState::Done,
                current_task: String::from("T1: Break down Zero-Secret Gateway & Bus DAG"),
                hitl_reason: String::new(),
                tokens_in: 4_200,
                tokens_out: 1_180,
                turns: 3,
                max_turns: 16,
                loop_strikes: 0,
                terminal_lines: vec![
                    String::from("[fmmux w1:p1] profile=claude-opus zero-secret=ON"),
                    String::from("[plan] Decomposed 6 DAG tasks across 3 parallel stages"),
                    String::from("[onto] Committed dec:plan-v1 -> /home/.appdata/agentherd/HERD"),
                    String::from("[bus] -> all topic=plan.ready 'Stage 1 lanes unlocked'"),
                ],
            },
            AgentLane {
                id: String::from("w2:p1"),
                name: String::from("Prometheus"),
                role: AgentRole::Architect,
                profile: ModelProfile::Gpt5Arch,
                worktree: String::from("wt/contract-abi"),
                state: LaneState::Done,
                current_task: String::from("T2: Freeze fmos-bus & fmonto checkpoint schema"),
                hitl_reason: String::new(),
                tokens_in: 3_600,
                tokens_out: 940,
                turns: 2,
                max_turns: 16,
                loop_strikes: 0,
                terminal_lines: vec![
                    String::from("[fmmux w2:p1] profile=gpt5-arch worktree=wt/contract-abi"),
                    String::from("[abi] Verified zero-float + 64 KiB stack safety"),
                    String::from("[gate] cargo test --lib PASS (0 warnings)"),
                ],
            },
            AgentLane {
                id: String::from("w3:p1"),
                name: String::from("Coder-A"),
                role: AgentRole::Coder,
                profile: ModelProfile::CodexFast,
                worktree: String::from("wt/core-bus"),
                state: LaneState::Working,
                current_task: String::from("T3: Wire fmos-bus send/recv & spawn_capture"),
                hitl_reason: String::new(),
                tokens_in: 6_850,
                tokens_out: 2_310,
                turns: 4,
                max_turns: 20,
                loop_strikes: 0,
                terminal_lines: vec![
                    String::from("[fmmux w3:p1] profile=codex-fast worktree=wt/core-bus"),
                    String::from("[work] patchset applied: src/os_bridge.rs (+42 -6)"),
                    String::from("[test] running bus pipe capture timeout guard..."),
                    String::from("[bus] heartbeat OK (420 ms, connectors=7)"),
                ],
            },
            AgentLane {
                id: String::from("w4:p1"),
                name: String::from("Coder-B"),
                role: AgentRole::Coder,
                profile: ModelProfile::GeminiUi,
                worktree: String::from("wt/ui-cockpit"),
                state: LaneState::Blocked,
                current_task: String::from("T4: Request host .fmsave snapshot & push patch"),
                hitl_reason: String::from("HITL Gate: Approve host.snapshot.save & egress policy"),
                tokens_in: 5_100,
                tokens_out: 1_890,
                turns: 3,
                max_turns: 20,
                loop_strikes: 0,
                terminal_lines: vec![
                    String::from("[fmmux w4:p1] profile=gemini-ui worktree=wt/ui-cockpit"),
                    String::from("[ui] Semantic tree validated: 54 nodes, 0 overlaps"),
                    String::from("[HITL BLOCKED] Destructive/host op needs user approval:"),
                    String::from("  -> fmos-bus send host harness.snapshot.save pre-merge"),
                ],
            },
            AgentLane {
                id: String::from("w5:p1"),
                name: String::from("Oracle"),
                role: AgentRole::Reviewer,
                profile: ModelProfile::OllamaLocal,
                worktree: String::from("wt/qa-verify"),
                state: LaneState::Idle,
                current_task: String::from("T5/T6: Waiting for Stage 1 lanes -> Runner QA"),
                hitl_reason: String::new(),
                tokens_in: 1_200,
                tokens_out: 320,
                turns: 1,
                max_turns: 16,
                loop_strikes: 0,
                terminal_lines: vec![
                    String::from("[fmmux w5:p1] profile=ollama-local cost=$0.00"),
                    String::from("[qa] Ready to run native fmos-mac-runner & CRC32C checks"),
                ],
            },
        ];

        let tasks = vec![
            DagTask {
                id: String::from("T1"),
                title: String::from("Plan Swarm DAG & Budget"),
                stage: 0,
                lane_id: String::from("w1:p1"),
                depends_on: Vec::new(),
                status: TaskStatus::Done,
                gate_cmd: String::from("plan.valid == true"),
                tokens_used: 5_380,
            },
            DagTask {
                id: String::from("T2"),
                title: String::from("Freeze Bus + fmonto ABI"),
                stage: 0,
                lane_id: String::from("w2:p1"),
                depends_on: Vec::new(),
                status: TaskStatus::Done,
                gate_cmd: String::from("check_elf && no_float"),
                tokens_used: 4_540,
            },
            DagTask {
                id: String::from("T3"),
                title: String::from("Implement fmos-bus IPC"),
                stage: 1,
                lane_id: String::from("w3:p1"),
                depends_on: vec![String::from("T1"), String::from("T2")],
                status: TaskStatus::Running,
                gate_cmd: String::from("cargo test bus_bridge"),
                tokens_used: 9_160,
            },
            DagTask {
                id: String::from("T4"),
                title: String::from("Semantic UI + Snapshot"),
                stage: 1,
                lane_id: String::from("w4:p1"),
                depends_on: vec![String::from("T1")],
                status: TaskStatus::Blocked,
                gate_cmd: String::from("hitl.approved && sem<=96"),
                tokens_used: 6_990,
            },
            DagTask {
                id: String::from("T5"),
                title: String::from("Orca Diff Cross-Review"),
                stage: 2,
                lane_id: String::from("w5:p1"),
                depends_on: vec![String::from("T3"), String::from("T4")],
                status: TaskStatus::Pending,
                gate_cmd: String::from("review_notes == 0"),
                tokens_used: 0,
            },
            DagTask {
                id: String::from("T6"),
                title: String::from("CRC32C + Runner E2E"),
                stage: 2,
                lane_id: String::from("w5:p1"),
                depends_on: vec![String::from("T5")],
                status: TaskStatus::Pending,
                gate_cmd: String::from("verify_blocks && fsck"),
                tokens_used: 0,
            },
        ];

        let messages = vec![
            BusMessage {
                seq: 1,
                from: String::from("w1:p1"),
                to: String::from("all"),
                topic: String::from("plan.ready"),
                body: String::from("Stage 0 complete; launching parallel Stage 1 lanes"),
                live_dispatched: false,
            },
            BusMessage {
                seq: 2,
                from: String::from("w3:p1"),
                to: String::from("w2:p1"),
                topic: String::from("work.patch"),
                body: String::from("Applied non-blocking pipe capture in src/os_bridge.rs"),
                live_dispatched: false,
            },
            BusMessage {
                seq: 3,
                from: String::from("w4:p1"),
                to: String::from("host"),
                topic: String::from("hitl.request"),
                body: String::from("Approve harness.snapshot.save pre-merge?"),
                live_dispatched: false,
            },
        ];

        let diffs = vec![
            DiffFile {
                path: String::from("src/os_bridge.rs"),
                lane_id: String::from("w3:p1"),
                additions: 5,
                deletions: 2,
                accepted: false,
                lines: vec![
                    DiffLine {
                        line_no: 210,
                        kind: DiffKind::Hunk,
                        text: String::from("@@ -210,6 +210,9 @@ impl OsBridge for NativeOsBridge"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 211,
                        kind: DiffKind::Context,
                        text: String::from("    let _ = syscall::pipe_set_nonblock(out_r, true);"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 212,
                        kind: DiffKind::Del,
                        text: String::from("-   let deadline = syscall::ticks() + 500;"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 213,
                        kind: DiffKind::Add,
                        text: String::from("+   let deadline = syscall::ticks().saturating_add((timeout_ms / 10).max(8));"),
                        note: Some(String::from("Good bound! Ensure kill(pid) runs before close(out_r)")),
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 214,
                        kind: DiffKind::Add,
                        text: String::from("+   push_all_live_connectors(&mut sh); // NET + AGENT + PKG"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 215,
                        kind: DiffKind::Context,
                        text: String::from("    let mut captured = Vec::new();"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 216,
                        kind: DiffKind::Del,
                        text: String::from("-   let mut chunk = [0u8; 16384]; // heavy stack!"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 217,
                        kind: DiffKind::Add,
                        text: String::from("+   let mut chunk = [0u8; 1024]; // 64 KiB stack-safe"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 218,
                        kind: DiffKind::Add,
                        text: String::from("+   if captured.len() >= MAX_CAPTURE_BYTES { break; }"),
                        note: None,
                        note_sent: false,
                    },
                ],
            },
            DiffFile {
                path: String::from("src/store.rs"),
                lane_id: String::from("w4:p1"),
                additions: 4,
                deletions: 1,
                accepted: false,
                lines: vec![
                    DiffLine {
                        line_no: 84,
                        kind: DiffKind::Hunk,
                        text: String::from("@@ -84,4 +84,7 @@ pub fn save_checkpoint"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 85,
                        kind: DiffKind::Del,
                        text: String::from("-   write_plain_json(&path, &payload)?;"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 86,
                        kind: DiffKind::Add,
                        text: String::from("+   let rep = onto.commit(&ops, b\"herd:checkpoint\")?;"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 87,
                        kind: DiffKind::Add,
                        text: String::from("+   // Dual-file .FM0/.FM1 CRC32C atomic durability"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 88,
                        kind: DiffKind::Add,
                        text: String::from("+   assert!(onto.store_mut().verify_all_blocks().intact);"),
                        note: None,
                        note_sent: false,
                    },
                    DiffLine {
                        line_no: 89,
                        kind: DiffKind::Context,
                        text: String::from("    Ok(rep.commit_no)"),
                        note: None,
                        note_sent: false,
                    },
                ],
            },
        ];

        Self {
            project_name: String::from("FreeModOS-Swarm"),
            active_branch: String::from("main"),
            active_checkpoint: String::from("cp-00-boot"),
            token_budget: 80_000,
            ultrawork_active: false,
            bus_online: false,
            bus_identity: String::from("local-sandbox"),
            bus_peers: vec![String::from("host"), String::from("w1:p1"), String::from("w3:p1"), String::from("w4:p1")],
            next_lane_num: 6,
            next_task_num: 7,
            next_msg_seq: 4,
            next_cp_seq: 1,
            lanes,
            tasks,
            messages,
            diffs,
            checkpoints: Vec::new(),
        }
    }

    pub fn count_state(&self, st: LaneState) -> usize {
        self.lanes.iter().filter(|l| l.state == st).count()
    }

    pub fn total_tokens(&self) -> u64 {
        self.lanes.iter().map(AgentLane::total_tokens).sum()
    }

    pub fn total_cost_microcents(&self) -> u64 {
        self.lanes.iter().map(AgentLane::cost_microcents).sum()
    }

    /// Formats cost in dollars with 3 decimal places using pure integer math (e.g. `$0.024`).
    pub fn format_cost_usd(&self) -> String {
        let mc = self.total_cost_microcents(); // 100_000 microcents = $1.00
        let dollars = mc / 100_000;
        let millis = (mc % 100_000) / 100;
        format!("${dollars}.{millis:03}")
    }

    pub fn budget_pct(&self) -> u32 {
        if self.token_budget == 0 {
            return 0;
        }
        ((self.total_tokens().saturating_mul(100)) / self.token_budget).min(100) as u32
    }

    pub fn done_task_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.status == TaskStatus::Done).count()
    }

    pub fn push_bus_message(
        &mut self,
        from: impl Into<String>,
        to: impl Into<String>,
        topic: impl Into<String>,
        body: impl Into<String>,
        live_dispatched: bool,
    ) -> u32 {
        let seq = self.next_msg_seq;
        self.next_msg_seq = seq.saturating_add(1);
        self.messages.push(BusMessage {
            seq,
            from: from.into(),
            to: to.into(),
            topic: topic.into(),
            body: body.into(),
            live_dispatched,
        });
        if self.messages.len() > MAX_BUS_MSGS {
            let drop_n = self.messages.len() - MAX_BUS_MSGS;
            self.messages.drain(0..drop_n);
        }
        seq
    }

    /// Recomputes `Pending -> Ready` transitions for all DAG nodes whose dependencies are `Done`.
    pub fn refresh_dag_readiness(&mut self) {
        let done_ids: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .map(|t| t.id.clone())
            .collect();
        for t in &mut self.tasks {
            if t.status == TaskStatus::Pending {
                let all_done = t.depends_on.iter().all(|dep| done_ids.iter().any(|d| d == dep));
                if all_done {
                    t.status = TaskStatus::Ready;
                }
            }
        }
    }

    /// Advances the OmO `UltraWork` DAG by one deterministic step:
    /// 1. Checks Token Budget & LoopGuard limits (blocks into HITL if exceeded).
    /// 2. Completes one currently `Running` task whose lane is `Working` (running its gate).
    /// 3. Promotes `Pending -> Ready` and dispatches the next `Ready` task to its assigned lane.
    /// Returns a human-readable summary of the transition.
    pub fn ultrawork_step(&mut self) -> String {
        if self.total_tokens() >= self.token_budget {
            for l in &mut self.lanes {
                if l.state == LaneState::Working {
                    l.state = LaneState::Blocked;
                    l.hitl_reason = String::from("Budget Guard: Token cap reached");
                    l.push_log("[BudgetGuard] Paused lane — token cap reached");
                }
            }
            self.ultrawork_active = false;
            return String::from("Budget Guard triggered: paused active lanes (HITL)");
        }

        // Complete the first Running task whose lane is Working (not Blocked)
        let running_idx = self.tasks.iter().position(|t| {
            t.status == TaskStatus::Running
                && self
                    .lanes
                    .iter()
                    .any(|l| l.id == t.lane_id && l.state == LaneState::Working)
        });
        if let Some(ti) = running_idx {
            let lane_id = self.tasks[ti].lane_id.clone();
            let tid = self.tasks[ti].id.clone();
            let title = self.tasks[ti].title.clone();
            let gate = self.tasks[ti].gate_cmd.clone();

            // Check LoopGuard on lane
            if let Some(lane) = self.lanes.iter_mut().find(|l| l.id == lane_id) {
                if lane.loop_strikes >= MAX_LOOP_STRIKES {
                    lane.state = LaneState::Blocked;
                    lane.hitl_reason = format!("LoopGuard: {} repeated failures on {tid}", lane.loop_strikes);
                    lane.push_log(format!("[LoopGuard] Escalated {tid} to HITL"));
                    self.tasks[ti].status = TaskStatus::Blocked;
                    self.push_bus_message(
                        lane_id,
                        "host",
                        "loopguard.hitl",
                        format!("{tid} hit LoopGuard ({MAX_LOOP_STRIKES} strikes)"),
                        false,
                    );
                    return format!("LoopGuard blocked {tid} for human review");
                }
                lane.turns = lane.turns.saturating_add(1);
                lane.tokens_in = lane.tokens_in.saturating_add(920);
                lane.tokens_out = lane.tokens_out.saturating_add(340);
                lane.state = LaneState::Done;
                lane.push_log(format!("[gate PASS] {tid}: {gate}"));
                lane.push_log(format!("[done] Completed '{title}' (+1,260 tok)"));
            }
            self.tasks[ti].status = TaskStatus::Done;
            self.tasks[ti].tokens_used = self.tasks[ti].tokens_used.saturating_add(1_260);
            self.push_bus_message(
                lane_id,
                "all",
                "dag.done",
                format!("{tid} '{title}' gate PASS"),
                false,
            );
            self.refresh_dag_readiness();
            return format!("UltraWork completed {tid} ({title})");
        }

        self.refresh_dag_readiness();

        // Dispatch the first Ready task whose lane is Idle or Done
        let ready_idx = self.tasks.iter().position(|t| t.status == TaskStatus::Ready);
        if let Some(ti) = ready_idx {
            let lane_id = self.tasks[ti].lane_id.clone();
            let tid = self.tasks[ti].id.clone();
            let title = self.tasks[ti].title.clone();
            let mut profile_id = String::from("codex-fast");
            if let Some(lane) = self.lanes.iter_mut().find(|l| l.id == lane_id) {
                if lane.state == LaneState::Blocked {
                    return format!("{tid} waiting: lane {lane_id} is HITL-blocked");
                }
                profile_id = String::from(lane.profile.profile_id());
                lane.state = LaneState::Working;
                lane.current_task = format!("{tid}: {title}");
                lane.turns = lane.turns.saturating_add(1);
                lane.tokens_in = lane.tokens_in.saturating_add(640);
                lane.tokens_out = lane.tokens_out.saturating_add(210);
                lane.push_log(format!("[ultrawork] Dispatched {tid} via X-FMOS-Profile={profile_id}"));
            }
            self.tasks[ti].status = TaskStatus::Running;
            self.tasks[ti].tokens_used = self.tasks[ti].tokens_used.saturating_add(850);
            self.push_bus_message(
                "w1:p1",
                lane_id.clone(),
                "dag.dispatch",
                format!("Run {tid}: {title} [{profile_id}]"),
                false,
            );
            return format!("UltraWork dispatched {tid} -> {lane_id} ({profile_id})");
        }

        if self.tasks.iter().any(|t| t.status == TaskStatus::Blocked) {
            return String::from("UltraWork paused: approve HITL-blocked lane to continue");
        }
        if self.done_task_count() == self.tasks.len() {
            self.ultrawork_active = false;
            return format!("UltraWork ALL {} DAG tasks DONE!", self.tasks.len());
        }
        String::from("No ready DAG tasks to advance")
    }

    /// Deterministic lossless snapshot encoding (UTF-8 safe, zero-float, no external crates).
    pub fn encode_snapshot(&self) -> String {
        let mut out = String::from("AGENTHERD_SNAP_V1\n");
        out.push_str(&format!(
            "HDR|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            esc(&self.project_name),
            esc(&self.active_branch),
            esc(&self.active_checkpoint),
            self.token_budget,
            if self.ultrawork_active { 1 } else { 0 },
            self.next_lane_num,
            self.next_task_num,
            self.next_msg_seq,
            self.next_cp_seq,
            esc(&self.bus_identity),
        ));
        for l in &self.lanes {
            out.push_str(&format!(
                "LANE|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
                esc(&l.id),
                esc(&l.name),
                l.role.name(),
                l.profile.profile_id(),
                esc(&l.worktree),
                l.state.name(),
                esc(&l.current_task),
                esc(&l.hitl_reason),
                l.tokens_in,
                l.tokens_out,
                l.turns,
                l.max_turns,
                l.loop_strikes,
            ));
            for tl in l.terminal_lines.iter().rev().take(8).rev() {
                out.push_str(&format!("TLOG|{}|{}\n", esc(&l.id), esc(tl)));
            }
        }
        for t in &self.tasks {
            out.push_str(&format!(
                "TASK|{}|{}|{}|{}|{}|{}|{}|{}\n",
                esc(&t.id),
                esc(&t.title),
                t.stage,
                esc(&t.lane_id),
                esc(&t.depends_on.join(",")),
                t.status.name(),
                esc(&t.gate_cmd),
                t.tokens_used,
            ));
        }
        for m in self.messages.iter().rev().take(24).rev() {
            out.push_str(&format!(
                "MSG|{}|{}|{}|{}|{}|{}\n",
                m.seq,
                esc(&m.from),
                esc(&m.to),
                esc(&m.topic),
                esc(&m.body),
                if m.live_dispatched { 1 } else { 0 },
            ));
        }
        for (fi, df) in self.diffs.iter().enumerate() {
            out.push_str(&format!(
                "DIFF|{}|{}|{}|{}|{}|{}\n",
                fi,
                esc(&df.path),
                esc(&df.lane_id),
                df.additions,
                df.deletions,
                if df.accepted { 1 } else { 0 },
            ));
            for dl in &df.lines {
                let k = match dl.kind {
                    DiffKind::Hunk => "H",
                    DiffKind::Context => "C",
                    DiffKind::Add => "A",
                    DiffKind::Del => "D",
                };
                out.push_str(&format!(
                    "DLINE|{}|{}|{}|{}|{}|{}\n",
                    fi,
                    dl.line_no,
                    k,
                    esc(&dl.text),
                    esc(dl.note.as_deref().unwrap_or("")),
                    if dl.note_sent { 1 } else { 0 },
                ));
            }
        }
        out
    }

    /// Restores full swarm state from an `AGENTHERD_SNAP_V1` snapshot payload while
    /// preserving the caller's live `checkpoints` history list.
    pub fn decode_snapshot(raw: &str, existing_checkpoints: Vec<CheckpointMeta>) -> Result<Self, String> {
        let mut lines = raw.lines();
        let Some(magic) = lines.next() else {
            return Err(String::from("empty snapshot"));
        };
        if magic.trim() != "AGENTHERD_SNAP_V1" {
            return Err(format!("invalid snapshot header: {magic}"));
        }

        let mut st = Self {
            project_name: String::from("FreeModOS-Swarm"),
            active_branch: String::from("main"),
            active_checkpoint: String::new(),
            token_budget: 80_000,
            ultrawork_active: false,
            bus_online: false,
            bus_identity: String::from("local-sandbox"),
            bus_peers: vec![String::from("host")],
            next_lane_num: 1,
            next_task_num: 1,
            next_msg_seq: 1,
            next_cp_seq: 1,
            lanes: Vec::new(),
            tasks: Vec::new(),
            messages: Vec::new(),
            diffs: Vec::new(),
            checkpoints: existing_checkpoints,
        };

        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            let parts = split_escaped(line);
            match parts.first().map(String::as_str) {
                Some("HDR") if parts.len() >= 11 => {
                    st.project_name = parts[1].clone();
                    st.active_branch = parts[2].clone();
                    st.active_checkpoint = parts[3].clone();
                    st.token_budget = parts[4].parse().unwrap_or(80_000);
                    st.ultrawork_active = parts[5] == "1";
                    st.next_lane_num = parts[6].parse().unwrap_or(1);
                    st.next_task_num = parts[7].parse().unwrap_or(1);
                    st.next_msg_seq = parts[8].parse().unwrap_or(1);
                    st.next_cp_seq = parts[9].parse().unwrap_or(1);
                    st.bus_identity = parts[10].clone();
                }
                Some("LANE") if parts.len() >= 14 => {
                    st.lanes.push(AgentLane {
                        id: parts[1].clone(),
                        name: parts[2].clone(),
                        role: AgentRole::parse(&parts[3]),
                        profile: ModelProfile::parse(&parts[4]),
                        worktree: parts[5].clone(),
                        state: LaneState::parse(&parts[6]),
                        current_task: parts[7].clone(),
                        hitl_reason: parts[8].clone(),
                        tokens_in: parts[9].parse().unwrap_or(0),
                        tokens_out: parts[10].parse().unwrap_or(0),
                        turns: parts[11].parse().unwrap_or(0),
                        max_turns: parts[12].parse().unwrap_or(16),
                        loop_strikes: parts[13].parse().unwrap_or(0),
                        terminal_lines: Vec::new(),
                    });
                }
                Some("TLOG") if parts.len() >= 3 => {
                    if let Some(l) = st.lanes.iter_mut().find(|l| l.id == parts[1]) {
                        l.push_log(parts[2].clone());
                    }
                }
                Some("TASK") if parts.len() >= 9 => {
                    let deps = if parts[5].is_empty() {
                        Vec::new()
                    } else {
                        parts[5].split(',').map(String::from).collect()
                    };
                    st.tasks.push(DagTask {
                        id: parts[1].clone(),
                        title: parts[2].clone(),
                        stage: parts[3].parse().unwrap_or(0),
                        lane_id: parts[4].clone(),
                        depends_on: deps,
                        status: TaskStatus::parse(&parts[6]),
                        gate_cmd: parts[7].clone(),
                        tokens_used: parts[8].parse().unwrap_or(0),
                    });
                }
                Some("MSG") if parts.len() >= 7 => {
                    st.messages.push(BusMessage {
                        seq: parts[1].parse().unwrap_or(0),
                        from: parts[2].clone(),
                        to: parts[3].clone(),
                        topic: parts[4].clone(),
                        body: parts[5].clone(),
                        live_dispatched: parts[6] == "1",
                    });
                }
                Some("DIFF") if parts.len() >= 7 => {
                    st.diffs.push(DiffFile {
                        path: parts[2].clone(),
                        lane_id: parts[3].clone(),
                        additions: parts[4].parse().unwrap_or(0),
                        deletions: parts[5].parse().unwrap_or(0),
                        accepted: parts[6] == "1",
                        lines: Vec::new(),
                    });
                }
                Some("DLINE") if parts.len() >= 7 => {
                    let fi: usize = parts[1].parse().unwrap_or(usize::MAX);
                    if let Some(df) = st.diffs.get_mut(fi) {
                        let kind = match parts[3].as_str() {
                            "H" => DiffKind::Hunk,
                            "A" => DiffKind::Add,
                            "D" => DiffKind::Del,
                            _ => DiffKind::Context,
                        };
                        df.lines.push(DiffLine {
                            line_no: parts[2].parse().unwrap_or(0),
                            kind,
                            text: parts[4].clone(),
                            note: if parts[5].is_empty() { None } else { Some(parts[5].clone()) },
                            note_sent: parts[6] == "1",
                        });
                    }
                }
                _ => {}
            }
        }
        if st.lanes.is_empty() {
            return Err(String::from("snapshot has zero lanes"));
        }
        Ok(st)
    }
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\p"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn split_escaped(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => cur.push('\\'),
                Some('p') => cur.push('|'),
                Some('n') => cur.push('\n'),
                Some(other) => cur.push(other),
                None => break,
            }
        } else if ch == '|' {
            out.push(core::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    out.push(cur);
    out
}

/// Formats a 64-bit `fmonto` commit number compactly (`g2#28` or `#28`).
pub fn format_commit_short(cno: u64) -> String {
    let gen = cno >> 32;
    let seq = cno & 0xFFFF_FFFF;
    if gen > 0 {
        format!("g{gen}#{seq}")
    } else {
        format!("#{seq}")
    }
}
