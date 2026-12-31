//! Comprehensive 12-Scenario End-to-End User & LLM-Agent Verification Suite for `AgentHerd`.
//!
//! Scenarios verified:
//!  1. First-boot Herdr fleet triage (HITL Blocked -> Approve -> Working -> Done -> Ack -> Idle)
//!  2. OmO UltraWork multi-model DAG end-to-end completion across all 3 stages (T1..T6)
//!  3. Dynamic lane lifecycle (Spawn -> Cycle X-FMOS-Profile -> Prompt & !shell -> Kill)
//!  4. Orca Diff Review loop (Annotate line -> Send Review -> Agent wakes + fmos-bus dispatch)
//!  5. Live fmos-bus probe, peer selection, messaging, inbox poll & Tier-2 host .fmsave wire frame
//!  6. Tier-1 Crash-safe fmonto v1.0 Checkpoint Save -> Mutate Swarm -> Exact Restore
//!  7. Experiment Branch Forking (Fork -> Diverge strategy -> Restore original main branch)
//!  8. Hard Close & Reopen `.FM0/.FM1` Durability + CRC32C `verify_all_blocks` PASS
//!  9. Portable `.herd` Bundle Export -> Clean State Wipe -> Lossless Import
//! 10. LoopGuard (3 strikes) & Token Budget Cap auto-pause into HITL safety
//! 11. Full Headless CLI Automation (agentherd status/lane/dag/bus/checkpoint/export/import/host-snapshot)
//! 12. OS-Native `app-semantic` Invariants (<=96 nodes, strictly non-overlapping rects across ALL 5 tabs, every `OP_SEMANTIC_ACT` route)

use std::fs;
use std::path::PathBuf;

use agentherd::cli::{exec_cli, split_args};
use agentherd::layout::{WIN_H, WIN_W};
use agentherd::model::{
    AgentRole, LaneState, ModelProfile, TaskStatus, WorkspaceTab, MAX_LOOP_STRIKES,
};
use agentherd::os_bridge::MockOsBridge;
use agentherd::semantic::{
    build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
    NID_ACTION_BASE, NID_APP_CTL, NID_BUS_FOOTER_BASE, NID_BUS_MSG_SCROLL, NID_BUS_PEER_SCROLL,
    NID_CP_SCROLL, NID_DAG_SCROLL, NID_DIFF_FILE_SCROLL, NID_DIFF_FOOTER_BASE,
    NID_DIFF_LINE_SCROLL, NID_INPUT_BAR, NID_INPUT_SUBMIT, NID_LANE_BASE, NID_LANE_SCROLL,
    NID_LANE_TERM, NID_NAV_TAB_BASE, NID_QUICK_SAVE, NID_TM_FOOTER_BASE,
};
use agentherd::store::HerdController;
use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
    CAP_TOGGLE, SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE,
};
use fmonto::std_env::StdEnv;
use gui_core::Rect;

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("agentherd_scn_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn new_ctrl(tag: &str) -> (PathBuf, HerdController<StdEnv>, MockOsBridge) {
    let d = tmp_dir(tag);
    let db = d.join("HERD");
    let env = StdEnv::new(db.clone());
    let ctrl = HerdController::new(env, &db.to_string_lossy(), false);
    let bridge = MockOsBridge::online_default();
    (d, ctrl, bridge)
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    !(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top)
}

fn assert_strictly_non_overlapping(tree: &SemanticTree, ctx: &str) {
    let nodes = tree.nodes();
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            assert!(
                !rects_overlap(nodes[i].rect, nodes[j].rect),
                "[{ctx}] semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
                nodes[i].id,
                nodes[i].label,
                nodes[i].rect,
                nodes[j].id,
                nodes[j].label,
                nodes[j].rect
            );
        }
    }
}

