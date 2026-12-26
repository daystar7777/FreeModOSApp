//! O1 Verification: OrderVarint, relative key codecs, 3 removal semantics (Retract/Invalidate/Purge),
//! 4 schema rejection rules, all 7 query APIs, JSONL/N-Quads I/O, and single-fact commit I/O.

use std::fs;
use std::path::PathBuf;

use fmonto::env::{Alignment, Config, VolumeInfo};
use fmonto::std_env::StdEnv;
use fmonto_onto::codec::{decode_ov, encode_ov, pack_rel, unpack_rel};
use fmonto_onto::io::{export_jsonl, export_nquads, import_jsonl};
use fmonto_onto::schema::{Dir, SchemaError};
use fmonto_onto::{
    Completeness, Fact, FactKey, Granularity, MatchMode, OntoError, OntoOp, OntoStore, Origin,
    PartialReason, ReachStart, RecentQuery, ScanQuery, StaleStatus, TermVal, ValKind,
    ViolationKind, C_ACYCLIC, C_CLASS, C_CONSTRAINT, C_FUNCTIONAL, C_SYMMETRIC, C_TRANSITIVE,
    DT_INT64, DT_STRING, GRAPH_SCHEMA, P_DATATYPE, P_INVERSE_OF, P_LABEL, P_MAX_COUNT,
    P_MIN_COUNT, P_MODE, P_ON_CLASS, P_ON_PROP, P_RANGE, P_SCOPE, P_SUB_CLASS, P_SUB_PROP, P_TYPE,
    P_UNIQUE_KEY, V_GRAPH, V_REPORT,
};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fmonto_o1_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn o1_order_varint_monotonicity_and_rel_pack() {
    let edges: &[u64] = &[
        0, 1, 2, 119, 120, 238, 239, 240, 241, 1000, 2287, 2288, 2289, 65535, 67823, 67824,
        100_000, 0xFF_FFFF, 0x100_0000, 0xFFFF_FFFF, 0x1_0000_0000, 0xFF_FFFF_FFFF,
        0x100_0000_0000, 0xFFFF_FFFF_FFFF, 0x1_0000_0000_0000, 0xFF_FFFF_FFFF_FFFF,
        0x100_0000_0000_0000, u64::MAX - 1, u64::MAX,
    ];
    let mut prev: Option<(u64, Vec<u8>)> = None;
    for &v in edges {
        let mut buf = Vec::new();
        encode_ov(v, &mut buf);
        let (dec, used) = decode_ov(&buf).unwrap();
        assert_eq!(dec, v);
        assert_eq!(used, buf.len());
        if let Some((pv, pb)) = &prev {
            assert!(pv < &v);
            assert!(pb < &buf, "order violated: {pv} ({pb:02x?}) vs {v} ({buf:02x?})");
        }
        prev = Some((v, buf));
    }

    // Graph-relative packing keeps same-graph nearby lines in 1 byte each.
    for delta in [-119i64, -1, 0, 1, 119] {
        let (gr, dr) = pack_rel(500, 1000 + delta, 500, 1000);
        assert_eq!(gr, 0);
        let mut b1 = Vec::new();
        let mut b2 = Vec::new();
        encode_ov(gr, &mut b1);
        encode_ov(dr, &mut b2);
        assert_eq!(b1.len(), 1);
        assert_eq!(b2.len(), 1);
        assert_eq!(unpack_rel(gr, dr, 500, 1000), (500, 1000 + delta));
    }
    // Cross-graph preserves exact graph & line.
    let (gr, dr) = pack_rel(999, 42, 500, 1000);
    assert_eq!(gr, 999);
    assert_eq!(unpack_rel(gr, dr, 500, 1000), (999, 42));
}

