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
    build_semantic_tree, handle_semantic_act, NID_ACTION_BASE, NID_BUS_FOOTER_BASE,
    NID_DIFF_FOOTER_BASE, NID_INPUT_BAR, NID_INPUT_SUBMIT, NID_LANE_BASE, NID_NAV_TAB_BASE,
    NID_QUICK_SAVE, NID_TM_FOOTER_BASE,
};
use agentherd::store::HerdController;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree, ST_INTERACTIVE};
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
        tree.assert_valid(WIN_W, WIN_H);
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