#[test]
fn scenario_01_herdr_fleet_triage_and_hitl_approval() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s01");
    assert_eq!(ctrl.swarm.lanes.len(), 5);
    assert_eq!(ctrl.swarm.count_state(LaneState::Blocked), 1);
    assert_eq!(ctrl.swarm.count_state(LaneState::Done), 2);

    // Select blocked Coder-B lane (index 3) and approve HITL gate
    ctrl.selected_lane = 3;
    assert_eq!(ctrl.swarm.lanes[3].state, LaneState::Blocked);
    ctrl.approve_selected_hitl(&mut bridge);
    assert_eq!(ctrl.swarm.lanes[3].state, LaneState::Working);
    assert_eq!(ctrl.swarm.count_state(LaneState::Blocked), 0);
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("hitl.approved")));

    // Ack Done on Sisyphus (index 0) -> Idle
    ctrl.selected_lane = 0;
    ctrl.ack_selected_done();
    assert_eq!(ctrl.swarm.lanes[0].state, LaneState::Idle);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_02_omo_ultrawork_dag_full_completion() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s02");
    // Unblock T4's lane (Coder-B) so full 3-stage DAG can complete cleanly
    ctrl.selected_lane = 3;
    ctrl.approve_selected_hitl(&mut bridge);

    for _ in 0..12 {
        ctrl.run_ultrawork_step();
        if ctrl.swarm.done_task_count() == ctrl.swarm.tasks.len() {
            break;
        }
    }
    assert_eq!(
        ctrl.swarm.done_task_count(),
        ctrl.swarm.tasks.len(),
        "all 6 DAG tasks should reach Done across Stages 0 -> 1 -> 2"
    );
    assert!(ctrl.swarm.tasks.iter().all(|t| t.status == TaskStatus::Done));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_03_dynamic_lane_spawn_model_routing_prompt_shell_and_kill() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s03");
    let before = ctrl.swarm.lanes.len();
    let id = ctrl
        .spawn_lane(Some("SecAudit"), AgentRole::Verifier, ModelProfile::ClaudeOpus)
        .unwrap();
    assert_eq!(ctrl.swarm.lanes.len(), before + 1);
    assert_eq!(ctrl.swarm.lanes[ctrl.selected_lane].id, id);

    // Cycle zero-secret model profile
    let prev_prof = ctrl.swarm.lanes[ctrl.selected_lane].profile;
    ctrl.cycle_selected_profile();
    assert_ne!(ctrl.swarm.lanes[ctrl.selected_lane].profile, prev_prof);

    // Send agent prompt
    ctrl.send_prompt_to_selected(&mut bridge, Some("Audit zero-secret policy compliance"));
    assert_eq!(ctrl.swarm.lanes[ctrl.selected_lane].state, LaneState::Working);
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("agent.prompt")));

    // Execute real guest shell command via `!` prefix
    ctrl.send_prompt_to_selected(&mut bridge, Some("!uname -a"));
    assert!(bridge.calls.iter().any(|(b, _)| b == "/bin/sh.elf"));

    // Terminate lane cleanly
    ctrl.remove_selected_lane();
    assert_eq!(ctrl.swarm.lanes.len(), before);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_04_orca_diff_annotation_and_send_review_to_agent() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s04");
    ctrl.selected_diff_file = 0;
    ctrl.selected_diff_line = 4;
    ctrl.annotate_selected_diff_line(Some("Guard connector count <= 8"));
    let sent = ctrl.send_review_notes_to_agent(&mut bridge);
    assert!(sent >= 2, "expected initial note + new note sent, got {sent}");
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("review.feedback")));

    // Owning lane w3:p1 must have received the review transcript and be Working
    let owner = ctrl.swarm.lanes.iter().find(|l| l.id == "w3:p1").unwrap();
    assert_eq!(owner.state, LaneState::Working);
    assert!(owner.terminal_lines.iter().any(|l| l.contains("[orca-review]")));

    ctrl.accept_selected_diff();
    assert!(ctrl.swarm.diffs[0].accepted);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_05_fmos_bus_live_probe_messaging_inbox_and_tier2_fmsave() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s05");
    ctrl.probe_fmos_bus(&mut bridge);
    assert!(ctrl.swarm.bus_online);
    assert_eq!(ctrl.swarm.bus_identity, "guest-agentherd-01");
    assert!(ctrl.swarm.bus_peers.iter().any(|p| p == "host"));

    bridge.inbox.push(String::from("from=worker-ui topic=ui.done body=screenshots_ready"));
    ctrl.poll_bus_inbox(&mut bridge);
    assert!(ctrl.swarm.messages.iter().any(|m| m.body.contains("screenshots_ready")));

    ctrl.send_bus_console_msg(&mut bridge, Some("Sync branch checkpoint"));
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("Sync branch checkpoint")));

    ctrl.request_host_fmsave(&mut bridge, Some("pre-release-v1"));
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("harness.snapshot.save")));
    assert_eq!(
        ctrl.swarm.checkpoints[ctrl.selected_cp].tier2_fmsave_ref,
        "pre-release-v1.fmsave"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_06_tier1_checkpoint_save_mutate_and_exact_restore() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s06");
    let cp_id = ctrl.save_checkpoint("before-experiment", "Baseline 5 lanes").unwrap();
    let orig_lanes = ctrl.swarm.lanes.len();
    let orig_tokens = ctrl.swarm.total_tokens();

    // Mutate swarm heavily
    ctrl.spawn_lane(Some("TempBot"), AgentRole::Coder, ModelProfile::OllamaLocal).unwrap();
    ctrl.send_prompt_to_selected(&mut bridge, Some("Heavy mutation test"));
    assert_eq!(ctrl.swarm.lanes.len(), orig_lanes + 1);
    assert!(ctrl.swarm.total_tokens() > orig_tokens);

    // Restore exact prior checkpoint!
    ctrl.restore_checkpoint_by_id(&cp_id).unwrap();
    assert_eq!(ctrl.swarm.lanes.len(), orig_lanes);
    assert_eq!(ctrl.swarm.total_tokens(), orig_tokens);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_07_branch_forking_diverge_and_switch_back() {
    let (d, mut ctrl, _bridge) = new_ctrl("s07");
    let base_cp = ctrl.save_checkpoint("main-base", "Mainline base").unwrap();
    ctrl.selected_cp = ctrl.swarm.checkpoints.len() - 1;

    let fork_cp = ctrl.fork_from_selected(Some("exp-gemini")).unwrap();
    assert_eq!(ctrl.swarm.active_branch, "exp-gemini");
    assert!(fork_cp.contains("exp-gemini"));

    // Diverge on fork branch
    ctrl.spawn_lane(Some("GeminiWorker"), AgentRole::Coder, ModelProfile::GeminiUi).unwrap();
    ctrl.save_checkpoint("exp-diverged", "6 lanes on fork").unwrap();
    assert_eq!(ctrl.swarm.lanes.len(), 6);

    // Jump back to mainline base checkpoint
    ctrl.restore_checkpoint_by_id(&base_cp).unwrap();
    assert_eq!(ctrl.swarm.active_branch, "main");
    assert_eq!(ctrl.swarm.lanes.len(), 5);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_08_hard_close_reopen_fm0_fm1_durability_and_crc32c_verify() {
    let d = tmp_dir("s08");
    let db = d.join("HERD");
    {
        let mut ctrl = HerdController::new(StdEnv::new(db.clone()), &db.to_string_lossy(), false);
        ctrl.spawn_lane(Some("DurableBot"), AgentRole::Verifier, ModelProfile::Gpt5Arch).unwrap();
        ctrl.save_checkpoint("durable-save", "Must survive full reopen").unwrap();
        assert!(ctrl.verify_store());
        ctrl.close_store();
    }

    // Reopen fresh controller from .FM0/.FM1 on disk
    let mut ctrl2 = HerdController::new(StdEnv::new(db.clone()), &db.to_string_lossy(), false);
    assert!(ctrl2.verify_store());
    assert!(
        ctrl2.swarm.lanes.iter().any(|l| l.name == "DurableBot"),
        "persisted DurableBot lane must survive full close/reopen"
    );
    assert!(ctrl2.swarm.checkpoints.len() >= 2);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_09_portable_bundle_export_wipe_and_lossless_import() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s09");
    ctrl.spawn_lane(Some("PortableWorker"), AgentRole::Reviewer, ModelProfile::ClaudeOpus).unwrap();
    let bytes = ctrl.export_bundle(&mut bridge, Some("/home/test_export.herd")).unwrap();
    assert!(bytes > 400);

    // Wipe into fresh separate store and import bundle!
    let d2 = tmp_dir("s09_fresh");
    let db2 = d2.join("HERD2");
    let mut ctrl2 = HerdController::new(StdEnv::new(db2.clone()), &db2.to_string_lossy(), false);
    assert!(!ctrl2.swarm.lanes.iter().any(|l| l.name == "PortableWorker"));

    ctrl2.import_bundle(&bridge, Some("/home/test_export.herd")).unwrap();
    assert!(ctrl2.swarm.lanes.iter().any(|l| l.name == "PortableWorker"));
    let _ = fs::remove_dir_all(&d);
    let _ = fs::remove_dir_all(&d2);
}

#[test]
fn scenario_10_loopguard_and_token_budget_auto_hitl_protection() {
    let (d, mut ctrl, _bridge) = new_ctrl("s10");
    // 1. LoopGuard: 3 strikes on Coder-A (w3:p1) auto-blocks T3 into HITL
    ctrl.swarm.lanes[2].loop_strikes = MAX_LOOP_STRIKES;
    ctrl.run_ultrawork_step();
    assert_eq!(ctrl.swarm.lanes[2].state, LaneState::Blocked);
    assert!(ctrl.swarm.lanes[2].hitl_reason.contains("LoopGuard"));

    // 2. Token Budget Guard: exceeding budget pauses all active lanes cleanly
    ctrl.swarm.lanes[2].state = LaneState::Working;
    ctrl.swarm.lanes[2].loop_strikes = 0;
    ctrl.swarm.token_budget = ctrl.swarm.total_tokens();
    ctrl.run_ultrawork_step();
    assert_eq!(ctrl.swarm.lanes[2].state, LaneState::Blocked);
    assert!(ctrl.swarm.lanes[2].hitl_reason.contains("Budget Guard"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_11_full_headless_cli_automation_roundtrip() {
    let d = tmp_dir("s11");
    let db = d.join("HERD").to_string_lossy().into_owned();
    let mut bridge = MockOsBridge::online_default();

    let mut run = |cmd: &str| -> (i32, String) {
        let mut args = vec!["--db".into(), db.clone()];
        args.extend(split_args(cmd));
        exec_cli(&args, |p| StdEnv::new(PathBuf::from(p)), &mut bridge)
    };

    let (rc, out) = run("status");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("lanes=5"));

    let (rc, out) = run("lane spawn CliBot coder gemini-ui");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("OK spawned"));

    let (rc, out) = run("checkpoint save pre-dag 'CLI snapshot'");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("OK saved"));

    let (rc, out) = run("lane approve w4:p1");
    assert_eq!(rc, 0, "{out}");

    let (rc, out) = run("dag ultrawork 4");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("OK ultrawork steps=4"));

    let (rc, out) = run("checkpoint verify");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("VERIFY OK"));

    let (rc, out) = run("host-snapshot cli-snap-01");
    assert_eq!(rc, 0, "{out}");

    let (rc, out) = run("checkpoint restore pre-dag");
    assert_eq!(rc, 0, "{out}");
    let (rc, out) = run("status");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("dag=2/6"), "restoring pre-dag must revert DAG progress: {out}");
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("cli-snap-01")));

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_12_semantic_invariants_all_5_tabs_and_op_semantic_act_routes() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s12");
    for tab in WorkspaceTab::ALL {
        ctrl.active_tab = tab;
        let tree = build_semantic_tree(&ctrl);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&tree, tab.semantic_label());
        let inter = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(inter >= 12, "tab {tab:?} must expose >=12 interactive controls, got {inter}");
    }

    // Drive every major workflow purely via OP_SEMANTIC_ACT
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_NAV_TAB_BASE, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_LANE_BASE + 3, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_ACTION_BASE + 1, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.swarm.lanes[3].state, LaneState::Working);

    // Switch to UltraWork & advance
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_NAV_TAB_BASE + 1, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_ACTION_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Switch to AgentBus, probe & request host .fmsave
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_NAV_TAB_BASE + 2, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_BUS_FOOTER_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_BUS_FOOTER_BASE + 2, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Switch to Diff Review, set text & annotate & send review
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_NAV_TAB_BASE + 3, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_INPUT_BAR, SemanticAction::SetValue("Check EOF drain")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_INPUT_SUBMIT, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_DIFF_FOOTER_BASE + 1, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Switch to TimeMachine, quick save, fork & restore
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_NAV_TAB_BASE + 4, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_QUICK_SAVE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_TM_FOOTER_BASE + 1, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_TM_FOOTER_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_13_fmonto_log_compaction_12_sequential_checkpoints_and_forks() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s13_stress");
    let mut ids = Vec::new();
    for i in 1..=12 {
        ctrl.send_prompt_to_selected(&mut bridge, Some(&format!("Iteration #{i} progress")));
        let cid = ctrl
            .save_checkpoint(&format!("iter-{i:02}"), &format!("Stress checkpoint #{i}"))
            .expect("auto-compaction must handle 12+ sequential checkpoints without Error::Wait");
        ids.push(cid);
    }
    assert!(ctrl.verify_store(), "CRC32C must remain intact across compaction");
    // Restore earliest checkpoint, then jump to newest, then reopen from disk
    ctrl.restore_checkpoint_by_id(&ids[0]).unwrap();
    let tok_early = ctrl.swarm.total_tokens();
    ctrl.restore_checkpoint_by_id(&ids[11]).unwrap();
    let tok_late = ctrl.swarm.total_tokens();
    assert!(tok_late > tok_early);
    ctrl.close_store();

    let mut ctrl2 = HerdController::new(StdEnv::new(d.join("HERD")), &d.join("HERD").to_string_lossy(), false);
    assert!(ctrl2.verify_store());
    assert_eq!(ctrl2.swarm.active_checkpoint, ids[11]);
    assert!(ctrl2.swarm.checkpoints.len() >= 13);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_14_live_fmos_bus_whoami_parsing_and_fmsave_ref_persistence() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s14_bus");
    bridge.whoami_name = String::from("logical=anon-u1000-u;guest_id=0;pid=28;uid=1000;restricted=0;net=none");
    bridge.peers = vec![
        String::from("logical=host;uid=0"),
        String::from("logical=worker-alpha;uid=1000"),
    ];
    ctrl.probe_fmos_bus(&mut bridge);
    assert_eq!(ctrl.swarm.bus_identity, "anon-u1000-u");
    assert!(ctrl.swarm.bus_peers.iter().any(|p| p == "worker-alpha"));

    ctrl.request_host_fmsave(&mut bridge, Some("persist-snap"));
    let target_cp = ctrl.swarm.checkpoints[ctrl.selected_cp].id.clone();
    ctrl.close_store();

    let ctrl2 = HerdController::new(StdEnv::new(d.join("HERD")), &d.join("HERD").to_string_lossy(), false);
    let cp = ctrl2.swarm.checkpoints.iter().find(|c| c.id == target_cp).unwrap();
    assert_eq!(cp.tier2_fmsave_ref, "persist-snap.fmsave");
    let _ = fs::remove_dir_all(&d);
}