#[test]
fn o1_schema_rejection_rules() {
    let d = tmp_dir("schema_rej");
    let mut onto = OntoStore::create(StdEnv::new(d.join("S")), Config::default()).unwrap();
    let g_user = onto.intern_term(TermVal::Entity("g:user".into()), 0, 0).unwrap();
    let p_a = onto.intern_term(TermVal::Entity("p:a".into()), 0, 0).unwrap();
    let p_b = onto.intern_term(TermVal::Entity("p:b".into()), 0, 0).unwrap();
    let p_sym = onto.intern_term(TermVal::Entity("p:sym".into()), 0, 0).unwrap();
    let p_tr = onto.intern_term(TermVal::Entity("p:tr".into()), 0, 0).unwrap();
    let p_sub_tr = onto.intern_term(TermVal::Entity("p:sub_tr".into()), 0, 0).unwrap();

    // 1. Schema statement outside GRAPH_SCHEMA must be rejected.
    let err = onto
        .commit(&[OntoOp::Assert(Fact::live(g_user, p_a, P_SUB_PROP, p_b))], b"r1")
        .unwrap_err();
    assert!(matches!(err, OntoError::Schema(SchemaError::SchemaOutsideSchemaGraph { .. })));

    // 2. Redefining built-in vocabulary (`1..=63`) must be rejected.
    let err = onto
        .commit(&[OntoOp::Assert(Fact::live(GRAPH_SCHEMA, P_SUB_PROP, P_SUB_PROP, p_b))], b"r2")
        .unwrap_err();
    assert!(matches!(err, OntoError::Schema(SchemaError::ReservedVocabularyRedefined { .. })));

    // 3. Literal datatype on reverse-involved property must be rejected.
    let err = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sym, P_TYPE, C_SYMMETRIC)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sym, P_DATATYPE, DT_STRING)),
            ],
            b"r3",
        )
        .unwrap_err();
    assert!(matches!(err, OntoError::Schema(SchemaError::LiteralDatatypeWithReverseRule { .. })));

    // 4. Cardinality on transitive (or super-property of transitive) must be rejected.
    let err = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sub_tr, P_TYPE, C_TRANSITIVE)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sub_tr, P_SUB_PROP, p_tr)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_tr, P_TYPE, C_FUNCTIONAL)),
            ],
            b"r4",
        )
        .unwrap_err();
    assert!(matches!(err, OntoError::Schema(SchemaError::CardinalityOnTransitiveProperty { .. })));

    // 5. Runtime literal assertion into a symmetric property must be rejected.
    onto.commit(&[OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sym, P_TYPE, C_SYMMETRIC))], b"ok")
        .unwrap();
    let e1 = onto.intern_term(TermVal::Entity("e:1".into()), g_user, 0).unwrap();
    let lit = onto.intern_term(TermVal::Str("not-an-entity".into()), 0, 0).unwrap();
    let err = onto
        .commit(&[OntoOp::Assert(Fact::live(g_user, e1, p_sym, lit))], b"r5")
        .unwrap_err();
    match err {
        OntoError::ConstraintViolated(vs) => {
            assert!(vs.iter().any(|v| v.kind == ViolationKind::LiteralInReverseProp));
        }
        other => panic!("expected ConstraintViolated, got {other:?}"),
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn o1_three_removal_semantics_and_purge_zero_residual() {
    let d = tmp_dir("removals");
    let env = StdEnv::new(d.join("R"));
    let mut onto = OntoStore::create(env.clone(), Config::default()).unwrap();
    let g = onto.intern_term(TermVal::Entity("g:1".into()), 0, 0).unwrap();
    let s = onto.intern_term(TermVal::Entity("e:alice".into()), g, 10).unwrap();
    let p = onto.intern_term(TermVal::Entity("p:note".into()), 0, 0).unwrap();
    let o1 = onto.intern_term(TermVal::Str("retract_me".into()), 0, 0).unwrap();
    let o2 = onto.intern_term(TermVal::Str("invalidate_me".into()), 0, 0).unwrap();
    let o3 = onto.intern_term(TermVal::Entity("e:secret_obj".into()), 0, 0).unwrap();

    let f1 = Fact::live(g, s, p, o1);
    let f2 = Fact::live(g, s, p, o2);
    let f3 = Fact::live(g, s, p, o3);
    let r_add = onto
        .commit(&[OntoOp::Assert(f1), OntoOp::Assert(f2), OntoOp::Assert(f3)], b"add")
        .unwrap();

    // Retract f1: gone from both live and closed scans.
    onto.commit(&[OntoOp::Retract(f1.key)], b"retract").unwrap();
    let live = onto
        .scan(&ScanQuery { s: Some(s), p: Some(p), include_inferred: false, include_closed: true, ..ScanQuery::default() })
        .unwrap();
    assert!(!live.rows.iter().any(|r| r.o == o1));

    // Invalidate f2, then re-assert f2 live: BOTH closed record and new live record coexist!
    let r_inv = onto.commit(&[OntoOp::Invalidate(f2.key)], b"inv").unwrap();
    onto.commit(&[OntoOp::Assert(f2)], b"reassert").unwrap();
    let all_f2 = onto
        .scan(&ScanQuery {
            s: Some(s),
            p: Some(p),
            o: Some(o2),
            include_inferred: false,
            granularity: Granularity::Occurrence,
            include_closed: true,
            ..ScanQuery::default()
        })
        .unwrap();
    assert_eq!(all_f2.rows.len(), 2);
    assert!(all_f2.rows.iter().any(|r| r.closed == 0));
    assert!(all_f2.rows.iter().any(|r| r.closed == r_inv.commit_no));

    // Purge f3 and drain fmonto background wipe -> completely gone after reopen.
    onto.commit(&[OntoOp::Purge(f3.key)], b"purge").unwrap();
    onto.store_mut().flush_background().unwrap();
    assert!(onto.store_mut().unwiped().unwrap().is_empty());
    drop(onto);

    let mut reopened = OntoStore::open(env, Config::default()).unwrap();
    let res = reopened
        .scan(&ScanQuery { s: Some(s), p: Some(p), o: Some(o3), include_inferred: false, include_closed: true, ..ScanQuery::default() })
        .unwrap();
    assert!(res.rows.is_empty());
    let ch = reopened.changes(r_add.commit_no, 100).unwrap();
    assert!(ch.rows.len() >= 3);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn o1_all_seven_queries_and_jsonl_nquads_roundtrip() {
    let d = tmp_dir("queries");
    let mut onto = OntoStore::create(StdEnv::new(d.join("Q")), Config::default()).unwrap();
    let g1 = onto.intern_term(TermVal::Entity("g:primary".into()), 0, 0).unwrap();
    let g2 = onto.intern_term(TermVal::Entity("g:fallback".into()), 0, 0).unwrap();
    let c_item = onto.intern_term(TermVal::Entity("c:Item".into()), 0, 0).unwrap();
    let c_task = onto.intern_term(TermVal::Entity("c:Task".into()), 0, 0).unwrap();
    let p_dep = onto.intern_term(TermVal::Entity("p:dependsOn".into()), 0, 0).unwrap();
    let p_rev = onto.intern_term(TermVal::Entity("p:requiredBy".into()), 0, 0).unwrap();
    let p_ts = onto.intern_term(TermVal::Entity("p:updatedAt".into()), 0, 0).unwrap();
    let p_val = onto.intern_term(TermVal::Entity("p:value".into()), 0, 0).unwrap();

    // Schema: Task subClassOf Item, dependsOn Transitive + Acyclic, requiredBy inverseOf dependsOn.
    onto.commit(
        &[
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_task, P_SUB_CLASS, c_item)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_dep, P_TYPE, C_TRANSITIVE)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_dep, P_TYPE, C_ACYCLIC)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_rev, P_INVERSE_OF, p_dep)),
        ],
        b"schema",
    )
    .unwrap();

    let a = onto.intern_term(TermVal::Entity("task:AlphaBuild".into()), g1, 1).unwrap();
    let b = onto.intern_term(TermVal::Entity("task:BetaTest".into()), g1, 2).unwrap();
    let c = onto.intern_term(TermVal::Entity("task:GammaShip".into()), g1, 3).unwrap();
    let t1 = onto.intern_term(TermVal::Timestamp(1_700_000_001_000), 0, 0).unwrap();
    let t2 = onto.intern_term(TermVal::Timestamp(1_700_000_002_000), 0, 0).unwrap();
    let t3 = onto.intern_term(TermVal::Timestamp(1_700_000_003_000), 0, 0).unwrap();
    let v_pri = onto.intern_term(TermVal::Str("from-g1".into()), 0, 0).unwrap();
    let v_fb = onto.intern_term(TermVal::Str("from-g2".into()), 0, 0).unwrap();
    let lbl = onto.intern_term(TermVal::Str("Alpha Main".into()), 0, 0).unwrap();

    let c_init = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(g1, a, P_TYPE, c_task)),
                OntoOp::Assert(Fact::live(g1, b, P_TYPE, c_task)),
                OntoOp::Assert(Fact::live(g1, c, P_TYPE, c_task)),
                OntoOp::Assert(Fact::live(g1, a, P_LABEL, lbl)),
                OntoOp::Assert(Fact::live(g1, a, p_dep, b)),
                OntoOp::Assert(Fact::live(g1, b, p_dep, c)),
                OntoOp::Assert(Fact::live(g1, a, p_ts, t1)),
                OntoOp::Assert(Fact::live(g1, b, p_ts, t2)),
                OntoOp::Assert(Fact::live(g1, c, p_ts, t3)),
                OntoOp::Assert(Fact::live(g1, a, p_val, v_pri)),
                OntoOp::Assert(Fact::live(g2, a, p_val, v_fb)),
                OntoOp::Assert(Fact::live(g2, b, p_val, v_fb)),
                OntoOp::SetGraphMeta { g: g1, stamp: b"sha:aaa".to_vec() },
            ],
            b"data",
        )
        .unwrap();

    // Acyclic check rejects cycle c -> a.
    assert!(matches!(
        onto.commit(&[OntoOp::Assert(Fact::live(g1, c, p_dep, a))], b"cyc"),
        Err(OntoError::ConstraintViolated(_))
    ));

    // 1. search (Exact / Prefix / Contains + class filter via superclass c_item!)
    let s1 = onto.search("alpha main", MatchMode::Exact, true, Some(c_item), 10).unwrap();
    assert_eq!(s1.rows.len(), 1);
    assert_eq!(s1.rows[0].id, a);
    let s2 = onto.search("task:", MatchMode::Prefix, true, Some(c_item), 2).unwrap();
    assert_eq!(s2.rows.len(), 2);
    assert_eq!(s2.completeness, Completeness::Partial(PartialReason::LimitReached));
    let s3 = onto.search("Beta", MatchMode::Contains, false, None, 10).unwrap();
    assert_eq!(s3.rows.len(), 1);
    assert_eq!(s3.rows[0].id, b);

    // 2. scan (inferred transitive + inverse!)
    let sc = onto
        .scan(&ScanQuery { s: Some(c), p: Some(p_rev), include_inferred: true, with_proof: true, ..ScanQuery::default() })
        .unwrap();
    let targets: Vec<u64> = sc.rows.iter().map(|r| r.o).collect();
    assert!(targets.contains(&a) && targets.contains(&b));

    // 3. reach (from Graph g1)
    let rc = onto.reach(ReachStart::Nodes(vec![a]), &[p_dep], Dir::Fwd, 4, None, false, true, 10).unwrap();
    assert_eq!(rc.rows.len(), 2);

    // 4. recent (newest-first + cursor pagination)
    let page1 = onto
        .recent(&RecentQuery { time_prop: p_ts, class_filter: Some(c_item), graph_filter: None, cursor: None, limit: 2 })
        .unwrap();
    assert_eq!(page1.rows.len(), 2);
    assert_eq!(page1.rows[0].1, c);
    assert_eq!(page1.rows[1].1, b);
    let page2 = onto
        .recent(&RecentQuery {
            time_prop: p_ts,
            class_filter: Some(c_item),
            graph_filter: None,
            cursor: Some((page1.rows[1].0, page1.rows[1].1)),
            limit: 2,
        })
        .unwrap();
    assert_eq!(page2.rows.len(), 1);
    assert_eq!(page2.rows[0].1, a);

    // 5. first_of (graph priority)
    let fo1 = onto.first_of(a, p_val, &[g1, g2], Some(ValKind::String), false).unwrap();
    assert_eq!(fo1.rows[0].0, g1);
    let fo2 = onto.first_of(b, p_val, &[g1, g2], Some(ValKind::String), false).unwrap();
    assert_eq!(fo2.rows[0].0, g2);

    // 6. changes
    let ch = onto.changes(0, 50).unwrap();
    assert!(ch.rows.iter().any(|e| e.commit_no == c_init.commit_no));

    // 7. explain
    let ex = onto.explain(c, p_rev, a, None).unwrap();
    assert_eq!(ex.rows.len(), 1);

    // Stale check
    assert_eq!(onto.check_stale(&[(g1, b"sha:aaa")]).unwrap(), StaleStatus::Current);
    assert_eq!(onto.check_stale(&[(g1, b"sha:bbb")]).unwrap(), StaleStatus::Stale(vec![g1]));

    // Lossless JSONL round-trip + N-Quads export
    let mut jsonl = String::new();
    export_jsonl(&mut onto, &mut jsonl).unwrap();
    let mut nq = String::new();
    export_nquads(&mut onto, &mut nq).unwrap();
    assert!(nq.contains("<urn:fmonto:task:AlphaBuild>"));

    let mut onto2 = OntoStore::create(StdEnv::new(d.join("Q2")), Config::default()).unwrap();
    import_jsonl(&mut onto2, &jsonl).unwrap();
    let ex2 = onto2.explain(c, p_rev, a, None).unwrap();
    assert_eq!(ex2.rows.len(), 1);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn o1_single_fact_commit_io_and_flush_under_8k() {
    for (tag, alignment) in [("aligned", Alignment::Aligned4K), ("unknown", Alignment::Unknown)] {
        let d = tmp_dir(&format!("commit_io_{tag}"));
        let env = StdEnv::new(d.join("IO")).with_volume_info(VolumeInfo {
            alignment,
            ..VolumeInfo::default()
        });
        let mut onto = OntoStore::create(env, Config::default()).unwrap();
        let g = onto.intern_term(TermVal::Entity("g:code".into()), 0, 0).unwrap();
        let p = onto.intern_term(TermVal::Entity("p:calls".into()), 0, 0).unwrap();
        let mut nodes = Vec::new();
        for i in 0..40 {
            nodes.push((TermVal::Entity(format!("fn:mod.rs#f{i}")), g, i as i64));
        }
        let ids = onto.intern_batch(&nodes).unwrap();
        // Prime `gs` entry for `ids[0]` so steady-state single-fact commit touches spo+pos+commit only.
        onto.commit(&[OntoOp::Assert(Fact::live(g, ids[0], p, ids[1]))], b"w").unwrap();

        let mut max_bytes = 0u64;
        let mut max_flushes = 0u64;
        for &dst in &ids[2..32] {
            let before = onto.store().stats();
            onto.commit(
                &[OntoOp::Assert(Fact {
                    key: FactKey { g, s: ids[0], p, o: dst, detail: 12, closed: 0 },
                    origin: Origin::Extracted,
                    rule: None,
                })],
                b"r",
            )
            .unwrap();
            let after = onto.store().stats();
            max_bytes = max_bytes.max(after.bytes_written - before.bytes_written);
            max_flushes = max_flushes.max(after.flush_count - before.flush_count);
        }
        println!("O1 single-fact commit ({tag}): max_bytes={max_bytes}, max_flushes={max_flushes}");
        assert!(max_bytes <= 8192, "{tag}: {max_bytes} B > 8 KiB");
        assert_eq!(max_flushes, 1, "{tag}: flushes {max_flushes} != 1");
        let _ = fs::remove_dir_all(&d);
    }
}

