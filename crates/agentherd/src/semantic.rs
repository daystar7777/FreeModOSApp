//! OS-Native Semantic UI tree builder (`<= 96` nodes across ALL 5 tabs, strictly in-bounds
//! pairwise non-overlapping rects) and `OP_SEMANTIC_ACT` router for `AgentHerd`.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use fmonto::env::Env;

use crate::layout::{
    self, STATUS_RECT, VISIBLE_CPS, VISIBLE_DIFF_FILES, VISIBLE_DIFF_LINES, VISIBLE_LANES,
    VISIBLE_MSGS, VISIBLE_TASKS,
};
use crate::model::{AgentRole, LaneState, ModelProfile, WorkspaceTab};
use crate::os_bridge::OsBridge;
use crate::store::{HerdController, BUS_TOPICS};

// Stable unique non-zero semantic node IDs
pub const NID_NAV_TAB_BASE: u32 = 10; // 10..14
pub const NID_STAT_FLEET: u32 = 16;
pub const NID_STAT_BUDGET: u32 = 17;
pub const NID_QUICK_SAVE: u32 = 18;

pub const NID_ACTION_BASE: u32 = 20; // 20..24
pub const NID_INPUT_BAR: u32 = 26;
pub const NID_INPUT_SUBMIT: u32 = 27;

// Tab 0: Cockpit
pub const NID_LANE_BASE: u32 = 30; // 30..37
pub const NID_LANE_DETAIL: u32 = 38;
pub const NID_LANE_TERM: u32 = 39;
pub const NID_LANE_FOOTER_BASE: u32 = 40; // 40..42

// Tab 1: UltraWork DAG
pub const NID_TASK_BASE: u32 = 50; // 50..57
pub const NID_DAG_INSPECTOR: u32 = 58;
pub const NID_DAG_FOOTER_BASE: u32 = 59; // 59..60

// Tab 2: AgentBus
pub const NID_BUS_STATUS: u32 = 62;
pub const NID_BUS_PEER_BASE: u32 = 64; // 64..71
pub const NID_BUS_MSG_BASE: u32 = 72; // 72..81
pub const NID_BUS_FOOTER_BASE: u32 = 82; // 82..84

// Tab 3: Diff Review
pub const NID_DIFF_FILE_BASE: u32 = 90; // 90..93
pub const NID_DIFF_SUMMARY: u32 = 94;
pub const NID_DIFF_LINE_BASE: u32 = 96; // 96..105
pub const NID_DIFF_FOOTER_BASE: u32 = 106; // 106..108

// Tab 4: TimeMachine
pub const NID_CP_BASE: u32 = 110; // 110..117
pub const NID_TM_DETAIL: u32 = 118;
pub const NID_TM_TIER2: u32 = 119;
pub const NID_TM_FOOTER_BASE: u32 = 120; // 120..122

