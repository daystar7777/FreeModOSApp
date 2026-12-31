//! Host integration tests for `fmonto` dual-mode CLI, GUI view-model, crash-safe `.FM0/.FM1`
//! persistence, lazy inference + proof trees, and OS-native `app-semantic` invariants.

use std::fs;
use std::path::PathBuf;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
    NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SECRET,
};
use fmonto::std_env::StdEnv;
use fmonto_app::cli::{exec_cli, split_args};
use fmonto_app::layout::{WIN_H, WIN_W};
use fmonto_app::model::{FilterTab, FmontoModel, InspectorTab};
use fmonto_app::semantic::{
    build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
    NID_CLEAR_SEARCH, NID_EXPORT, NID_FACTS_SCROLL, NID_FILTER_BASE, NID_INSPECTOR_BODY,
    NID_INSP_PRIMARY, NID_INSP_TAB_BASE, NID_MATCH_MODE, NID_PASSPHRASE_INPUT, NID_REACH,
    NID_REMEMBER, NID_REOPEN, NID_ROW_BASE, NID_SEARCH_INPUT, NID_VERIFY,
};
use gui_core::Rect;

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fmonto_store_app_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn run_cli(db: &str, cmd: &str) -> (i32, String) {
    let mut args = vec!["--db".into(), db.into()];
    args.extend(split_args(cmd));
    exec_cli(
        &args,
        |p| StdEnv::new(PathBuf::from(p)),
        |p| fs::read_to_string(p).map_err(|e| format!("{e}")),
    )
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    !(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top)
}