#[test]
fn o1_report_mode_allows_commit_with_warnings_and_graph_scope() {
    let d = tmp_dir("report_mode");
    let mut onto = OntoStore::create(StdEnv::new(d.join("RM")), Config::default()).unwrap();
    let g1 = onto.intern_term(TermVal::Entity("g:1".into()), 0, 0).unwrap();
    let g2 = onto.intern_term(TermVal::Entity("g:2".into()), 0, 0).unwrap();
    let c_fn = onto.intern_term(TermVal::Entity("c:Fn".into()), 0, 0).unwrap();
    let p_calls = onto.intern_term(TermVal::Entity("p:calls".into()), 0, 0).unwrap();
    let p_tag = onto.intern_term(TermVal::Entity("p:tag".into()), 0, 0).unwrap();
    let c_rng = onto.intern_term(TermVal::Entity("con:range".into()), 0, 0).unwrap();
    let c_min = onto.intern_term(TermVal::Entity("con:min_g".into()), 0, 0).unwrap();
    let c_max = onto.intern_term(TermVal::Entity("con:max_g".into()), 0, 0).unwrap();
    let c_uk = onto.intern_term(TermVal::Entity("con:uk".into()), 0, 0).unwrap();
    let one = onto.intern_term(TermVal::Int(1), 0, 0).unwrap();

    onto.commit(
        &[
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_fn, P_TYPE, C_CLASS)),
            // Report-mode range constraint (simulates 23% cross-file refs in code graphs!)
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_rng, P_TYPE, C_CONSTRAINT)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_rng, P_ON_PROP, p_calls)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_rng, P_RANGE, c_fn)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_rng, P_MODE, V_REPORT)),
            // Graph-scoped minCount=1, maxCount=1, uniqueKey on p_tag for c_fn.
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_min, P_TYPE, C_CONSTRAINT)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_min, P_ON_CLASS, c_fn)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_min, P_ON_PROP, p_tag)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_min, P_MIN_COUNT, one)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_min, P_SCOPE, V_GRAPH)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_max, P_TYPE, C_CONSTRAINT)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_max, P_ON_CLASS, c_fn)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_max, P_ON_PROP, p_tag)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_max, P_MAX_COUNT, one)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_max, P_SCOPE, V_GRAPH)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_uk, P_TYPE, C_CONSTRAINT)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_uk, P_ON_CLASS, c_fn)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_uk, P_ON_PROP, p_tag)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_uk, P_UNIQUE_KEY, p_tag)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_uk, P_SCOPE, V_GRAPH)),
            OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_tag, P_DATATYPE, DT_INT64)),
        ],
        b"sc",
    )
    .unwrap();

    let f1 = onto.intern_term(TermVal::Entity("fn:1".into()), g1, 0).unwrap();
    let f2 = onto.intern_term(TermVal::Entity("fn:2".into()), g2, 0).unwrap();
    let ext = onto.intern_term(TermVal::Entity("fn:external".into()), 0, 0).unwrap();
    let t10 = onto.intern_term(TermVal::Int(10), 0, 0).unwrap();

    // f1 calls untyped `ext` -> Report warning, commit SUCCEEDS!
    // Same tag `t10` in DIFFERENT graphs g1 and g2 -> Graph-scoped uniqueKey PASSES!
    let rep = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(g1, f1, P_TYPE, c_fn)),
                OntoOp::Assert(Fact::live(g1, f1, p_tag, t10)),
                OntoOp::Assert(Fact::live(g1, f1, p_calls, ext)),
                OntoOp::Assert(Fact::live(g2, f2, P_TYPE, c_fn)),
                OntoOp::Assert(Fact::live(g2, f2, p_tag, t10)),
            ],
            b"ok",
        )
        .unwrap();
    assert_eq!(rep.warnings.len(), 1);
    assert_eq!(rep.warnings[0].kind, ViolationKind::Range);
    let _ = fs::remove_dir_all(&d);
}