pub const NID_STATUS: u32 = 140;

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

    // Tab Body
    match ctrl.active_tab {
        WorkspaceTab::Cockpit => {
            for (i, lane) in s.lanes.iter().take(VISIBLE_LANES).enumerate() {
                let lbl = format!("Lane {} [{}] {}", lane.id, lane.state.tag(), lane.name);
                let val = format!(
                    "{} | {} | {} tok",
                    lane.profile.profile_id(),
                    lane.worktree,
                    lane.total_tokens()
                );
                tree.list_item(
                    NID_LANE_BASE + i as u32,
                    layout::lane_card_rect(i),
                    &lbl,
                    &val,
                    i == ctrl.selected_lane,
                );
            }
            let detail_val = s
                .lanes
                .get(ctrl.selected_lane)
                .map(|l| format!("{} [{}] {} ({})", l.name, l.state.tag(), l.profile.profile_id(), l.current_task))
                .unwrap_or_else(|| String::from("No lane"));
            let term_val = s
                .lanes
                .get(ctrl.selected_lane)
                .and_then(|l| l.terminal_lines.last())
                .cloned()
                .unwrap_or_else(|| String::from("No output"));
            tree.panel(NID_LANE_DETAIL, layout::lane_detail_card(), "Selected Lane Overview", &detail_val);
            tree.panel(NID_LANE_TERM, layout::lane_terminal_rect(), "Live fmmux / Bus Terminal", &term_val);
            tree.button(NID_LANE_FOOTER_BASE, layout::lane_footer_btn(0), "Approve HITL Gate", true, false);
            tree.button(NID_LANE_FOOTER_BASE + 1, layout::lane_footer_btn(1), "Run UltraWork Step", true, false);
            tree.button(NID_LANE_FOOTER_BASE + 2, layout::lane_footer_btn(2), "Probe fmos-bus Live", true, false);
        }
        WorkspaceTab::UltraWork => {
            for (i, t) in s.tasks.iter().take(VISIBLE_TASKS).enumerate() {
                let lbl = format!("DAG {} [{}] {}", t.id, t.status.tag(), t.title);
                let val = format!("S{} lane={} deps={}", t.stage, t.lane_id, t.depends_on.join(","));
                tree.list_item(
                    NID_TASK_BASE + i as u32,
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
            tree.panel(NID_DAG_INSPECTOR, layout::dag_inspector_panel(), "Selected DAG Task & Model Route", &insp);
            tree.button(NID_DAG_FOOTER_BASE, layout::dag_footer_btn(0), "Advance UltraWork Step", true, false);
            tree.button(NID_DAG_FOOTER_BASE + 1, layout::dag_footer_btn(1), "Save Branch Checkpoint", true, false);
        }
        WorkspaceTab::AgentBus => {
            let bstat = format!(
                "{} | id={} | peers={}",
                if s.bus_online { "ONLINE" } else { "LOCAL-SANDBOX" },
                s.bus_identity,
                s.bus_peers.len()
            );
            tree.panel(NID_BUS_STATUS, layout::bus_status_card(), "fmos-bus Status", &bstat);
            for (i, peer) in s.bus_peers.iter().take(8).enumerate() {
                let sel = i == (ctrl.bus_target_idx % s.bus_peers.len().max(1));
                tree.list_item(
                    NID_BUS_PEER_BASE + i as u32,
                    layout::bus_peer_btn(i),
                    &format!("Bus Peer: {peer}"),
                    if peer == "host" { "Tier-2 Host Broker" } else { "Guest Worker Peer" },
                    sel,
                );
            }
            let start = s.messages.len().saturating_sub(VISIBLE_MSGS);
            for (i, m) in s.messages[start..].iter().enumerate() {
                tree.label_val(
                    NID_BUS_MSG_BASE + i as u32,
                    layout::bus_msg_row(i),
                    &format!("#{} {}->{} [{}]", m.seq, m.from, m.to, m.topic),
                    &m.body,
                );
            }
            let topic = BUS_TOPICS[ctrl.bus_topic_idx % BUS_TOPICS.len()];
            tree.button(NID_BUS_FOOTER_BASE, layout::bus_footer_btn(0), "Probe fmos-bus Live", true, false);
            tree.button(NID_BUS_FOOTER_BASE + 1, layout::bus_footer_btn(1), &format!("Topic: {topic}"), true, false);
            tree.button(NID_BUS_FOOTER_BASE + 2, layout::bus_footer_btn(2), "Request Host .fmsave", true, false);
        }
        WorkspaceTab::DiffReview => {
            for (i, df) in s.diffs.iter().take(VISIBLE_DIFF_FILES).enumerate() {
                let val = format!("+{} -{} lane={} {}", df.additions, df.deletions, df.lane_id, if df.accepted { "ACCEPTED" } else { "REVIEW" });
                tree.list_item(
                    NID_DIFF_FILE_BASE + i as u32,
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
            tree.panel(NID_DIFF_SUMMARY, layout::diff_review_summary(), "Selected Line Annotation", &sum);
            if let Some(df) = s.diffs.get(ctrl.selected_diff_file) {
                for (i, dl) in df.lines.iter().take(VISIBLE_DIFF_LINES).enumerate() {
                    let lbl = format!("L{} {}", dl.line_no, if dl.note.is_some() { "[NOTE]" } else { "" });
                    tree.list_item(
                        NID_DIFF_LINE_BASE + i as u32,
                        layout::diff_line_rect(i),
                        &lbl,
                        &dl.text,
                        i == ctrl.selected_diff_line,
                    );
                }
            }
            tree.button(NID_DIFF_FOOTER_BASE, layout::diff_footer_btn(0), "Add Review Note", true, false);
            tree.button(NID_DIFF_FOOTER_BASE + 1, layout::diff_footer_btn(1), "Send Review To Agent", true, false);
            tree.button(NID_DIFF_FOOTER_BASE + 2, layout::diff_footer_btn(2), "Toggle Accept Patch", true, false);
        }
        WorkspaceTab::TimeMachine => {
            let start = s.checkpoints.len().saturating_sub(VISIBLE_CPS);
            for (i, cp) in s.checkpoints[start..].iter().enumerate() {
                let abs = start + i;
                let lbl = format!("CP {} [{}]", cp.name, cp.branch);
                let val = format!("DAG {}/{} | {} tok | {}", cp.done_tasks, cp.total_tasks, cp.total_tokens, cp.note);
                tree.list_item(
                    NID_CP_BASE + i as u32,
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
            tree.panel(NID_TM_DETAIL, layout::tm_detail_card(), "Tier-1 fmonto v1.0 Checkpoint", &cp_det);
            tree.panel(NID_TM_TIER2, layout::tm_tier2_card(), "Tier-2 Host .fmsave Bridge", &t2_det);
            tree.button(NID_TM_FOOTER_BASE, layout::tm_footer_btn(0), "Restore Selected Checkpoint", true, false);
            tree.button(NID_TM_FOOTER_BASE + 1, layout::tm_footer_btn(1), "Fork Branch From Checkpoint", true, false);
            tree.button(NID_TM_FOOTER_BASE + 2, layout::tm_footer_btn(2), "Import Bundle (.herd)", true, false);
        }
    }

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &ctrl.status);
    tree
}

pub fn handle_semantic_act<E: Env + Clone>(
    ctrl: &mut HerdController<E>,
    bridge: &mut dyn OsBridge,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        n if (NID_NAV_TAB_BASE..NID_NAV_TAB_BASE + 5).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                ctrl.active_tab = WorkspaceTab::from_index((n - NID_NAV_TAB_BASE) as usize);
                ctrl.input_focused = false;
                ctrl.status = format!("Switched to {}", ctrl.active_tab.label(ctrl.korean));
                ctrl.status_alert = false;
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
        n if (NID_LANE_BASE..NID_LANE_BASE + VISIBLE_LANES as u32).contains(&n) => {
            let idx = (n - NID_LANE_BASE) as usize;
            if idx >= ctrl.swarm.lanes.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    ctrl.selected_lane = idx;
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
        n if (NID_TASK_BASE..NID_TASK_BASE + VISIBLE_TASKS as u32).contains(&n) => {
            let idx = (n - NID_TASK_BASE) as usize;
            if idx >= ctrl.swarm.tasks.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    ctrl.selected_task = idx;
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
        n if (NID_BUS_PEER_BASE..NID_BUS_PEER_BASE + 8).contains(&n) => {
            let idx = (n - NID_BUS_PEER_BASE) as usize;
            if idx >= ctrl.swarm.bus_peers.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.bus_target_idx = idx;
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
        n if (NID_DIFF_FILE_BASE..NID_DIFF_FILE_BASE + VISIBLE_DIFF_FILES as u32).contains(&n) => {
            let idx = (n - NID_DIFF_FILE_BASE) as usize;
            if idx >= ctrl.swarm.diffs.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    ctrl.selected_diff_file = idx;
                    ctrl.selected_diff_line = 0;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        n if (NID_DIFF_LINE_BASE..NID_DIFF_LINE_BASE + VISIBLE_DIFF_LINES as u32).contains(&n) => {
            let idx = (n - NID_DIFF_LINE_BASE) as usize;
            let len = ctrl.swarm.diffs.get(ctrl.selected_diff_file).map(|d| d.lines.len()).unwrap_or(0);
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
                let b = if ctrl.input_text.trim().is_empty() { None } else { Some(ctrl.input_text.clone()) };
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
            let name = if ctrl.input_text.trim().is_empty() { None } else { Some(ctrl.input_text.clone()) };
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
            ctrl.status = format!("Bus topic -> {}", BUS_TOPICS[ctrl.bus_topic_idx]);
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
            let br = if ctrl.input_text.trim().is_empty() { None } else { Some(ctrl.input_text.clone()) };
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
