//! OS-Native Semantic Control v3 tree builder (`<= 96` nodes across ALL 5 tabs, strictly
//! in-bounds pairwise non-overlapping rects, reserved `NID_APP_CTL` `id=1`, `CAP_*` bits,
//! `ScrollArea` parents, declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router
//! for `AgentHerd`.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use fmonto::env::Env;

use crate::layout::{
    self, APP_CTL_RECT, DAG_LEFT_HDR, LEFT_PANE_HDR, RIGHT_PANE_HDR, STATUS_RECT, VISIBLE_CPS,
    VISIBLE_DIFF_FILES, VISIBLE_DIFF_LINES, VISIBLE_LANES, VISIBLE_MSGS, VISIBLE_TASKS,
};
use crate::model::{
    AgentRole, LaneState, ModelProfile, WorkspaceTab, APP_VERSION, MAX_TASKS,
};
use crate::os_bridge::OsBridge;
use crate::store::{now_ms, HerdController, BUS_TOPICS};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_NAV_TAB_BASE: u32 = 10; // 10..14
pub const NID_STAT_FLEET: u32 = 16;
pub const NID_STAT_BUDGET: u32 = 17;
pub const NID_QUICK_SAVE: u32 = 18;

pub const NID_ACTION_BASE: u32 = 20; // 20..24
pub const NID_INPUT_BAR: u32 = 26;
pub const NID_INPUT_SUBMIT: u32 = 27;

// Tab 0: Cockpit
pub const NID_LANE_SCROLL: u32 = 29;
pub const NID_LANE_BASE: u32 = 30; // 30..37
pub const NID_LANE_DETAIL: u32 = 38;
pub const NID_LANE_TERM: u32 = 39;
pub const NID_LANE_FOOTER_BASE: u32 = 40; // 40..42

// Tab 1: UltraWork DAG
pub const NID_DAG_SCROLL: u32 = 49;
pub const NID_TASK_BASE: u32 = 50; // 50..57
pub const NID_DAG_INSPECTOR: u32 = 58;
pub const NID_DAG_FOOTER_BASE: u32 = 59; // 59..60

// Tab 2: AgentBus
pub const NID_BUS_PEER_SCROLL: u32 = 61;
pub const NID_BUS_STATUS: u32 = 62;
pub const NID_BUS_MSG_SCROLL: u32 = 63;
pub const NID_BUS_PEER_BASE: u32 = 64; // 64..71
pub const NID_BUS_MSG_BASE: u32 = 72; // 72..81
pub const NID_BUS_FOOTER_BASE: u32 = 82; // 82..84

// Tab 3: Diff Review
pub const NID_DIFF_FILE_SCROLL: u32 = 88;
pub const NID_DIFF_FILE_BASE: u32 = 90; // 90..93
pub const NID_DIFF_SUMMARY: u32 = 94;
pub const NID_DIFF_LINE_SCROLL: u32 = 95;
pub const NID_DIFF_LINE_BASE: u32 = 96; // 96..105
pub const NID_DIFF_FOOTER_BASE: u32 = 106; // 106..108

// Tab 4: TimeMachine
pub const NID_CP_SCROLL: u32 = 109;
pub const NID_CP_BASE: u32 = 110; // 110..117
pub const NID_TM_DETAIL: u32 = 118;
pub const NID_TM_TIER2: u32 = 119;
pub const NID_TM_FOOTER_BASE: u32 = 120; // 120..122

pub const NID_STATUS: u32 = 140;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<cockpit|ultrawork|agentbus|diff|timemachine>",
        summary: "Switch active AgentHerd workspace tab",
    },
    CommandSpec {
        verb: "lane.spawn",
        args: "[name]",
        summary: "Spawn a new Herdr/Orca worker lane",
    },
    CommandSpec {
        verb: "lane.select",
        args: "<idx>",
        summary: "Select worker lane by index, id, or name",
    },
    CommandSpec {
        verb: "lane.approve",
        args: "",
        summary: "Approve HITL gate on selected lane",
    },
    CommandSpec {
        verb: "lane.ack",
        args: "",
        summary: "Acknowledge Done or toggle selected lane state",
    },
    CommandSpec {
        verb: "lane.model",
        args: "[profile]",
        summary: "Cycle or set zero-secret X-FMOS-Profile model route",
    },
    CommandSpec {
        verb: "lane.kill",
        args: "",
        summary: "Terminate selected worker lane",
    },
    CommandSpec {
        verb: "lane.prompt",
        args: "<TEXT>",
        summary: "Send prompt or !shell command to selected lane",
    },
    CommandSpec {
        verb: "dag.step",
        args: "[steps]",
        summary: "Advance OmO UltraWork DAG scheduler",
    },
    CommandSpec {
        verb: "dag.add",
        args: "<TITLE>",
        summary: "Add new task to UltraWork DAG",
    },
    CommandSpec {
        verb: "dag.select",
        args: "<idx>",
        summary: "Select DAG task by index or task id",
    },
    CommandSpec {
        verb: "bus.probe",
        args: "",
        summary: "Probe live fmos-bus identity and peers",
    },
    CommandSpec {
        verb: "bus.poll",
        args: "",
        summary: "Poll fmos-bus incoming message inbox",
    },
    CommandSpec {
        verb: "bus.topic",
        args: "[topic]",
        summary: "Cycle or set active fmos-bus publish topic",
    },
    CommandSpec {
        verb: "bus.peer",
        args: "<idx|name>",
        summary: "Select target fmos-bus peer",
    },
    CommandSpec {
        verb: "bus.send",
        args: "<BODY>",
        summary: "Send message to selected fmos-bus peer",
    },
    CommandSpec {
        verb: "bus.export_host",
        args: "[name]",
        summary: "Request Tier-2 host .fmsave VM snapshot",
    },
    CommandSpec {
        verb: "diff.file",
        args: "<idx>",
        summary: "Select workspace diff file by index or path",
    },
    CommandSpec {
        verb: "diff.line",
        args: "<idx>",
        summary: "Select line in active diff file",
    },
    CommandSpec {
        verb: "diff.annotate",
        args: "<NOTE>",
        summary: "Attach inline Orca review critique to line",
    },
    CommandSpec {
        verb: "diff.send_review",
        args: "",
        summary: "Send unsent review notes to owning agent",
    },
    CommandSpec {
        verb: "diff.accept",
        args: "",
        summary: "Toggle patch acceptance on active diff file",
    },
    CommandSpec {
        verb: "tm.save",
        args: "[name]",
        summary: "Save crash-safe fmonto v1.0 checkpoint",
    },
    CommandSpec {
        verb: "tm.restore",
        args: "[idx]",
        summary: "Restore selected or indexed/named checkpoint",
    },
    CommandSpec {
        verb: "tm.fork",
        args: "[name]",
        summary: "Fork new experiment branch from checkpoint",
    },
    CommandSpec {
        verb: "tm.verify",
        args: "",
        summary: "Verify fmonto CRC32C block integrity",
    },
    CommandSpec {
        verb: "tm.export",
        args: "[path]",
        summary: "Export portable .herd swarm bundle",
    },
    CommandSpec {
        verb: "tm.import",
        args: "[path]",
        summary: "Import portable .herd swarm bundle",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down>",
        summary: "Scroll active tab list or selection",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Summarize available AgentHerd commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full fleet, DAG, bus, and checkpoint status",
    },
];