fn assert_strictly_non_overlapping(tree: &SemanticTree) {
    let nodes = tree.nodes();
    for i in 0..nodes.len() {
        for j in (i + 1)..nodes.len() {
            assert!(
                !rects_overlap(nodes[i].rect, nodes[j].rect),
                "semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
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
fn cli_agent_memory_transitive_inverse_explain_and_jsonl_roundtrip() {
    let d = tmp_dir("cli");
    let db = d.join("ONTO").to_string_lossy().into_owned();

    let (rc, out) = run_cli(&db, "init");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("version=1.0"));

    assert_eq!(run_cli(&db, "agent-remember s1 dec:1 'Use SQLite'").0, 0);
    assert_eq!(
        run_cli(&db, "agent-remember s2 dec:2 'Switch to fmonto' --supersedes dec:1").0,
        0
    );
    assert_eq!(
        run_cli(&db, "agent-remember s3 dec:3 'Freeze format v1.0' --supersedes dec:2").0,
        0
    );

    let (rc, out) = run_cli(&db, "explain dec:1 mem:supersededBy dec:3");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("OK explain proofs=1"), "{out}");
    assert!(out.contains("Transitive") || out.contains("Inverse"), "{out}");

    let (rc, out) = run_cli(&db, "agent-recall dec:");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("dec:1") && out.contains("dec:3"), "{out}");

    let (rc, jsonl) = run_cli(&db, "export --format jsonl");
    assert_eq!(rc, 0);
    let jl_path = d.join("dump.jsonl");
    fs::write(&jl_path, &jsonl).unwrap();

    let db2 = d.join("ONTO2").to_string_lossy().into_owned();
    assert_eq!(run_cli(&db2, "init").0, 0);
    let (rc, out) = run_cli(&db2, &format!("import {}", jl_path.display()));
    assert_eq!(rc, 0, "{out}");
    let (rc, out) = run_cli(&db2, "explain dec:1 mem:supersededBy dec:3");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("OK explain proofs=1"), "{out}");
    let (rc, out) = run_cli(&db2, "verify");
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("intact=true"), "{out}");

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn gui_model_showcase_inferred_proofs_and_persistence_reopen() {
    let d = tmp_dir("gui");
    let db_path = d.join("ONTO");
    let env = StdEnv::new(db_path.clone());
    let mut model = FmontoModel::new(env, &db_path.to_string_lossy(), false);

    assert!(model.raw_total >= 16, "expected >=16 asserted facts, got {}", model.raw_total);
    assert!(model.inferred_total >= 4, "expected >=4 inferred facts, got {}", model.inferred_total);
    assert!(!model.rows.is_empty());
    assert!(!model.proof_lines.is_empty());

    let before_commit = model.stats().unwrap().last_commit;
    model.set_search("Zero-float verified checkpoint");
    model.remember_new_decision();
    let after_commit = model.stats().unwrap().last_commit;
    assert!(after_commit > before_commit, "remember_new_decision must increment commit");

    // Verify CRC32C blocks
    model.verify_store();
    assert_eq!(model.last_verify_ok, Some(true));

    // Close & reopen from disk and assert persisted commit survives!
    model.reopen_store();
    assert_eq!(model.stats().unwrap().last_commit, after_commit);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn semantic_tree_strictly_valid_non_overlapping_and_interactive_actions_work() {
    let d = tmp_dir("sem");
    let db_path = d.join("ONTO");
    let env = StdEnv::new(db_path.clone());
    let mut model = FmontoModel::new(env, &db_path.to_string_lossy(), false);

    let mut exported_bytes = 0usize;

    for ftab in FilterTab::ALL {
        model.set_filter_tab(ftab);
        for itab in InspectorTab::ALL {
            model.set_inspector_tab(itab);
            let tree = build_semantic_tree(&model);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert_strictly_non_overlapping(&tree);
            let inter = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                inter >= 18,
                "expected >=18 interactive nodes in ({ftab:?}, {itab:?}), got {inter}"
            );
            let ctl = tree.find(NID_APP_CTL).unwrap();
            assert_eq!(ctl.role, Role::Command);
            assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
            let scroll_node = tree.find(NID_FACTS_SCROLL).unwrap();
            assert_eq!(scroll_node.role, Role::ScrollArea);
            assert_ne!(scroll_node.states & CAP_SCROLL, 0);
            let pass_node = tree.find(NID_PASSPHRASE_INPUT).unwrap();
            assert_eq!(pass_node.role, Role::Password);
            assert_ne!(pass_node.states & ST_SECRET, 0);
            assert!(pass_node.value.is_empty());
        }
    }

    // Exercise semantic actions end-to-end
    let noop_write = |_p: &str, b: &[u8]| {
        exported_bytes = b.len();
        Ok(())
    };
    assert_eq!(
        handle_semantic_act(&mut model, noop_write, NID_FILTER_BASE + 2, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(model.filter_tab, FilterTab::Inferred);

    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_SEARCH_INPUT,
            SemanticAction::SetValue("dec:")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(model.search, "dec:");

    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_MATCH_MODE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_CLEAR_SEARCH, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(model.search.is_empty());

    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_FILTER_BASE, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_ROW_BASE, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_REACH, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(model.inspector_tab, InspectorTab::Reach);
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_INSP_PRIMARY, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(model.reach_rev);

    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_VERIFY, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(model.last_verify_ok, Some(true));

    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_REMEMBER, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, b| {
                exported_bytes = b.len();
                Ok(())
            },
            NID_EXPORT,
            SemanticAction::Invoke
        ),
        SemanticOutcome::Ok
    );
    assert!(exported_bytes > 200, "JSONL export must be non-empty");

    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_REOPEN, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_INSP_TAB_BASE + 2, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    assert_eq!(model.inspector_tab, InspectorTab::Stats);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn semantic_v3_commands_snapshots_branches_fork_diff_restore_scroll_adjust() {
    let d = tmp_dir("v3_cmds");
    let db_path = d.join("ONTO");
    let env = StdEnv::new(db_path.clone());
    let mut model = FmontoModel::new(env, &db_path.to_string_lossy(), false);
    let mut exported = 0usize;

    // Initial genesis checkpoint exists
    assert_eq!(model.active_branch, "main");
    assert_eq!(model.checkpoints.len(), 1);
    assert_eq!(model.checkpoints[0].name, "genesis");

    // 1. Snapshot & Checkpoint via Command + SetValue fallback on NID_APP_CTL
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("snapshot base-snap")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(model.checkpoints.len(), 2);

    // 2. Assert custom quad + Remember decision, then Diff against base-snap
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::SetValue("assert g=kg:arch s=mod:new p=kg:dependsOn o=mod:fmonto-core")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("remember note=\"Add semantic v3\"")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("checkpoint after-edit")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(model.checkpoints.len(), 3);

    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("diff from=base-snap to=after-edit")
        ),
        SemanticOutcome::Ok
    );
    assert!(model.diff_summary.contains("base-snap -> after-edit"));
    assert!(model.diff_summary.contains("+"));

    // 3. Branch & Fork from earlier checkpoint
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("branch exp-alpha")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(model.active_branch, "exp-alpha");

    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("fork name=exp-clean from=base-snap")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(model.active_branch, "exp-clean");
    // Restored from base-snap -> mod:new should no longer be live!
    assert!(!model.rows.iter().any(|r| r.s_text == "mod:new"));

    // 4. Restore back to after-edit checkpoint -> mod:new returns!
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("restore after-edit")
        ),
        SemanticOutcome::Ok
    );
    assert!(model.rows.iter().any(|r| r.s_text == "mod:new"));

    // 5. Retract, verify, filter, inspector, search, match_mode, reach, explain, export, reopen
    for cmd in [
        "retract g=kg:arch s=mod:new p=kg:dependsOn o=mod:fmonto-core",
        "verify",
        "filter inferred",
        "filter all",
        "inspector stats",
        "inspector proof",
        "search dec:",
        "match_mode prefix",
        "search.clear",
        "match_mode cycle",
        "row.select 0",
        "reach rev",
        "reach toggle",
        "explain",
        "checkpoint.select base-snap",
        "scroll down",
        "reopen",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command failed: {cmd}"
        );
    }
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, b| {
                exported = b.len();
                Ok(())
            },
            NID_APP_CTL,
            SemanticAction::Command("export")
        ),
        SemanticOutcome::Ok
    );
    assert!(exported > 100);

    // 6. Scroll and Adjust actions on ScrollArea nodes
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_FACTS_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_FACTS_SCROLL, SemanticAction::Adjust("+2")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_INSPECTOR_BODY, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_INSPECTOR_BODY, SemanticAction::Adjust("=0")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_FACTS_SCROLL, SemanticAction::Focus),
        SemanticOutcome::Ok
    );

    // Malformed commands return Unsupported cleanly
    for bad in ["", "bogus_verb", "branch ", "fork ", "restore nope", "assert g=a", "filter nope"] {
        assert_eq!(
            handle_semantic_act(&mut model, |_p, _b| Ok(()), NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {bad:?}"
        );
    }

    let final_tree = build_semantic_tree(&model);
    final_tree.assert_valid_v3(WIN_W, WIN_H);
    assert_strictly_non_overlapping(&final_tree);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn semantic_v3_strict_passphrase_redaction_and_bounded_logger() {
    let d = tmp_dir("v3_crypto");
    let db_path = d.join("ONTO");
    let env = StdEnv::new(db_path.clone());
    let mut model = FmontoModel::new(env, &db_path.to_string_lossy(), false);

    let secret_a = "UltraSecretVaultPass!9988";
    let secret_b = "RotatedSecretKey!7766";

    // 1. Set passphrase via NID_PASSPHRASE_INPUT (Role::Password) through dispatch_action_logged
    let pre_tree = build_semantic_tree(&model);
    let mut log = core::mem::replace(&mut model.sem_log, SemanticLogger::new("fmonto"));
    let out1 = dispatch_action_logged(
        NID_PASSPHRASE_INPUT,
        101,
        Some(SemanticAction::SetValue(secret_a)),
        &mut log,
        2000,
        Some(&pre_tree),
        |nid, act| handle_semantic_act(&mut model, |_p, _b| Ok(()), nid, act),
    );
    let dom1 = core::mem::replace(&mut model.sem_log, log);
    merge_semantic_log(&mut model.sem_log, &dom1);
    assert_eq!(out1, SemanticOutcome::Ok);
    assert!(model.encryption_enabled);
    assert_eq!(model.encryption_key_no, 1);
    assert!(model.verify_passphrase(secret_a));
    assert!(!model.verify_passphrase("wrong-pass"));

    // 2. Rotate encryption key via NID_APP_CTL SetValue fallback (`password=...` auto-redacted)
    let pre_tree2 = build_semantic_tree(&model);
    let mut log2 = core::mem::replace(&mut model.sem_log, SemanticLogger::new("fmonto"));
    let cmd_str = format!("encrypt rotate password={secret_b}");
    let out2 = dispatch_action_logged(
        NID_APP_CTL,
        102,
        Some(SemanticAction::SetValue(&cmd_str)),
        &mut log2,
        2500,
        Some(&pre_tree2),
        |nid, act| handle_semantic_act(&mut model, |_p, _b| Ok(()), nid, act),
    );
    let dom2 = core::mem::replace(&mut model.sem_log, log2);
    merge_semantic_log(&mut model.sem_log, &dom2);
    assert_eq!(out2, SemanticOutcome::Ok);
    assert_eq!(model.encryption_key_no, 2);
    assert!(model.verify_passphrase(secret_b));
    assert!(!model.verify_passphrase(secret_a));

    // Check LogKind::Cmd recorded for NID_APP_CTL SetValue fallback
    assert!(model.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));

    // 3. ZERO plaintext passphrase leak anywhere: tree, status, schema, or sem_log!
    let tree = build_semantic_tree(&model);
    tree.assert_valid_v3(WIN_W, WIN_H);
    let schema = schema_json(&model);
    for secret in [secret_a, secret_b] {
        assert!(!model.status.contains(secret), "status leaked secret!");
        assert!(!schema.contains(secret), "schema leaked secret!");
        for node in tree.nodes() {
            assert!(!node.label.contains(secret), "node label leaked secret!");
            assert!(!node.value.contains(secret), "node value leaked secret!");
        }
        for entry in model.sem_log.entries() {
            assert!(!entry.target.contains(secret), "log target leaked secret: {entry:?}");
            assert!(!entry.detail.contains(secret), "log detail leaked secret: {entry:?}");
        }
    }

    // 4. Disable encryption cleanly
    assert_eq!(
        handle_semantic_act(
            &mut model,
            |_p, _b| Ok(()),
            NID_APP_CTL,
            SemanticAction::Command("encrypt off")
        ),
        SemanticOutcome::Ok
    );
    assert!(!model.encryption_enabled);

    // 5. Verify strict bounded ring + coalescing + secret redaction contract
    assert_logger_bounded_and_redacted(&mut model.sem_log);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn semantic_schema_json_valid_bounded_and_synced() {
    let d = tmp_dir("v3_schema");
    let db_path = d.join("ONTO");
    let env = StdEnv::new(db_path.clone());
    let model = FmontoModel::new(env, &db_path.to_string_lossy(), false);

    let json = schema_json(&model);
    assert!(
        json.len() <= SCHEMA_JSON_MAX,
        "schema_json exceeded 8 KiB: {} bytes",
        json.len()
    );
    assert!(json.contains("\"app_id\":\"fmonto\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
    }

    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(
        disk, json,
        "checked-in semantic.schema.json must match schema_json(&default_model)"
    );

    let _ = fs::remove_dir_all(&d);
}
