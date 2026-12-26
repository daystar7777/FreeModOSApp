//! O3 Differential Oracle: 20,000+ randomized transactions comparing `validate_incremental`
//! against `validate_full` across all 7 constraint kinds, Reject/Report modes, Store/Graph scopes,
//! schema inference (`subClassOf`, `subPropertyOf`, `inverseOf`, `Symmetric`, `infer_domain_range`),
//! and graph replacements (`DESIGN.ko.md` §5.3, §8.4).

use std::collections::{BTreeMap, BTreeSet};

use fmonto_onto::reason::FactView;
use fmonto_onto::schema::{CheckMode, CompiledSchema};
use fmonto_onto::validate::{validate_full, validate_incremental, OverlayView, Violation};
use fmonto_onto::{
    Fact, FactKey, GraphId, OntoError, SmallMap, TermId, TermVal, ValKind, C_ACYCLIC,
    C_CONSTRAINT, C_FUNCTIONAL, C_SYMMETRIC, DT_ENTITY, DT_INT64, GRAPH_SCHEMA, P_DATATYPE,
    P_DOMAIN, P_INFER_DR, P_INVERSE_OF, P_MAX_COUNT, P_MIN_COUNT, P_MODE, P_ON_CLASS, P_ON_PROP,
    P_RANGE, P_SCOPE, P_SUB_CLASS, P_SUB_PROP, P_TYPE, P_UNIQUE_KEY, V_GRAPH, V_REJECT, V_REPORT,
    V_STORE,
};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
    fn chance(&mut self, num: usize, den: usize) -> bool {
        self.range(den) < num
    }
}

struct MemView {
    schema: CompiledSchema,
    facts: BTreeMap<FactKey, Fact>,
    kinds: BTreeMap<TermId, ValKind>,
}

impl FactView for MemView {
    fn schema(&self) -> &CompiledSchema {
        &self.schema
    }
    fn term_kind(&mut self, id: TermId) -> Result<Option<ValKind>, OntoError> {
        Ok(self.kinds.get(&id).copied())
    }
    fn stored_live(
        &mut self,
        s: Option<TermId>,
        p: Option<TermId>,
        o: Option<TermId>,
        graphs: Option<&[GraphId]>,
    ) -> Result<Vec<Fact>, OntoError> {
        Ok(self
            .facts
            .values()
            .copied()
            .filter(|f| {
                f.key.closed == 0
                    && s.is_none_or(|x| f.key.s == x)
                    && p.is_none_or(|x| f.key.p == x)
                    && o.is_none_or(|x| f.key.o == x)
                    && graphs.is_none_or(|gs| gs.contains(&f.key.g))
            })
            .collect())
    }
}

