//! O5 Stage 3 Final Gate (`DESIGN.ko.md` §9):
//! - Combined non-test engine LoC (`shared/fmonto/src/` + `shared/fmonto-onto/src/`) <= 10,000
//! - Incremental `ReplaceGraph` + crash-reopen durability & query parity
//! - Schema-change transaction validation (retroactive constraint enforcement)
//! - FreeModOS sandbox AI agent memory workflow (first product target)

use std::fs;
use std::path::PathBuf;

use fmonto::env::Config;
use fmonto::std_env::StdEnv;
use fmonto_onto::schema::Dir;
use fmonto_onto::{
    Fact, MatchMode, OntoError, OntoOp, OntoStore, ReachStart, RecentQuery, ScanQuery, TermVal,
    ValKind, C_ACYCLIC, C_CLASS, C_CONSTRAINT, C_TRANSITIVE, DT_STRING, GRAPH_SCHEMA, P_DATATYPE,
    P_INVERSE_OF, P_LABEL, P_MAX_COUNT, P_ON_CLASS, P_ON_PROP, P_SUB_CLASS, P_TYPE,
};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fmonto_o5_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn o5_gate_combined_engine_loc_strictly_under_10000() {
    let onto_src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let store_src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fmonto/src");
    let count_dir = |dir: &PathBuf| -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| {
                let p = e.ok()?.path();
                (p.extension().and_then(|s| s.to_str()) == Some("rs"))
                    .then(|| fs::read_to_string(&p).unwrap().lines().count())
            })
            .sum()
    };
    let fmonto_loc = count_dir(&store_src);
    let onto_loc = count_dir(&onto_src);
    let combined = fmonto_loc + onto_loc;
    println!(
        "=== O5 Gate 1: fmonto={fmonto_loc} LoC + fmonto-onto={onto_loc} LoC = {combined} / 10000 limit ==="
    );
    assert!(
        combined <= 10_000,
        "STOPPING CRITERION BREACHED: combined engine LoC {combined} > 10,000"
    );
}