/// Strict zero-dependency RFC-8259 JSON parser for validating `schema_json` and `semantic.schema.json`.
fn validate_json(s: &str) -> Result<(), String> {
    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl<'a> Parser<'a> {
        fn ws(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
                self.i += 1;
            }
        }
        fn peek(&self) -> Option<u8> {
            self.b.get(self.i).copied()
        }
        fn value(&mut self) -> Result<(), String> {
            self.ws();
            match self.peek() {
                Some(b'{') => self.object(),
                Some(b'[') => self.array(),
                Some(b'"') => self.string(),
                Some(b'0'..=b'9' | b'-') => self.number(),
                Some(b't') if self.b[self.i..].starts_with(b"true") => {
                    self.i += 4;
                    Ok(())
                }
                Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                    self.i += 5;
                    Ok(())
                }
                Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                    self.i += 4;
                    Ok(())
                }
                other => Err(format!("unexpected {:?} at {}", other, self.i)),
            }
        }
        fn object(&mut self) -> Result<(), String> {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b'}') {
                self.i += 1;
                return Ok(());
            }
            loop {
                self.ws();
                self.string()?;
                self.ws();
                if self.peek() != Some(b':') {
                    return Err(format!("expected ':' at {}", self.i));
                }
                self.i += 1;
                self.value()?;
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b'}') => {
                        self.i += 1;
                        return Ok(());
                    }
                    other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                }
            }
        }
        fn array(&mut self) -> Result<(), String> {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return Ok(());
            }
            loop {
                self.value()?;
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b']') => {
                        self.i += 1;
                        return Ok(());
                    }
                    other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                }
            }
        }
        fn string(&mut self) -> Result<(), String> {
            if self.peek() != Some(b'"') {
                return Err(format!("expected '\"' at {}", self.i));
            }
            self.i += 1;
            while self.i < self.b.len() {
                match self.b[self.i] {
                    b'"' => {
                        self.i += 1;
                        return Ok(());
                    }
                    b'\\' => {
                        self.i += 1;
                        match self.peek() {
                            Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                self.i += 1;
                            }
                            Some(b'u') => {
                                self.i += 1;
                                if self.i + 4 > self.b.len()
                                    || !self.b[self.i..self.i + 4]
                                        .iter()
                                        .all(|c| c.is_ascii_hexdigit())
                                {
                                    return Err(format!("bad \\u escape at {}", self.i));
                                }
                                self.i += 4;
                            }
                            other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                        }
                    }
                    c if c < 0x20 => {
                        return Err(format!("unescaped control byte {} at {}", c, self.i));
                    }
                    _ => self.i += 1,
                }
            }
            Err(String::from("unterminated string"))
        }
        fn number(&mut self) -> Result<(), String> {
            if self.peek() == Some(b'-') {
                self.i += 1;
            }
            let start = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == start {
                return Err(format!("bad number at {}", self.i));
            }
            Ok(())
        }
    }
    let mut p = Parser { b: s.as_bytes(), i: 0 };
    p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("trailing bytes at {}", p.i));
    }
    Ok(())
}