pub fn tab_slug(tab: WorkspaceTab) -> &'static str {
    match tab {
        WorkspaceTab::Cockpit => "cockpit",
        WorkspaceTab::UltraWork => "ultrawork",
        WorkspaceTab::AgentBus => "agentbus",
        WorkspaceTab::DiffReview => "diff",
        WorkspaceTab::TimeMachine => "timemachine",
    }
}

fn parse_tab_arg(arg: &str) -> Option<WorkspaceTab> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "cockpit" | "lanes" | "herdr" => Some(WorkspaceTab::Cockpit),
        "ultrawork" | "dag" | "omo" => Some(WorkspaceTab::UltraWork),
        "agentbus" | "bus" | "fmos-bus" => Some(WorkspaceTab::AgentBus),
        "diff" | "diffreview" | "diff_review" | "review" | "orca" => Some(WorkspaceTab::DiffReview),
        "timemachine" | "time_machine" | "tm" | "checkpoints" | "fmonto" => {
            Some(WorkspaceTab::TimeMachine)
        }
        _ => None,
    }
}

/// Builds the compact `<= 8 KiB` Semantic Control v3 JSON schema for `AgentHerd`.
pub fn schema_json<E: Env + Clone>(ctrl: &HerdController<E>) -> String {
    let tree = build_semantic_tree(ctrl);
    format_schema_json("agentherd", APP_VERSION, COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst` (used when
/// bridging `dispatch_semantic_act_logged` / `dispatch_action_logged` with `HerdController`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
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
                &e.detail,
            );
        }
    }
}

pub fn action_labels_for_tab(tab: WorkspaceTab) -> ([&'static str; 5], &'static str, &'static str) {
    match tab {
        WorkspaceTab::Cockpit => (
            [
                "Spawn Worker Lane",
                "Approve HITL Gate",
                "Ack Done / Toggle",
                "Cycle Model Profile",
                "Kill Selected Lane",
            ],
            "Prompt or !shell Command for Selected Lane",
            "Send Prompt",
        ),
        WorkspaceTab::UltraWork => (
            [
                "Run UltraWork Step",
                "Add DAG Task",
                "Approve HITL Gate",
                "Cycle Lane Model",
                "Save DAG Checkpoint",
            ],
            "New DAG Task Title",
            "Add Task",
        ),
        WorkspaceTab::AgentBus => (
            [
                "Probe fmos-bus Live",
                "Poll Bus Inbox",
                "Cycle Bus Topic",
                "Send Host .fmsave",
                "Save Bus Checkpoint",
            ],
            "AgentBus Message Body",
            "Send Bus",
        ),
        WorkspaceTab::DiffReview => (
            [
                "Annotate Selected Line",
                "Send Review To Agent",
                "Toggle Accept Patch",
                "Probe fmos-bus Live",
                "Save Diff Checkpoint",
            ],
            "Orca Inline Review Critique",
            "Add Note",
        ),
        WorkspaceTab::TimeMachine => (
            [
                "Save Checkpoint",
                "Restore Checkpoint",
                "Fork New Branch",
                "Verify CRC32C Blocks",
                "Export Bundle",
            ],
            "Checkpoint or Fork Branch Name",
            "Save CP",
        ),
    }
}

pub fn build_semantic_tree<E: Env + Clone>(ctrl: &HerdController<E>) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let s = &ctrl.swarm;

    // Reserved root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let ctl_summary = format!(
        "tab={} br={} lanes={} dag={}/{} bus={} cp={}",
        tab_slug(ctrl.active_tab),
        s.active_branch,
        s.lanes.len(),
        s.done_task_count(),
        s.tasks.len(),
        if s.bus_online { "on" } else { "local" },
        s.active_checkpoint,
    );
    tree.app_control(APP_CTL_RECT, "AgentHerd Control", &ctl_summary);

    // Row 1: 5 workspace tabs + 2 telemetry pills + quick save
    for (i, tab) in WorkspaceTab::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_NAV_TAB_BASE + i as u32,
            layout::nav_tab_rect(i),
            tab.semantic_label(),
            ctrl.active_tab == tab,
            false,
        );
    }

    let fleet_v = format!(
        "W:{} B:{} D:{} I:{}",
        s.count_state(LaneState::Working),
        s.count_state(LaneState::Blocked),
        s.count_state(LaneState::Done),
        s.count_state(LaneState::Idle),
    );
    let budget_v = format!("{}% ({})", s.budget_pct(), s.format_cost_usd());
    tree.label_val(NID_STAT_FLEET, layout::stat_fleet_pill(), "Herdr Fleet State", &fleet_v);
    tree.label_val(NID_STAT_BUDGET, layout::stat_budget_pill(), "Token Budget", &budget_v);
    tree.button(
        NID_QUICK_SAVE,
        layout::btn_quick_save(),
        "Quick Save fmonto Checkpoint",
        true,
        false,
    );

    // Row 2: Contextual toolbar + input bar
    let (act_labels, input_lbl, submit_lbl) = action_labels_for_tab(ctrl.active_tab);
    for (i, lbl) in act_labels.iter().enumerate() {
        tree.button(NID_ACTION_BASE + i as u32, layout::action_btn(i), lbl, true, false);
    }
    tree.textbox(
        NID_INPUT_BAR,
        layout::input_bar_rect(),
        input_lbl,
        &ctrl.input_text,
        ctrl.input_focused,
    );
    tree.button(NID_INPUT_SUBMIT, layout::btn_input_submit(), submit_lbl, true, false);

    // Tab Body (with ScrollArea parent nodes for hierarchical v3 navigation + CAP_SCROLL)
    match ctrl.active_tab {
        WorkspaceTab::Cockpit => {
            let lane_pos = format!(
                "{}/{}",
                ctrl.selected_lane.saturating_add(1).min(s.lanes.len()),
                s.lanes.len()
            );
            tree.scrollarea(NID_LANE_SCROLL, LEFT_PANE_HDR, "Worker Lanes List", &lane_pos);
            for (i, lane) in s.lanes.iter().take(VISIBLE_LANES).enumerate() {
                let lbl = format!("Lane {} [{}] {}", lane.id, lane.state.tag(), lane.name);
                let val = format!(
                    "{} | {} | {} tok",
                    lane.profile.profile_id(),
                    lane.worktree,
                    lane.total_tokens()
                );
                tree.list_item_in(
                    NID_LANE_BASE + i as u32,
                    NID_LANE_SCROLL,
                    layout::lane_card_rect(i),
                    &lbl,
                    &val,
                    i == ctrl.selected_lane,
                );
            }
            let detail_val = s
                .lanes
                .get(ctrl.selected_lane)
                .map(|l| {
                    format!(
                        "{} [{}] {} ({})",
                        l.name,
                        l.state.tag(),
                        l.profile.profile_id(),
                        l.current_task
                    )
                })
                .unwrap_or_else(|| String::from("No lane"));
            let term_val = s
                .lanes
                .get(ctrl.selected_lane)
                .and_then(|l| l.terminal_lines.last())
                .cloned()
                .unwrap_or_else(|| String::from("No output"));
            tree.panel(
                NID_LANE_DETAIL,
                layout::lane_detail_card(),
                "Selected Lane Overview",
                &detail_val,
            );
            tree.scrollarea(
                NID_LANE_TERM,
                layout::lane_terminal_rect(),
                "Live fmmux / Bus Terminal",
                &term_val,
            );
            tree.button(
                NID_LANE_FOOTER_BASE,
                layout::lane_footer_btn(0),
                "Approve HITL Gate",
                true,
                false,
            );
            tree.button(
                NID_LANE_FOOTER_BASE + 1,
                layout::lane_footer_btn(1),
                "Run UltraWork Step",
                true,
                false,
            );
            tree.button(
                NID_LANE_FOOTER_BASE + 2,
                layout::lane_footer_btn(2),
                "Probe fmos-bus Live",
                true,
                false,
            );
        }
        WorkspaceTab::UltraWork => {
            let dag_val = format!("{}/{} done", s.done_task_count(), s.tasks.len());
            tree.scrollarea(NID_DAG_SCROLL, DAG_LEFT_HDR, "UltraWork DAG Tasks", &dag_val);
            for (i, t) in s.tasks.iter().take(VISIBLE_TASKS).enumerate() {
                let lbl = format!("DAG {} [{}] {}", t.id, t.status.tag(), t.title);
                let val = format!("S{} lane={} deps={}", t.stage, t.lane_id, t.depends_on.join(","));
                tree.list_item_in(
                    NID_TASK_BASE + i as u32,
                    NID_DAG_SCROLL,
                    layout::dag_task_card_rect(i),
                    &lbl,
                    &val,
                    i == ctrl.selected_task,
                );
            }
            let insp = s
                .tasks
                .get(ctrl.selected_task)
                .map(|t| format!("{} [{}] lane={} gate={}", t.id, t.status.tag(), t.lane_id, t.gate_cmd))
                .unwrap_or_else(|| String::from("No task"));
            tree.panel(
                NID_DAG_INSPECTOR,
                layout::dag_inspector_panel(),
                "Selected DAG Task & Model Route",
                &insp,
            );
            tree.button(
                NID_DAG_FOOTER_BASE,
                layout::dag_footer_btn(0),
                "Advance UltraWork Step",
                true,
                false,
            );
            tree.button(
                NID_DAG_FOOTER_BASE + 1,
                layout::dag_footer_btn(1),
                "Save Branch Checkpoint",
                true,
                false,
            );
        }
        WorkspaceTab::AgentBus => {
            tree.scrollarea(
                NID_BUS_PEER_SCROLL,
                LEFT_PANE_HDR,
                "AgentBus Peer Roster",
                &format!("{} peers", s.bus_peers.len()),
            );
            let bstat = format!(
                "{} | id={} | peers={}",
                if s.bus_online { "ONLINE" } else { "LOCAL-SANDBOX" },
                s.bus_identity,
                s.bus_peers.len()
            );
            tree.panel(NID_BUS_STATUS, layout::bus_status_card(), "fmos-bus Status", &bstat);
            for (i, peer) in s.bus_peers.iter().take(8).enumerate() {
                let sel = i == (ctrl.bus_target_idx % s.bus_peers.len().max(1));
                tree.list_item_in(
                    NID_BUS_PEER_BASE + i as u32,
                    NID_BUS_PEER_SCROLL,
                    layout::bus_peer_btn(i),
                    &format!("Bus Peer: {peer}"),
                    if peer == "host" { "Tier-2 Host Broker" } else { "Guest Worker Peer" },
                    sel,
                );
            }
            tree.scrollarea(
                NID_BUS_MSG_SCROLL,
                RIGHT_PANE_HDR,
                "AgentBus Message Stream",
                &format!("{} msgs", s.messages.len()),
            );
            let start = s.messages.len().saturating_sub(VISIBLE_MSGS);
            for (i, m) in s.messages[start..].iter().enumerate() {
                tree.push_child(
                    NID_BUS_MSG_BASE + i as u32,
                    NID_BUS_MSG_SCROLL,
                    Role::Label,
                    ST_VISIBLE,
                    layout::bus_msg_row(i),
                    &format!("#{} {}->{} [{}]", m.seq, m.from, m.to, m.topic),
                    &m.body,
                );
            }
            let topic = BUS_TOPICS[ctrl.bus_topic_idx % BUS_TOPICS.len()];
            tree.button(
                NID_BUS_FOOTER_BASE,
                layout::bus_footer_btn(0),
                "Probe fmos-bus Live",
                true,
                false,
            );
            tree.button(
                NID_BUS_FOOTER_BASE + 1,
                layout::bus_footer_btn(1),
                &format!("Topic: {topic}"),
                true,
                false,
            );
            tree.button(
                NID_BUS_FOOTER_BASE + 2,
                layout::bus_footer_btn(2),
                "Request Host .fmsave",
                true,
                false,
            );
        }
        WorkspaceTab::DiffReview => {
            tree.scrollarea(
                NID_DIFF_FILE_SCROLL,
                LEFT_PANE_HDR,
                "Diff Workspace Files",
                &format!("{} files", s.diffs.len()),
            );
            for (i, df) in s.diffs.iter().take(VISIBLE_DIFF_FILES).enumerate() {
                let val = format!(
                    "+{} -{} lane={} {}",
                    df.additions,
                    df.deletions,
                    df.lane_id,
                    if df.accepted { "ACCEPTED" } else { "REVIEW" }
                );
                tree.list_item_in(
                    NID_DIFF_FILE_BASE + i as u32,
                    NID_DIFF_FILE_SCROLL,
                    layout::diff_file_rect(i),
                    &format!("Diff File: {}", df.path),
                    &val,
                    i == ctrl.selected_diff_file,
                );
            }
            let sum = s
                .diffs
                .get(ctrl.selected_diff_file)
                .and_then(|df| df.lines.get(ctrl.selected_diff_line))
                .map(|dl| format!("L{}: {}", dl.line_no, dl.note.as_deref().unwrap_or("(no note)")))
                .unwrap_or_else(|| String::from("No diff line"));
            tree.panel(
                NID_DIFF_SUMMARY,
                layout::diff_review_summary(),
                "Selected Line Annotation",
                &sum,
            );
            let cur_diff_lines = s
                .diffs
                .get(ctrl.selected_diff_file)
                .map(|df| df.lines.len())
                .unwrap_or(0);
            tree.scrollarea(
                NID_DIFF_LINE_SCROLL,
                RIGHT_PANE_HDR,
                "Diff File Lines",
                &format!(
                    "{}/{}",
                    ctrl.selected_diff_line.saturating_add(1).min(cur_diff_lines),
                    cur_diff_lines
                ),
            );
            if let Some(df) = s.diffs.get(ctrl.selected_diff_file) {
                for (i, dl) in df.lines.iter().take(VISIBLE_DIFF_LINES).enumerate() {
                    let lbl = format!("L{} {}", dl.line_no, if dl.note.is_some() { "[NOTE]" } else { "" });
                    tree.list_item_in(
                        NID_DIFF_LINE_BASE + i as u32,
                        NID_DIFF_LINE_SCROLL,
                        layout::diff_line_rect(i),
                        &lbl,
                        &dl.text,
                        i == ctrl.selected_diff_line,
                    );
                }
            }
            let accepted = s
                .diffs
                .get(ctrl.selected_diff_file)
                .map(|df| df.accepted)
                .unwrap_or(false);
            tree.button(
                NID_DIFF_FOOTER_BASE,
                layout::diff_footer_btn(0),
                "Add Review Note",
                true,
                false,
            );
            tree.button(
                NID_DIFF_FOOTER_BASE + 1,
                layout::diff_footer_btn(1),
                "Send Review To Agent",
                true,
                false,
            );
            tree.checkbox(
                NID_DIFF_FOOTER_BASE + 2,
                layout::diff_footer_btn(2),
                "Toggle Accept Patch",
                accepted,
                true,
            );
        }
        WorkspaceTab::TimeMachine => {
            tree.scrollarea(
                NID_CP_SCROLL,
                LEFT_PANE_HDR,
                "TimeMachine Checkpoints",
                &format!("{} saved", s.checkpoints.len()),
            );
            let start = s.checkpoints.len().saturating_sub(VISIBLE_CPS);
            for (i, cp) in s.checkpoints[start..].iter().enumerate() {
                let abs = start + i;
                let lbl = format!("CP {} [{}]", cp.name, cp.branch);
                let val = format!(
                    "DAG {}/{} | {} tok | {}",
                    cp.done_tasks, cp.total_tasks, cp.total_tokens, cp.note
                );
                tree.list_item_in(
                    NID_CP_BASE + i as u32,
                    NID_CP_SCROLL,
                    layout::cp_row_rect(i),
                    &lbl,
                    &val,
                    abs == ctrl.selected_cp,
                );
            }
            let cp_det = s
                .checkpoints
                .get(ctrl.selected_cp)
                .map(|c| format!("{} ({}) parent={} {}", c.name, c.branch, c.parent_id, c.note))
                .unwrap_or_else(|| String::from("No checkpoint"));
            let t2_det = s
                .checkpoints
                .get(ctrl.selected_cp)
                .map(|c| {
                    if c.tier2_fmsave_ref.is_empty() {
                        String::from("Tier-2 .fmsave ready via fmos-bus -> host")
                    } else {
                        format!("Linked .fmsave: {}", c.tier2_fmsave_ref)
                    }
                })
                .unwrap_or_else(|| String::from("Tier-2 ready"));
            tree.panel(
                NID_TM_DETAIL,
                layout::tm_detail_card(),
                "Tier-1 fmonto v1.0 Checkpoint",
                &cp_det,
            );
            tree.panel(
                NID_TM_TIER2,
                layout::tm_tier2_card(),
                "Tier-2 Host .fmsave Bridge",
                &t2_det,
            );
            tree.button(
                NID_TM_FOOTER_BASE,
                layout::tm_footer_btn(0),
                "Restore Selected Checkpoint",
                true,
                false,
            );
            tree.button(
                NID_TM_FOOTER_BASE + 1,
                layout::tm_footer_btn(1),
                "Fork Branch From Checkpoint",
                true,
                false,
            );
            tree.button(
                NID_TM_FOOTER_BASE + 2,
                layout::tm_footer_btn(2),
                "Import Bundle (.herd)",
                true,
                false,
            );
        }
    }

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &ctrl.status);
    tree
}

fn scroll_specific_index(cur: &mut usize, len: usize, dir: &str) -> bool {
    if len == 0 {
        return false;
    }
    let d = dir.trim();
    if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("prev") {
        *cur = cur.saturating_sub(1);
    } else if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("next") {
        *cur = (*cur + 1).min(len - 1);
    } else if d.eq_ignore_ascii_case("page_up") {
        *cur = cur.saturating_sub(3);
    } else if d.eq_ignore_ascii_case("page_down") {
        *cur = (*cur + 3).min(len - 1);
    } else if d.eq_ignore_ascii_case("top") || d.eq_ignore_ascii_case("home") {
        *cur = 0;
    } else if d.eq_ignore_ascii_case("bottom") || d.eq_ignore_ascii_case("end") {
        *cur = len - 1;
    } else if let Ok(delta) = d.parse::<i32>() {
        if delta < 0 {
            *cur = cur.saturating_sub((-delta) as usize);
        } else if delta > 0 {
            *cur = (*cur + (delta as usize)).min(len - 1);
        } else {
            return false;
        }
    } else {
        return false;
    }
    true
}

/// Dispatches all `NID_APP_CTL` (`id=1`) Semantic Control v3 commands across all 5 tabs.
pub fn handle_app_command<E: Env + Clone>(
    ctrl: &mut HerdController<E>,
    bridge: &mut dyn OsBridge,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "cmd.empty", "agentherd", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tab") {
        let Some(tab) = parse_tab_arg(args) else {
            ctrl.status = format!("Unknown tab: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "tab", args, "unknown tab");
            return SemanticOutcome::Unsupported;
        };
        ctrl.active_tab = tab;
        ctrl.input_focused = false;
        ctrl.status = format!("Switched to {}", tab.label(ctrl.korean));
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "tab", tab_slug(tab), tab.semantic_label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.spawn") {
        let name_kv = parse_kv_arg(args, "name");
        let role = parse_kv_arg(args, "role")
            .map(AgentRole::parse)
            .unwrap_or(AgentRole::Coder);
        let profile = parse_kv_arg(args, "profile")
            .map(ModelProfile::parse)
            .unwrap_or(ModelProfile::CodexFast);
        let name_opt = if let Some(n) = name_kv {
            Some(n)
        } else if !args.is_empty() && !args.contains('=') {
            Some(args)
        } else {
            None
        };
        return match ctrl.spawn_lane(name_opt, role, profile) {
            Ok(_) => SemanticOutcome::Ok,
            Err(_) => SemanticOutcome::Unsupported,
        };
    }

    if verb_eq(verb, "lane.select") {
        let idx = if let Ok(i) = args.parse::<usize>() {
            (i < ctrl.swarm.lanes.len()).then_some(i)
        } else {
            ctrl.swarm
                .lanes
                .iter()
                .position(|l| l.id.eq_ignore_ascii_case(args) || l.name.eq_ignore_ascii_case(args))
        };
        let Some(i) = idx else {
            ctrl.status = format!("Lane not found: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "lane.select", args, "not found");
            return SemanticOutcome::Unsupported;
        };
        ctrl.selected_lane = i;
        let lid = ctrl.swarm.lanes[i].id.clone();
        let lname = ctrl.swarm.lanes[i].name.clone();
        ctrl.status = format!("Selected lane {i}: {lname} ({lid})");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "lane.select", &lid, &lname);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.approve") {
        ctrl.approve_selected_hitl(bridge);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.ack") {
        ctrl.ack_selected_done();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.model") {
        if args.is_empty() {
            ctrl.cycle_selected_profile();
        } else if let Some(lane) = ctrl.swarm.lanes.get_mut(ctrl.selected_lane) {
            let prof = ModelProfile::parse(args);
            lane.profile = prof;
            let pid = prof.profile_id();
            let lid = lane.id.clone();
            let lname = lane.name.clone();
            lane.push_log(format!("[router] Set X-FMOS-Profile -> {pid} (zero-secret)"));
            ctrl.status = format!("{lname} model route -> {pid}");
            ctrl.status_alert = false;
            ctrl.sem_log.log_state(now_ms(), "lane.model", &lid, pid);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.kill") {
        if ctrl.swarm.lanes.len() <= 1 {
            ctrl.remove_selected_lane();
            return SemanticOutcome::Unsupported;
        }
        ctrl.remove_selected_lane();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lane.prompt") {
        if args.is_empty() && ctrl.input_text.trim().is_empty() {
            ctrl.status = String::from("Usage: lane.prompt <TEXT>");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "lane.prompt", "empty", "missing prompt text");
            return SemanticOutcome::Unsupported;
        }
        let ov = if args.is_empty() { None } else { Some(args) };
        ctrl.send_prompt_to_selected(bridge, ov);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dag.step") {
        let steps = if args.is_empty() {
            1
        } else {
            match args.parse::<usize>() {
                Ok(n) if (1..=8).contains(&n) => n,
                _ => {
                    ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "dag.step", args, "invalid step count");
                    return SemanticOutcome::Unsupported;
                }
            }
        };
        for _ in 0..steps {
            ctrl.run_ultrawork_step();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dag.add") {
        if ctrl.swarm.tasks.len() >= MAX_TASKS {
            ctrl.add_dag_task(if args.is_empty() { None } else { Some(args) });
            return SemanticOutcome::Unsupported;
        }
        let title = if args.is_empty() { None } else { Some(args) };
        ctrl.add_dag_task(title);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dag.select") {
        let idx = if let Ok(i) = args.parse::<usize>() {
            (i < ctrl.swarm.tasks.len()).then_some(i)
        } else {
            ctrl.swarm
                .tasks
                .iter()
                .position(|t| t.id.eq_ignore_ascii_case(args))
        };
        let Some(i) = idx else {
            ctrl.status = format!("DAG task not found: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "dag.select", args, "not found");
            return SemanticOutcome::Unsupported;
        };
        ctrl.selected_task = i;
        let tid = ctrl.swarm.tasks[i].id.clone();
        let ttitle = ctrl.swarm.tasks[i].title.clone();
        ctrl.status = format!("Selected DAG task {tid}: {ttitle}");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "dag.select", &tid, &ttitle);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.probe") {
        ctrl.probe_fmos_bus(bridge);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.poll") {
        ctrl.poll_bus_inbox(bridge);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.topic") {
        if args.is_empty() {
            ctrl.bus_topic_idx = (ctrl.bus_topic_idx + 1) % BUS_TOPICS.len();
        } else if let Ok(i) = args.parse::<usize>() {
            if i >= BUS_TOPICS.len() {
                ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "bus.topic", args, "out of bounds");
                return SemanticOutcome::Unsupported;
            }
            ctrl.bus_topic_idx = i;
        } else if let Some(i) = BUS_TOPICS.iter().position(|t| t.eq_ignore_ascii_case(args)) {
            ctrl.bus_topic_idx = i;
        } else {
            ctrl.status = format!("Unknown bus topic: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "bus.topic", args, "unknown topic");
            return SemanticOutcome::Unsupported;
        }
        let topic = BUS_TOPICS[ctrl.bus_topic_idx];
        ctrl.status = format!("Bus topic -> {topic}");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "bus.topic", topic, "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.peer") {
        if args.is_empty() {
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "bus.peer", "empty", "missing peer");
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(i) = args.parse::<usize>() {
            (i < ctrl.swarm.bus_peers.len()).then_some(i)
        } else {
            ctrl.swarm
                .bus_peers
                .iter()
                .position(|p| p.eq_ignore_ascii_case(args))
        };
        let Some(i) = idx else {
            ctrl.status = format!("Bus peer not found: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "bus.peer", args, "not found");
            return SemanticOutcome::Unsupported;
        };
        ctrl.bus_target_idx = i;
        let peer = ctrl.swarm.bus_peers[i].clone();
        ctrl.status = format!("Bus peer -> {peer}");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "bus.peer", &peer, "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.send") {
        let body = if args.is_empty() { None } else { Some(args) };
        ctrl.send_bus_console_msg(bridge, body);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bus.export_host") {
        let snap = if args.is_empty() { None } else { Some(args) };
        ctrl.request_host_fmsave(bridge, snap);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff.file") {
        let idx = if let Ok(i) = args.parse::<usize>() {
            (i < ctrl.swarm.diffs.len()).then_some(i)
        } else {
            let q = args.to_ascii_lowercase();
            ctrl.swarm
                .diffs
                .iter()
                .position(|df| df.path.to_ascii_lowercase().contains(&q))
        };
        let Some(i) = idx else {
            ctrl.status = format!("Diff file not found: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "diff.file", args, "not found");
            return SemanticOutcome::Unsupported;
        };
        ctrl.selected_diff_file = i;
        ctrl.selected_diff_line = 0;
        let path = ctrl.swarm.diffs[i].path.clone();
        ctrl.status = format!("Selected diff file: {path}");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "diff.file", &path, "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff.line") {
        let Some(df) = ctrl.swarm.diffs.get(ctrl.selected_diff_file) else {
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "diff.line", args, "no diff file");
            return SemanticOutcome::Unsupported;
        };
        let idx = if let Ok(i) = args.parse::<usize>() {
            (i < df.lines.len()).then_some(i)
        } else if let Some(rest) = args.strip_prefix('L').or_else(|| args.strip_prefix('l')) {
            rest.parse::<u32>()
                .ok()
                .and_then(|lno| df.lines.iter().position(|dl| dl.line_no == lno))
        } else {
            None
        };
        let Some(i) = idx else {
            ctrl.status = format!("Diff line out of range: {args}");
            ctrl.status_alert = true;
            ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "diff.line", args, "out of range");
            return SemanticOutcome::Unsupported;
        };
        ctrl.selected_diff_line = i;
        let lno = df.lines[i].line_no;
        let path = df.path.clone();
        ctrl.status = format!("Selected {path}:L{lno}");
        ctrl.status_alert = false;
        ctrl.sem_log.log_state(now_ms(), "diff.line", &format!("{path}:L{lno}"), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff.annotate") {
        let note = if args.is_empty() { None } else { Some(args) };
        ctrl.annotate_selected_diff_line(note);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff.send_review") {
        ctrl.send_review_notes_to_agent(bridge);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "diff.accept") {
        ctrl.accept_selected_diff();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tm.save") {
        let nm = if args.is_empty() { "cmd-snap" } else { args };
        return match ctrl.save_checkpoint(nm, "Semantic command checkpoint") {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                ctrl.status = format!("Save error: {e}");
                ctrl.status_alert = true;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tm.restore") {
        if args.is_empty() {
            if ctrl.swarm.checkpoints.get(ctrl.selected_cp).is_none() {
                ctrl.restore_selected_checkpoint();
                return SemanticOutcome::Unsupported;
            }
            ctrl.restore_selected_checkpoint();
            return if ctrl.status_alert {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::Ok
            };
        }
        if let Ok(idx) = args.parse::<usize>() {
            let Some(cp_id) = ctrl.swarm.checkpoints.get(idx).map(|c| c.id.clone()) else {
                ctrl.status = format!("Checkpoint index out of range: {idx}");
                ctrl.status_alert = true;
                ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "tm.restore", args, "index out of range");
                return SemanticOutcome::Unsupported;
            };
            ctrl.selected_cp = idx;
            return match ctrl.restore_checkpoint_by_id(&cp_id) {
                Ok(_) => SemanticOutcome::Ok,
                Err(e) => {
                    ctrl.status = format!("Restore error: {e}");
                    ctrl.status_alert = true;
                    SemanticOutcome::Unsupported
                }
            };
        }
        return match ctrl.restore_checkpoint_by_id(args) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                ctrl.status = format!("Restore error: {e}");
                ctrl.status_alert = true;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tm.fork") {
        let br = if args.is_empty() { None } else { Some(args) };
        return match ctrl.fork_from_selected(br) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                ctrl.status = format!("Fork error: {e}");
                ctrl.status_alert = true;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tm.verify") {
        return if ctrl.verify_store() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "tm.export") {
        let path = if args.is_empty() { None } else { Some(args) };
        return match ctrl.export_bundle(bridge, path) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                ctrl.status = format!("Export error: {e}");
                ctrl.status_alert = true;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tm.import") {
        let path = if args.is_empty() { None } else { Some(args) };
        return match ctrl.import_bundle(bridge, path) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                ctrl.status = format!("Import error: {e}");
                ctrl.status_alert = true;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "scroll") {
        if ctrl.scroll_list_by_direction(args) {
            return SemanticOutcome::Ok;
        }
        ctrl.status = format!("Usage: scroll <up|down|top|bottom>");
        ctrl.status_alert = true;
        ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "scroll", args, "invalid direction");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        ctrl.status = String::from(
            "Cmds: tab | lane.{spawn,select,approve,ack,model,kill,prompt} | dag.{step,add,select} | bus.{probe,poll,topic,peer,send,export_host} | diff.{file,line,annotate,send_review,accept} | tm.{save,restore,fork,verify,export,import} | scroll | status | schema | help",
        );
        ctrl.status_alert = false;
        ctrl.sem_log.log_cmd(now_ms(), LogActor::Agent, 0, "help", "agentherd", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(ctrl);
        ctrl.status = format!("schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        ctrl.status_alert = false;
        ctrl.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "schema",
            "agentherd",
            &format!("{}B", js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let s = &ctrl.swarm;
        let summary = format!(
            "tab={} br={} lanes={}(W{} B{} D{} I{}) dag={}/{} tok={}/{} bus={} cp={}",
            tab_slug(ctrl.active_tab),
            s.active_branch,
            s.lanes.len(),
            s.count_state(LaneState::Working),
            s.count_state(LaneState::Blocked),
            s.count_state(LaneState::Done),
            s.count_state(LaneState::Idle),
            s.done_task_count(),
            s.tasks.len(),
            s.total_tokens(),
            s.token_budget,
            if s.bus_online { "online" } else { "local" },
            s.active_checkpoint,
        );
        ctrl.status = summary.clone();
        ctrl.status_alert = false;
        ctrl.sem_log.log_cmd(now_ms(), LogActor::Agent, 0, "status", "agentherd", &summary);
        return SemanticOutcome::Ok;
    }

    ctrl.status = format!("Unknown command: {}", raw.trim());
    ctrl.status_alert = true;
    ctrl.sem_log.log_error(now_ms(), NID_APP_CTL, "cmd.unknown", verb, raw.trim());
    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act<E: Env + Clone>(
    ctrl: &mut HerdController<E>,
    bridge: &mut dyn OsBridge,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                handle_app_command(ctrl, bridge, raw)
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_NAV_TAB_BASE..NID_NAV_TAB_BASE + 5).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ctrl.active_tab = WorkspaceTab::from_index((n - NID_NAV_TAB_BASE) as usize);
                ctrl.input_focused = false;
                ctrl.status = format!("Switched to {}", ctrl.active_tab.label(ctrl.korean));
                ctrl.status_alert = false;
                ctrl.sem_log.log_state(
                    now_ms(),
                    "tab",
                    tab_slug(ctrl.active_tab),
                    ctrl.active_tab.semantic_label(),
                );
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_QUICK_SAVE => match action {
            SemanticAction::Invoke => {
                let name = if ctrl.input_text.trim().is_empty() {
                    String::from("quick-save")
                } else {
                    ctrl.input_text.clone()
                };
                if let Err(e) = ctrl.save_checkpoint(&name, "Quick toolbar snapshot") {
                    ctrl.status = format!("Save error: {e}");
                    ctrl.status_alert = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INPUT_BAR => match action {
            SemanticAction::SetValue(v) => {
                ctrl.input_focused = true;
                ctrl.input_text.clear();
                ctrl.input_text.push_str(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                ctrl.input_focused = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INPUT_SUBMIT => match action {
            SemanticAction::Invoke => {
                submit_input_for_tab(ctrl, bridge);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_ACTION_BASE..NID_ACTION_BASE + 5).contains(&n) => match action {
            SemanticAction::Invoke => {
                run_action_button(ctrl, bridge, (n - NID_ACTION_BASE) as usize);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LANE_SCROLL | NID_LANE_TERM => match action {
            SemanticAction::Scroll(dir) => {
                if scroll_specific_index(&mut ctrl.selected_lane, ctrl.swarm.lanes.len(), dir) {
                    ctrl.sem_log.log_state(now_ms(), "scroll", "lanes", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_LANE_BASE..NID_LANE_BASE + VISIBLE_LANES as u32).contains(&n) => {
            let idx = (n - NID_LANE_BASE) as usize;
            if idx >= ctrl.swarm.lanes.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    ctrl.selected_lane = idx;
                    let lid = ctrl.swarm.lanes[idx].id.clone();
                    ctrl.sem_log.log_state(now_ms(), "lane.select", &lid, "ui");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_LANE_FOOTER_BASE => match action {
            SemanticAction::Invoke => {
                ctrl.approve_selected_hitl(bridge);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_LANE_FOOTER_BASE + 1 => match action {
            SemanticAction::Invoke => {
                ctrl.run_ultrawork_step();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_LANE_FOOTER_BASE + 2 => match action {
            SemanticAction::Invoke => {
                ctrl.probe_fmos_bus(bridge);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DAG_SCROLL => match action {
            SemanticAction::Scroll(dir) => {
                if scroll_specific_index(&mut ctrl.selected_task, ctrl.swarm.tasks.len(), dir) {
                    ctrl.sem_log.log_state(now_ms(), "scroll", "dag", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_TASK_BASE..NID_TASK_BASE + VISIBLE_TASKS as u32).contains(&n) => {
            let idx = (n - NID_TASK_BASE) as usize;
            if idx >= ctrl.swarm.tasks.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    ctrl.selected_task = idx;
                    let tid = ctrl.swarm.tasks[idx].id.clone();
                    ctrl.sem_log.log_state(now_ms(), "dag.select", &tid, "ui");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_DAG_FOOTER_BASE => match action {
            SemanticAction::Invoke => {
                ctrl.run_ultrawork_step();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_DAG_FOOTER_BASE + 1 => match action {
            SemanticAction::Invoke => {
                let _ = ctrl.save_checkpoint("dag-step", "Saved after UltraWork step");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_BUS_PEER_SCROLL | NID_BUS_MSG_SCROLL => match action {
            SemanticAction::Scroll(dir) => {
                if scroll_specific_index(
                    &mut ctrl.bus_target_idx,
                    ctrl.swarm.bus_peers.len(),
                    dir,
                ) {
                    ctrl.sem_log.log_state(now_ms(), "scroll", "bus", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_BUS_PEER_BASE..NID_BUS_PEER_BASE + 8).contains(&n) => {
            let idx = (n - NID_BUS_PEER_BASE) as usize;
            if idx >= ctrl.swarm.bus_peers.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.bus_target_idx = idx;
                    let peer = ctrl.swarm.bus_peers[idx].clone();
                    ctrl.sem_log.log_state(now_ms(), "bus.peer", &peer, "ui");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_BUS_FOOTER_BASE => match action {
            SemanticAction::Invoke => {
                ctrl.probe_fmos_bus(bridge);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_BUS_FOOTER_BASE + 1 => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                ctrl.bus_topic_idx = (ctrl.bus_topic_idx + 1) % BUS_TOPICS.len();
                let topic = BUS_TOPICS[ctrl.bus_topic_idx];
                ctrl.status = format!("Bus topic -> {topic}");
                ctrl.sem_log.log_state(now_ms(), "bus.topic", topic, "cycle");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_BUS_FOOTER_BASE + 2 => match action {
            SemanticAction::Invoke => {
                ctrl.request_host_fmsave(bridge, None);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIFF_FILE_SCROLL => match action {
            SemanticAction::Scroll(dir) => {
                if scroll_specific_index(&mut ctrl.selected_diff_file, ctrl.swarm.diffs.len(), dir) {
                    ctrl.selected_diff_line = 0;
                    ctrl.sem_log.log_state(now_ms(), "scroll", "diff.files", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIFF_LINE_SCROLL => match action {
            SemanticAction::Scroll(dir) => {
                let len = ctrl
                    .swarm
                    .diffs
                    .get(ctrl.selected_diff_file)
                    .map(|d| d.lines.len())
                    .unwrap_or(0);
                if scroll_specific_index(&mut ctrl.selected_diff_line, len, dir) {
                    ctrl.sem_log.log_state(now_ms(), "scroll", "diff.lines", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_DIFF_FILE_BASE..NID_DIFF_FILE_BASE + VISIBLE_DIFF_FILES as u32).contains(&n) => {
            let idx = (n - NID_DIFF_FILE_BASE) as usize;
            if idx >= ctrl.swarm.diffs.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.selected_diff_file = idx;
                    ctrl.selected_diff_line = 0;
                    let path = ctrl.swarm.diffs[idx].path.clone();
                    ctrl.sem_log.log_state(now_ms(), "diff.file", &path, "ui");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        n if (NID_DIFF_LINE_BASE..NID_DIFF_LINE_BASE + VISIBLE_DIFF_LINES as u32).contains(&n) => {
            let idx = (n - NID_DIFF_LINE_BASE) as usize;
            let len = ctrl
                .swarm
                .diffs
                .get(ctrl.selected_diff_file)
                .map(|d| d.lines.len())
                .unwrap_or(0);
            if idx >= len {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.selected_diff_line = idx;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_DIFF_FOOTER_BASE => match action {
            SemanticAction::Invoke => {
                ctrl.annotate_selected_diff_line(None);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_DIFF_FOOTER_BASE + 1 => match action {
            SemanticAction::Invoke => {
                ctrl.send_review_notes_to_agent(bridge);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_DIFF_FOOTER_BASE + 2 => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                ctrl.accept_selected_diff();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CP_SCROLL => match action {
            SemanticAction::Scroll(dir) => {
                if scroll_specific_index(&mut ctrl.selected_cp, ctrl.swarm.checkpoints.len(), dir) {
                    ctrl.sem_log.log_state(now_ms(), "scroll", "checkpoints", dir);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_CP_BASE..NID_CP_BASE + VISIBLE_CPS as u32).contains(&n) => {
            let start = ctrl.swarm.checkpoints.len().saturating_sub(VISIBLE_CPS);
            let abs = start + (n - NID_CP_BASE) as usize;
            if abs >= ctrl.swarm.checkpoints.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.selected_cp = abs;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_TM_FOOTER_BASE => match action {
            SemanticAction::Invoke => {
                ctrl.restore_selected_checkpoint();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_TM_FOOTER_BASE + 1 => match action {
            SemanticAction::Invoke => {
                let b = if ctrl.input_text.trim().is_empty() {
                    None
                } else {
                    Some(ctrl.input_text.clone())
                };
                if let Err(e) = ctrl.fork_from_selected(b.as_deref()) {
                    ctrl.status = format!("Fork error: {e}");
                    ctrl.status_alert = true;
                } else {
                    ctrl.input_text.clear();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if n == NID_TM_FOOTER_BASE + 2 => match action {
            SemanticAction::Invoke => {
                if let Err(e) = ctrl.import_bundle(bridge, None) {
                    ctrl.status = format!("Import error: {e}");
                    ctrl.status_alert = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}

pub fn run_action_button<E: Env + Clone>(
    ctrl: &mut HerdController<E>,
    bridge: &mut dyn OsBridge,
    idx: usize,
) {
    match (ctrl.active_tab, idx) {
        (WorkspaceTab::Cockpit, 0) => {
            let name = if ctrl.input_text.trim().is_empty() {
                None
            } else {
                Some(ctrl.input_text.clone())
            };
            if ctrl.spawn_lane(name.as_deref(), AgentRole::Coder, ModelProfile::CodexFast).is_ok() {
                ctrl.input_text.clear();
            }
        }
        (WorkspaceTab::Cockpit, 1) => ctrl.approve_selected_hitl(bridge),
        (WorkspaceTab::Cockpit, 2) => ctrl.ack_selected_done(),
        (WorkspaceTab::Cockpit, 3) => ctrl.cycle_selected_profile(),
        (WorkspaceTab::Cockpit, 4) => ctrl.remove_selected_lane(),

        (WorkspaceTab::UltraWork, 0) => ctrl.run_ultrawork_step(),
        (WorkspaceTab::UltraWork, 1) => ctrl.add_dag_task(None),
        (WorkspaceTab::UltraWork, 2) => ctrl.approve_selected_hitl(bridge),
        (WorkspaceTab::UltraWork, 3) => ctrl.cycle_selected_profile(),
        (WorkspaceTab::UltraWork, 4) => {
            let _ = ctrl.save_checkpoint("dag-snap", "UltraWork DAG checkpoint");
        }

        (WorkspaceTab::AgentBus, 0) => ctrl.probe_fmos_bus(bridge),
        (WorkspaceTab::AgentBus, 1) => ctrl.poll_bus_inbox(bridge),
        (WorkspaceTab::AgentBus, 2) => {
            ctrl.bus_topic_idx = (ctrl.bus_topic_idx + 1) % BUS_TOPICS.len();
            let topic = BUS_TOPICS[ctrl.bus_topic_idx];
            ctrl.status = format!("Bus topic -> {topic}");
            ctrl.sem_log.log_state(now_ms(), "bus.topic", topic, "cycle");
        }
        (WorkspaceTab::AgentBus, 3) => ctrl.request_host_fmsave(bridge, None),
        (WorkspaceTab::AgentBus, 4) => {
            let _ = ctrl.save_checkpoint("bus-snap", "AgentBus log checkpoint");
        }

        (WorkspaceTab::DiffReview, 0) => ctrl.annotate_selected_diff_line(None),
        (WorkspaceTab::DiffReview, 1) => {
            ctrl.send_review_notes_to_agent(bridge);
        }
        (WorkspaceTab::DiffReview, 2) => ctrl.accept_selected_diff(),
        (WorkspaceTab::DiffReview, 3) => ctrl.probe_fmos_bus(bridge),
        (WorkspaceTab::DiffReview, 4) => {
            let _ = ctrl.save_checkpoint("diff-snap", "Orca review checkpoint");
        }

        (WorkspaceTab::TimeMachine, 0) => {
            let nm = ctrl.input_text.clone();
            if let Err(e) = ctrl.save_checkpoint(&nm, "Manual TimeMachine snapshot") {
                ctrl.status = format!("Save error: {e}");
                ctrl.status_alert = true;
            } else {
                ctrl.input_text.clear();
            }
        }
        (WorkspaceTab::TimeMachine, 1) => ctrl.restore_selected_checkpoint(),
        (WorkspaceTab::TimeMachine, 2) => {
            let br = if ctrl.input_text.trim().is_empty() {
                None
            } else {
                Some(ctrl.input_text.clone())
            };
            if let Err(e) = ctrl.fork_from_selected(br.as_deref()) {
                ctrl.status = format!("Fork error: {e}");
                ctrl.status_alert = true;
            } else {
                ctrl.input_text.clear();
            }
        }
        (WorkspaceTab::TimeMachine, 3) => {
            ctrl.verify_store();
        }
        (WorkspaceTab::TimeMachine, 4) => {
            if let Err(e) = ctrl.export_bundle(bridge, None) {
                ctrl.status = format!("Export error: {e}");
                ctrl.status_alert = true;
            }
        }
        _ => {}
    }
}

pub fn submit_input_for_tab<E: Env + Clone>(
    ctrl: &mut HerdController<E>,
    bridge: &mut dyn OsBridge,
) {
    match ctrl.active_tab {
        WorkspaceTab::Cockpit => ctrl.send_prompt_to_selected(bridge, None),
        WorkspaceTab::UltraWork => ctrl.add_dag_task(None),
        WorkspaceTab::AgentBus => ctrl.send_bus_console_msg(bridge, None),
        WorkspaceTab::DiffReview => ctrl.annotate_selected_diff_line(None),
        WorkspaceTab::TimeMachine => {
            let nm = ctrl.input_text.clone();
            if let Err(e) = ctrl.save_checkpoint(&nm, "Named checkpoint") {
                ctrl.status = format!("Save error: {e}");
                ctrl.status_alert = true;
            } else {
                ctrl.input_text.clear();
            }
        }
    }
}