#[test]
fn o3_differential_20000_random_txns_zero_misses_zero_false_alarms() {
    let mut rng = Rng(0x2026_1225_0003_C0DEu64);
    let props: [TermId; 5] = [100, 101, 102, 103, 104]; // 104 reserved as literal int prop
    let classes: [TermId; 3] = [200, 201, 202];
    let entities: [TermId; 6] = [300, 301, 302, 303, 304, 305];
    let ints: [TermId; 3] = [400, 401, 402];
    let graphs: [GraphId; 2] = [500, 501];
    let true_id: TermId = 900;
    let one_id: TermId = 901;
    let two_id: TermId = 902;

    let mut kinds: BTreeMap<TermId, ValKind> = BTreeMap::new();
    for &e in &entities {
        kinds.insert(e, ValKind::Entity);
    }
    for &i in &ints {
        kinds.insert(i, ValKind::Int64);
    }

    let term_vals = |id: TermId| -> Option<TermVal> {
        match id {
            900 => Some(TermVal::Bool(true)),
            901 => Some(TermVal::Int(1)),
            902 => Some(TermVal::Int(2)),
            _ => None,
        }
    };

    let n_schemas = 200usize;
    let txns_per_schema = 100usize; // 20,000 total transactions!
    let mut total_txns = 0usize;
    let mut total_rejected = 0usize;
    let mut total_accepted = 0usize;

    for s_idx in 0..n_schemas {
        // Build a rich random schema combining inference rules + all 7 constraint kinds!
        let mut sf: Vec<Fact> = Vec::new();
        if rng.chance(1, 3) {
            sf.push(Fact::live(GRAPH_SCHEMA, GRAPH_SCHEMA, P_INFER_DR, true_id));
        }
        // Class hierarchy: 201 subClassOf 200, optionally 202 subClassOf 201
        sf.push(Fact::live(GRAPH_SCHEMA, classes[1], P_SUB_CLASS, classes[0]));
        if rng.chance(1, 2) {
            sf.push(Fact::live(GRAPH_SCHEMA, classes[2], P_SUB_CLASS, classes[1]));
        }
        // Property rules among entity props 100..103 (never touching literal prop 104 with reverse rules).
        if rng.chance(1, 2) {
            sf.push(Fact::live(GRAPH_SCHEMA, props[1], P_SUB_PROP, props[0]));
        }
        if rng.chance(1, 2) {
            sf.push(Fact::live(GRAPH_SCHEMA, props[2], P_INVERSE_OF, props[0]));
        }
        if rng.chance(1, 3) {
            sf.push(Fact::live(GRAPH_SCHEMA, props[3], P_TYPE, C_SYMMETRIC));
        }

        // Attach a varied subset of constraints (both Reject & Report, both Store & Graph scope).
        let mut cid = 700u64;
        let pick_mode = |r: &mut Rng| if r.chance(2, 3) { V_REJECT } else { V_REPORT };
        let pick_scope = |r: &mut Rng| if r.chance(1, 2) { V_STORE } else { V_GRAPH };

        // Datatype on prop 104 (Int64) & prop 100 (Entity)
        sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
        sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[4]));
        sf.push(Fact::live(GRAPH_SCHEMA, cid, P_DATATYPE, DT_INT64));
        sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
        cid += 1;

        if rng.chance(1, 2) {
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[0]));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_DATATYPE, DT_ENTITY));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        }
        // Domain & Range on props[0]
        if rng.chance(2, 3) {
            let c = classes[rng.range(classes.len())];
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[0]));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_DOMAIN, c));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        }
        if rng.chance(2, 3) {
            let c = classes[rng.range(classes.len())];
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[0]));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_RANGE, c));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        }
        // MinCount on (class, props[4])
        if rng.chance(2, 3) {
            let c = classes[rng.range(2)];
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_CLASS, c));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[4]));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MIN_COUNT, one_id));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_SCOPE, pick_scope(&mut rng)));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        }
        // MaxCount / Functional on props[0] or props[4]
        if rng.chance(2, 3) {
            let p = if rng.chance(1, 2) { props[0] } else { props[4] };
            let c = classes[rng.range(2)];
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_CLASS, c));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, p));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MAX_COUNT, if rng.chance(1, 2) { one_id } else { two_id }));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_SCOPE, pick_scope(&mut rng)));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        } else if rng.chance(1, 2) {
            sf.push(Fact::live(GRAPH_SCHEMA, props[4], P_TYPE, C_FUNCTIONAL));
        }
        // UniqueKey on (class, props[4]) or (class, props[0])
        if rng.chance(2, 3) {
            let p = if rng.chance(1, 2) { props[4] } else { props[0] };
            let c = classes[rng.range(2)];
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_CLASS, c));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, p));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_UNIQUE_KEY, p));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_SCOPE, pick_scope(&mut rng)));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            cid += 1;
        }
        // Acyclic on props[0] (if not symmetric)
        if rng.chance(2, 3) {
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_CONSTRAINT));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_ON_PROP, props[0]));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_TYPE, C_ACYCLIC));
            sf.push(Fact::live(GRAPH_SCHEMA, cid, P_MODE, pick_mode(&mut rng)));
            let _ = cid;
        }

        let schema = CompiledSchema::compile(&sf, term_vals).expect("schema compile");
        let mut view = MemView { schema: schema.clone(), facts: BTreeMap::new(), kinds: kinds.clone() };
        let empty_extra = SmallMap::default();

        for t_idx in 0..txns_per_schema {
            total_txns += 1;
            let full_before: BTreeSet<Violation> =
                validate_full(&mut view).unwrap().into_iter().collect();

            // Build a random delta: mix of inserts, deletes, or full ReplaceGraph!
            let mut raw_add: Vec<Fact> = Vec::new();
            let mut raw_rem: Vec<Fact> = Vec::new();

            if rng.chance(1, 8) {
                // ReplaceGraph on one graph.
                let g = graphs[rng.range(graphs.len())];
                for f in view.facts.values() {
                    if f.key.g == g {
                        raw_rem.push(*f);
                    }
                }
                let k = rng.range(5);
                for _ in 0..k {
                    raw_add.push(rand_fact(&mut rng, g, &entities, &ints, &props, &classes));
                }
            } else {
                let n_ops = 1 + rng.range(4);
                for _ in 0..n_ops {
                    if !view.facts.is_empty() && rng.chance(2, 5) {
                        let keys: Vec<Fact> = view.facts.values().copied().collect();
                        raw_rem.push(keys[rng.range(keys.len())]);
                    } else {
                        let g = graphs[rng.range(graphs.len())];
                        raw_add.push(rand_fact(&mut rng, g, &entities, &ints, &props, &classes));
                    }
                }
            }

            // Normalize net delta exactly as `OntoStore::commit` does.
            let add_set: BTreeMap<FactKey, Fact> = raw_add.into_iter().map(|f| (f.key, f)).collect();
            let rem_set: BTreeMap<FactKey, Fact> = raw_rem.into_iter().map(|f| (f.key, f)).collect();
            let net_added: Vec<Fact> = add_set
                .values()
                .copied()
                .filter(|f| !view.facts.contains_key(&f.key))
                .collect();
            let net_removed: Vec<Fact> = rem_set
                .values()
                .copied()
                .filter(|f| view.facts.contains_key(&f.key) && !add_set.contains_key(&f.key))
                .collect();

            let inc_v: BTreeSet<Violation> = validate_incremental(
                &mut view,
                schema.clone(),
                &net_added,
                &net_removed,
                &empty_extra,
                false,
            )
            .unwrap()
            .into_iter()
            .collect();

            let mut rem_keys: Vec<FactKey> = net_removed.iter().map(|f| f.key).collect();
            rem_keys.sort_unstable();
            rem_keys.dedup();
            let full_after: BTreeSet<Violation> = {
                let mut ov = OverlayView {
                    base: &mut view,
                    schema_after: schema.clone(),
                    added: &net_added,
                    removed_sorted: &rem_keys,
                    extra_kinds: &empty_extra,
                };
                validate_full(&mut ov).unwrap().into_iter().collect()
            };

            // INVARIANT 1 (ZERO FALSE ALARMS): every incremental violation MUST exist in `full_after`.
            for v in &inc_v {
                assert!(
                    full_after.contains(v),
                    "FALSE ALARM at schema={s_idx} txn={t_idx}: {v:?}\ninc={inc_v:?}\nfull_after={full_after:?}"
                );
            }

            // INVARIANT 2 (ZERO MISSES): every NEW violation (`full_after \ full_before`) MUST be in `inc_v`.
            // Note for Acyclic: a newly added edge closing a cycle triggers on the added edge itself;
            // `full_after` flags EVERY edge on the cycle, so at least one Acyclic violation for the same
            // `(constraint, prop)` must appear in `inc_v`.
            for v in full_after.difference(&full_before) {
                let found = inc_v.contains(v)
                    || (v.kind == fmonto_onto::ViolationKind::Acyclic
                        && inc_v.iter().any(|iv| {
                            iv.kind == v.kind && iv.constraint == v.constraint && iv.prop == v.prop
                        }));
                assert!(
                    found,
                    "MISSED VIOLATION at schema={s_idx} txn={t_idx}: {v:?}\ninc={inc_v:?}\nfull_before={full_before:?}\nfull_after={full_after:?}\nadded={net_added:?}\nremoved={net_removed:?}"
                );
            }

            // INVARIANT 3: Reject decision parity! (Since we never accept a Reject-violated txn,
            // `full_before` NEVER contains a Reject violation, so `has_reject(inc_v) == has_reject(full_after)`.)
            let inc_reject = inc_v.iter().any(|v| v.mode == CheckMode::Reject);
            let full_reject = full_after.iter().any(|v| v.mode == CheckMode::Reject);
            assert_eq!(
                inc_reject, full_reject,
                "REJECT DECISION MISMATCH at schema={s_idx} txn={t_idx}: inc={inc_v:?} full={full_after:?}"
            );

            if !inc_reject {
                total_accepted += 1;
                for f in &net_removed {
                    view.facts.remove(&f.key);
                }
                for f in &net_added {
                    view.facts.insert(f.key, *f);
                }
            } else {
                total_rejected += 1;
            }
        }
    }

    println!(
        "=== O3 PASS: {total_txns} randomized transactions ({total_accepted} accepted, {total_rejected} rejected), 0 misses, 0 false alarms ==="
    );
    assert!(total_txns >= 20_000);
}

fn rand_fact(
    rng: &mut Rng,
    g: GraphId,
    entities: &[TermId],
    ints: &[TermId],
    props: &[TermId],
    classes: &[TermId],
) -> Fact {
    let s = entities[rng.range(entities.len())];
    if rng.chance(1, 3) {
        let c = classes[rng.range(classes.len())];
        Fact::live(g, s, P_TYPE, c)
    } else {
        let p = props[rng.range(props.len())];
        let o = if p == props[4] && rng.chance(4, 5) {
            ints[rng.range(ints.len())]
        } else if rng.chance(1, 6) {
            ints[rng.range(ints.len())]
        } else {
            entities[rng.range(entities.len())]
        };
        Fact::live(g, s, p, o)
    }
}