#[test]
fn scenario_15_semantic_v3_invariants_scrollareas_and_hierarchy_all_5_tabs() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s15_v3_tree");

    for tab in WorkspaceTab::ALL {
        ctrl.active_tab = tab;
        let tree = build_semantic_tree(&ctrl);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_strictly_non_overlapping(&tree, tab.semantic_label());

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL must exist on every tab");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "AgentHerd Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert!(!ctl.value.is_empty());

        let scroll_areas: Vec<u32> = tree
            .nodes()
            .iter()
            .filter(|n| n.role == Role::ScrollArea && (n.states & CAP_SCROLL) != 0)
            .map(|n| n.id)
            .collect();
        assert!(
            !scroll_areas.is_empty(),
            "tab {tab:?} must expose at least one ScrollArea with CAP_SCROLL"
        );
    }

    // Exercise ScrollArea CAP_SCROLL routes across all 5 tabs
    ctrl.active_tab = WorkspaceTab::Cockpit;
    ctrl.selected_lane = 0;
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_LANE_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_lane, 1);
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_LANE_TERM, SemanticAction::Scroll("up")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_lane, 0);

    ctrl.active_tab = WorkspaceTab::UltraWork;
    ctrl.selected_task = 0;
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_DAG_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_task, 1);

    ctrl.active_tab = WorkspaceTab::AgentBus;
    ctrl.bus_target_idx = 0;
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_BUS_PEER_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.bus_target_idx, 1);
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_BUS_MSG_SCROLL, SemanticAction::Scroll("up")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.bus_target_idx, 0);

    ctrl.active_tab = WorkspaceTab::DiffReview;
    ctrl.selected_diff_file = 0;
    ctrl.selected_diff_line = 0;
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_DIFF_FILE_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_diff_file, 1);
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_DIFF_LINE_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_diff_line, 1);

    // Verify Checkbox CAP_TOGGLE + ST_CHECKED reflects Diff acceptance state
    let tree_before = build_semantic_tree(&ctrl);
    let chk = tree_before.find(NID_DIFF_FOOTER_BASE + 2).unwrap();
    assert_eq!(chk.role, Role::Checkbox);
    assert_ne!(chk.states & CAP_TOGGLE, 0);
    assert_eq!(chk.states & ST_CHECKED, 0);
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_DIFF_FOOTER_BASE + 2, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    let tree_after = build_semantic_tree(&ctrl);
    assert_ne!(tree_after.find(NID_DIFF_FOOTER_BASE + 2).unwrap().states & ST_CHECKED, 0);

    ctrl.active_tab = WorkspaceTab::TimeMachine;
    let _ = ctrl.save_checkpoint("scroll-cp", "second cp for scroll");
    ctrl.selected_cp = 0;
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_CP_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.selected_cp, 1);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_16_nid_app_ctl_full_command_workflows_all_5_tabs() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s16_app_ctl");

    let run_cmd = |ctrl: &mut HerdController<StdEnv>,
                   bridge: &mut MockOsBridge,
                   act_id: u32,
                   cmd: &str|
     -> SemanticOutcome {
        let tree = build_semantic_tree(ctrl);
        let mut log = std::mem::replace(&mut ctrl.sem_log, SemanticLogger::new("agentherd"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            act_id,
            Some(SemanticAction::Command(cmd)),
            &mut log,
            1000 + (act_id as u64) * 600,
            Some(&tree),
            |nid, a| handle_semantic_act(ctrl, bridge, nid, a),
        );
        let domain = std::mem::replace(&mut ctrl.sem_log, log);
        merge_semantic_log(&mut ctrl.sem_log, &domain);
        out
    };

    // Meta commands: help, schema, status
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 1, "help"), SemanticOutcome::Ok);
    assert!(ctrl.status.contains("lane."));
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 2, "schema"), SemanticOutcome::Ok);
    assert!(ctrl.status.contains("schema v3:"));
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 3, "status"), SemanticOutcome::Ok);
    assert!(ctrl.status.contains("tab=cockpit"));

    // --- Tab 0: Cockpit full workflow ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 4, "tab cockpit"), SemanticOutcome::Ok);
    assert_eq!(ctrl.active_tab, WorkspaceTab::Cockpit);
    let orig_lanes = ctrl.swarm.lanes.len();
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 5, "lane.spawn AutoWorker"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes.len(), orig_lanes + 1);
    assert_eq!(ctrl.swarm.lanes[ctrl.selected_lane].name, "AutoWorker");

    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 6, "lane.select 3"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_lane, 3);
    assert_eq!(ctrl.swarm.lanes[3].state, LaneState::Blocked);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 7, "lane.approve"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes[3].state, LaneState::Working);

    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 8, "lane.select 0"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes[0].state, LaneState::Done);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 9, "lane.ack"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes[0].state, LaneState::Idle);

    let prof_before = ctrl.swarm.lanes[0].profile;
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 10, "lane.model"), SemanticOutcome::Ok);
    assert_ne!(ctrl.swarm.lanes[0].profile, prof_before);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 11, "lane.model claude-opus"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes[0].profile, ModelProfile::ClaudeOpus);

    assert_eq!(
        run_cmd(&mut ctrl, &mut bridge, 12, "lane.prompt Audit semantic v3"),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.swarm.lanes[0].state, LaneState::Working);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 13, "scroll down"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_lane, 1);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 14, "scroll up"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_lane, 0);

    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 15, "lane.select AutoWorker"), SemanticOutcome::Ok);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 16, "lane.kill"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.lanes.len(), orig_lanes);

    // --- Tab 1: UltraWork DAG full workflow ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 17, "tab ultrawork"), SemanticOutcome::Ok);
    assert_eq!(ctrl.active_tab, WorkspaceTab::UltraWork);
    let orig_tasks = ctrl.swarm.tasks.len();
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 18, "dag.select 1"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_task, 1);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 19, "dag.add Audit v3 router"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.tasks.len(), orig_tasks + 1);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 20, "dag.step"), SemanticOutcome::Ok);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 21, "dag.step 2"), SemanticOutcome::Ok);

    // --- Tab 2: AgentBus full workflow ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 22, "tab agentbus"), SemanticOutcome::Ok);
    assert_eq!(ctrl.active_tab, WorkspaceTab::AgentBus);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 23, "bus.probe"), SemanticOutcome::Ok);
    assert!(ctrl.swarm.bus_online);
    bridge.inbox.push(String::from("from=peer1 topic=ping body=hello-v3"));
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 24, "bus.poll"), SemanticOutcome::Ok);
    assert!(ctrl.swarm.messages.iter().any(|m| m.body.contains("hello-v3")));
    let topic_before = ctrl.bus_topic_idx;
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 25, "bus.topic"), SemanticOutcome::Ok);
    assert_ne!(ctrl.bus_topic_idx, topic_before);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 26, "bus.peer host"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.bus_peers[ctrl.bus_target_idx], "host");
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 27, "bus.send Sync semantic v3"), SemanticOutcome::Ok);
    assert!(bridge.calls.iter().any(|(_, a)| a.contains("Sync semantic v3")));
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 28, "bus.export_host v3-host-snap"), SemanticOutcome::Ok);
    assert_eq!(
        ctrl.swarm.checkpoints[ctrl.selected_cp].tier2_fmsave_ref,
        "v3-host-snap.fmsave"
    );

    // --- Tab 3: DiffReview full workflow ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 29, "tab diff"), SemanticOutcome::Ok);
    assert_eq!(ctrl.active_tab, WorkspaceTab::DiffReview);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 30, "diff.file 0"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_diff_file, 0);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 31, "diff.line 4"), SemanticOutcome::Ok);
    assert_eq!(ctrl.selected_diff_line, 4);
    assert_eq!(
        run_cmd(&mut ctrl, &mut bridge, 32, "diff.annotate Verify CAP_SCROLL bit"),
        SemanticOutcome::Ok
    );
    assert_eq!(
        ctrl.swarm.diffs[0].lines[4].note.as_deref(),
        Some("Verify CAP_SCROLL bit")
    );
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 33, "diff.send_review"), SemanticOutcome::Ok);
    assert!(ctrl.swarm.diffs[0].lines[4].note_sent);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 34, "diff.accept"), SemanticOutcome::Ok);
    assert!(ctrl.swarm.diffs[0].accepted);

    // --- Tab 4: TimeMachine full workflow ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 35, "tab timemachine"), SemanticOutcome::Ok);
    assert_eq!(ctrl.active_tab, WorkspaceTab::TimeMachine);
    let cp_before = ctrl.swarm.checkpoints.len();
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 36, "tm.save v3-baseline"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.checkpoints.len(), cp_before + 1);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 37, "tm.verify"), SemanticOutcome::Ok);
    assert_eq!(ctrl.last_verify_ok, Some(true));
    assert_eq!(
        run_cmd(&mut ctrl, &mut bridge, 38, "tm.export /home/v3_cmd_export.herd"),
        SemanticOutcome::Ok
    );
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 39, "tm.fork v3-exp"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.active_branch, "v3-exp");
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 40, "tm.restore 0"), SemanticOutcome::Ok);
    assert_eq!(ctrl.swarm.active_branch, "main");
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 41, "tm.restore v3-baseline"), SemanticOutcome::Ok);
    assert_eq!(
        run_cmd(&mut ctrl, &mut bridge, 42, "tm.import /home/v3_cmd_export.herd"),
        SemanticOutcome::Ok
    );

    // --- SetValue fallback on NID_APP_CTL ---
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_APP_CTL, SemanticAction::SetValue("tab cockpit")),
        SemanticOutcome::Ok
    );
    assert_eq!(ctrl.active_tab, WorkspaceTab::Cockpit);
    assert_eq!(
        handle_semantic_act(&mut ctrl, &mut bridge, NID_APP_CTL, SemanticAction::SetValue("status")),
        SemanticOutcome::Ok
    );
    assert!(ctrl.status.contains("tab=cockpit"));

    // --- Invalid / error paths ---
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 43, "nonexistent.cmd"), SemanticOutcome::Unsupported);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 44, "tab bogus"), SemanticOutcome::Unsupported);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 45, "lane.select 99"), SemanticOutcome::Unsupported);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 46, "scroll sideways"), SemanticOutcome::Unsupported);
    assert_eq!(run_cmd(&mut ctrl, &mut bridge, 47, "tm.restore 999"), SemanticOutcome::Unsupported);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_17_semantic_logger_hooks_bounded_and_redacted() {
    let (d, mut ctrl, mut bridge) = new_ctrl("s17_sem_log");

    // 1. Startup lifecycle hook recorded on controller init
    assert!(
        ctrl.sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Lifecycle && e.verb == "app.start"),
        "expected app.start lifecycle entry in sem_log"
    );

    // 2. Exercise representative actions across all 5 tabs + secret prompt redaction + error hook
    ctrl.spawn_lane(Some("LogBot"), AgentRole::Coder, ModelProfile::CodexFast).unwrap();
    ctrl.send_prompt_to_selected(&mut bridge, Some("Use Authorization Bearer sk-secret-999"));
    ctrl.selected_lane = 3;
    ctrl.approve_selected_hitl(&mut bridge);
    ctrl.add_dag_task(Some("Check log hook"));
    ctrl.run_ultrawork_step();
    ctrl.probe_fmos_bus(&mut bridge);
    ctrl.poll_bus_inbox(&mut bridge);
    ctrl.send_bus_console_msg(&mut bridge, Some("api_key=super-secret-value"));
    ctrl.annotate_selected_diff_line(Some("Check redaction"));
    ctrl.accept_selected_diff();
    ctrl.save_checkpoint("log-cp", "verify log").unwrap();
    assert!(ctrl.verify_store());
    let _ = ctrl.restore_checkpoint_by_id("missing-checkpoint-id");

    // Confirm zero plaintext secrets leaked into sem_log
    for e in ctrl.sem_log.entries() {
        assert!(
            !e.detail.contains("sk-secret-999") && !e.detail.contains("super-secret-value"),
            "plaintext secret leaked into sem_log: {:?}",
            e
        );
    }
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd && e.verb == "lane.spawn"));
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd && e.verb == "dag.step"));
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::NetSrv && e.verb == "bus.probe"));
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::FileIo && e.verb == "tm.save"));
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::FileIo && e.verb == "tm.verify"));
    assert!(ctrl.sem_log.entries().iter().any(|e| e.kind == LogKind::Error && e.verb == "tm.restore"));

    // 3. Official app-semantic v2 bounded + coalesced + redacted contract verifier!
    assert_logger_bounded_and_redacted(&mut ctrl.sem_log);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn scenario_18_schema_json_valid_bounded_and_matches_file() {
    let (d, mut ctrl, _bridge) = new_ctrl("s18_schema");

    const REQUIRED_VERBS: &[&str] = &[
        "tab",
        "lane.spawn",
        "lane.select",
        "lane.approve",
        "lane.ack",
        "lane.model",
        "lane.kill",
        "lane.prompt",
        "dag.step",
        "dag.add",
        "dag.select",
        "bus.probe",
        "bus.poll",
        "bus.topic",
        "bus.peer",
        "bus.send",
        "bus.export_host",
        "diff.file",
        "diff.line",
        "diff.annotate",
        "diff.send_review",
        "diff.accept",
        "tm.save",
        "tm.restore",
        "tm.fork",
        "tm.verify",
        "tm.export",
        "scroll",
        "help",
        "schema",
        "status",
    ];

    // Validate live schema_json across all 5 tabs
    for tab in WorkspaceTab::ALL {
        ctrl.active_tab = tab;
        let js = schema_json(&ctrl);
        assert!(
            js.len() <= SCHEMA_JSON_MAX,
            "schema_json on {tab:?} exceeded 8 KiB ({} bytes)",
            js.len()
        );
        validate_json(&js).unwrap_or_else(|e| panic!("invalid schema_json on {tab:?}: {e}"));
        assert!(js.contains("\"app_id\":\"agentherd\""));
        assert!(js.contains("\"commands\":["));
        assert!(js.contains("\"controls\":["));
        assert!(js.contains("\"label\":\"AgentHerd Control\""));
        for &verb in REQUIRED_VERBS {
            assert!(
                js.contains(&format!("\"verb\":\"{verb}\"")),
                "schema_json missing required verb '{verb}'"
            );
        }
    }

    // Validate checked-in semantic.schema.json file on disk
    let schema_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("semantic.schema.json");
    let disk_json = fs::read_to_string(&schema_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", schema_path.display()));
    assert!(
        disk_json.len() <= SCHEMA_JSON_MAX,
        "semantic.schema.json exceeded 8 KiB ({} bytes)",
        disk_json.len()
    );
    validate_json(&disk_json).expect("semantic.schema.json must be valid JSON");
    assert!(disk_json.contains("\"app_id\":\"agentherd\""));
    ctrl.active_tab = WorkspaceTab::Cockpit;
    assert_eq!(
        disk_json.trim(),
        schema_json(&ctrl),
        "semantic.schema.json must match live schema_json(&ctrl) on default Cockpit tab"
    );
    for cmd in COMMANDS {
        assert!(
            disk_json.contains(&format!("\"verb\":\"{}\"", cmd.verb)),
            "semantic.schema.json missing COMMANDS verb '{}'",
            cmd.verb
        );
    }

    let _ = fs::remove_dir_all(&d);
}
