//! Host integration tests for `fmonto` dual-mode CLI, GUI view-model, crash-safe `.FM0/.FM1`
//! persistence, lazy inference + proof trees, and OS-native `app-semantic` invariants.

use std::fs;
use std::path::PathBuf;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree, ST_INTERACTIVE};
use fmonto::std_env::StdEnv;
use fmonto_app::cli::{exec_cli, split_args};
use fmonto_app::layout::{WIN_H, WIN_W};
use fmonto_app::model::{FilterTab, FmontoModel, InspectorTab};
use fmonto_app::semantic::{
    build_semantic_tree, handle_semantic_act, NID_CLEAR_SEARCH, NID_EXPORT, NID_FILTER_BASE,
    NID_INSP_PRIMARY, NID_INSP_TAB_BASE, NID_MATCH_MODE, NID_REACH, NID_REMEMBER, NID_REOPEN,
    NID_ROW_BASE, NID_SEARCH_INPUT, NID_VERIFY,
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
            tree.assert_valid(WIN_W, WIN_H);
            assert_strictly_non_overlapping(&tree);
            let inter = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                inter >= 16,
                "expected >=16 interactive nodes in ({ftab:?}, {itab:?}), got {inter}"
            );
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