#[test]
fn o5_replace_graph_and_crash_reopen_parity() {
    let d = tmp_dir("replace_reopen");
    let env = StdEnv::new(d.join("RR"));
    let mut onto = OntoStore::create(env.clone(), Config::default()).unwrap();
    let g_a = onto.intern_term(TermVal::Entity("file:a.rs".into()), 0, 0).unwrap();
    let g_b = onto.intern_term(TermVal::Entity("file:b.rs".into()), 0, 0).unwrap();
    let p_calls = onto.intern_term(TermVal::Entity("p:calls".into()), 0, 0).unwrap();
    let p_called_by = onto.intern_term(TermVal::Entity("p:calledBy".into()), 0, 0).unwrap();
    let f1 = onto.intern_term(TermVal::Entity("fn:a.rs#f1".into()), g_a, 10).unwrap();
    let f2 = onto.intern_term(TermVal::Entity("fn:b.rs#f2".into()), g_b, 20).unwrap();
    let f3 = onto.intern_term(TermVal::Entity("fn:b.rs#f3".into()), g_b, 30).unwrap();

    onto.commit(&[OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_called_by, P_INVERSE_OF, p_calls))], b"sc")
        .unwrap();
    onto.commit(
        &[
            OntoOp::Assert(Fact::live(g_a, f1, p_calls, f2)),
            OntoOp::Assert(Fact::live(g_b, f2, p_calls, f3)),
        ],
        b"init",
    )
    .unwrap();

    // Incrementally replace ONLY `file:a.rs` (`g_a`): f1 now calls f3 instead of f2!
    // `file:b.rs` (`g_b`) must remain completely intact!
    onto.commit(
        &[OntoOp::ReplaceGraph { g: g_a, facts: vec![Fact::live(g_a, f1, p_calls, f3)] }],
        b"reindex_a",
    )
    .unwrap();

    // Simulate sudden restart (drop without special shutdown, reopen with full recovery).
    drop(onto);
    let mut reopened = OntoStore::open(env, Config::default()).unwrap();

    let f2_callers = reopened
        .scan(&ScanQuery { s: Some(f2), p: Some(p_called_by), include_inferred: true, ..ScanQuery::default() })
        .unwrap();
    assert!(f2_callers.rows.is_empty(), "old f1->f2 edge should be gone");

    let f3_callers = reopened
        .scan(&ScanQuery { s: Some(f3), p: Some(p_called_by), include_inferred: true, with_proof: true, ..ScanQuery::default() })
        .unwrap();
    let caller_ids: Vec<u64> = f3_callers.rows.iter().map(|r| r.o).collect();
    assert!(caller_ids.contains(&f1) && caller_ids.contains(&f2));
    assert_eq!(caller_ids.len(), 2);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn o5_schema_change_retroactive_validation_and_agent_memory_workflow() {
    let d = tmp_dir("agent_mem");
    let env = StdEnv::new(d.join("MEM"));
    let mut onto = OntoStore::create(env.clone(), Config::default()).unwrap();
    onto.set_verified_uid(Some(1000));

    // Define FreeModOS sandbox AI agent memory ontology (first product target!):
    // Classes: FactItem, Decision subClassOf FactItem, ConstraintNote subClassOf FactItem
    // Relations: supersedes (Transitive + Acyclic), supersededBy (inverseOf supersedes),
    //            summary (String), updatedAt (TimestampMs)
    let g_sess1 = onto.intern_term(TermVal::Entity("agent:session/1".into()), 0, 0).unwrap();
    let g_sess2 = onto.intern_term(TermVal::Entity("agent:session/2".into()), 0, 0).unwrap();
    let c_item = onto.intern_term(TermVal::Entity("mem:Item".into()), 0, 0).unwrap();
    let c_dec = onto.intern_term(TermVal::Entity("mem:Decision".into()), 0, 0).unwrap();
    let p_sup = onto.intern_term(TermVal::Entity("mem:supersedes".into()), 0, 0).unwrap();
    let p_sup_by = onto.intern_term(TermVal::Entity("mem:supersededBy".into()), 0, 0).unwrap();
    let p_sum = onto.intern_term(TermVal::Entity("mem:summary".into()), 0, 0).unwrap();
    let p_ts = onto.intern_term(TermVal::Entity("mem:updatedAt".into()), 0, 0).unwrap();
    let con_max = onto.intern_term(TermVal::Entity("con:oneSummary".into()), 0, 0).unwrap();
    let one = onto.intern_term(TermVal::Int(1), 0, 0).unwrap();

    onto.commit(
        &[
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_item, P_TYPE, C_CLASS)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_dec, P_SUB_CLASS, c_item)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup, P_TYPE, C_TRANSITIVE)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup, P_TYPE, C_ACYCLIC)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup_by, P_INVERSE_OF, p_sup)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sum, P_DATATYPE, DT_STRING)),
        ],
        b"mem:schema",
    )
    .unwrap();

    let d1 = onto.intern_term(TermVal::Entity("dec:001".into()), g_sess1, 1).unwrap();
    let d2 = onto.intern_term(TermVal::Entity("dec:002".into()), g_sess2, 1).unwrap();
    let s1 = onto.intern_term(TermVal::Str("Use SQLite".into()), 0, 0).unwrap();
    let s2 = onto.intern_term(TermVal::Str("Switch to fmonto-onto".into()), 0, 0).unwrap();
    let s2_dup = onto.intern_term(TermVal::Str("Extra summary".into()), 0, 0).unwrap();
    let ts1 = onto.intern_term(TermVal::Timestamp(1_766_600_000_000), 0, 0).unwrap();
    let ts2 = onto.intern_term(TermVal::Timestamp(1_766_600_100_000), 0, 0).unwrap();

    onto.commit(
        &[
            OntoOp::Assert(Fact::live(g_sess1, d1, P_TYPE, c_dec)),
            OntoOp::Assert(Fact::live(g_sess1, d1, P_LABEL, s1)),
            OntoOp::Assert(Fact::live(g_sess1, d1, p_sum, s1)),
            OntoOp::Assert(Fact::live(g_sess1, d1, p_ts, ts1)),
            OntoOp::Assert(Fact::live(g_sess2, d2, P_TYPE, c_dec)),
            OntoOp::Assert(Fact::live(g_sess2, d2, P_LABEL, s2)),
            OntoOp::Assert(Fact::live(g_sess2, d2, p_sum, s2)),
            OntoOp::Assert(Fact::live(g_sess2, d2, p_sum, s2_dup)), // 2 summaries on d2!
            OntoOp::Assert(Fact::live(g_sess2, d2, p_sup, d1)),
            OntoOp::Assert(Fact::live(g_sess2, d2, p_ts, ts2)),
        ],
        b"mem:data",
    )
    .unwrap();

    // Adding a retroactive `maxCount=1` constraint on `p_sum` MUST be rejected because `d2` has 2 summaries!
    let err = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_TYPE, C_CONSTRAINT)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_ON_CLASS, c_item)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_ON_PROP, p_sum)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_MAX_COUNT, one)),
            ],
            b"retro_reject",
        )
        .unwrap_err();
    assert!(matches!(err, OntoError::ConstraintViolated(_)));

    // Retract extra summary, then schema tightening succeeds!
    onto.commit(&[OntoOp::Retract(Fact::live(g_sess2, d2, p_sum, s2_dup).key)], b"fix").unwrap();
    onto.commit(
        &[
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_TYPE, C_CONSTRAINT)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_ON_CLASS, c_item)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_ON_PROP, p_sum)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, con_max, P_MAX_COUNT, one)),
        ],
        b"retro_ok",
    )
    .unwrap();

    // Agent queries: recent decisions, search by superclass `c_item`, reach, first_of, explain!
    let rec = onto.recent(&RecentQuery { time_prop: p_ts, class_filter: Some(c_item), graph_filter: None, cursor: None, limit: 5 }).unwrap();
    assert_eq!(rec.rows.len(), 2);
    assert_eq!(rec.rows[0].1, d2);
    let hit = onto.search("fmonto", MatchMode::Contains, true, Some(c_item), 5).unwrap();
    assert_eq!(hit.rows[0].id, d2);
    let rch = onto.reach(ReachStart::Nodes(vec![d1]), &[p_sup_by], Dir::Fwd, 3, None, true, true, 5).unwrap();
    assert_eq!(rch.rows[0].node, d2);
    let fo = onto.first_of(d2, p_sum, &[g_sess2, g_sess1], Some(ValKind::String), false).unwrap();
    assert_eq!(fo.rows[0].1.val, TermVal::Str("Switch to fmonto-onto".into()));
    let ex = onto.explain(d1, p_sup_by, d2, None).unwrap();
    assert_eq!(ex.rows.len(), 1);
    let _ = fs::remove_dir_all(&d);
}
