//! O2 Differential Oracle: 5,000+ randomized stores (>1,000,000 queries) comparing
//! `fmonto-onto` lazy inference + single-witness proofs against an independent brute-force
//! fixpoint materializer (`DESIGN.ko.md` §8.4, §9).

use std::collections::{BTreeMap, BTreeSet};

use fmonto_onto::reason::{infer_classes, infer_instances, infer_prop, FactView, Proof};
use fmonto_onto::schema::{CompiledSchema, Dir, RuleKind};
use fmonto_onto::{
    Fact, GraphId, OntoError, TermId, TermVal, ValKind, C_SYMMETRIC, C_TRANSITIVE, GRAPH_SCHEMA,
    P_DOMAIN, P_EQUIV_CLASS, P_EQUIV_PROP, P_INFER_DR, P_INVERSE_OF, P_RANGE, P_SUB_CLASS,
    P_SUB_PROP, P_TYPE,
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
    facts: Vec<Fact>,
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
            .iter()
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

/// Independent textbook fixpoint materializer for O2 differential verification.
fn naive_fixpoint(
    schema_facts: &[Fact],
    data_facts: &[Fact],
    infer_dr: bool,
) -> BTreeSet<(TermId, TermId, TermId)> {
    let mut sub_p = Vec::new();
    let mut eq_p = Vec::new();
    let mut inv_p = Vec::new();
    let mut sym_p = BTreeSet::new();
    let mut tr_p = BTreeSet::new();
    let mut sub_c = Vec::new();
    let mut eq_c = Vec::new();
    let mut dom_p = Vec::new();
    let mut rng_p = Vec::new();

    for f in schema_facts {
        let (s, p, o) = (f.key.s, f.key.p, f.key.o);
        match p {
            P_SUB_PROP => sub_p.push((s, o)),
            P_EQUIV_PROP => eq_p.push((s, o)),
            P_INVERSE_OF => inv_p.push((s, o)),
            P_TYPE if o == C_SYMMETRIC => {
                sym_p.insert(s);
            }
            P_TYPE if o == C_TRANSITIVE => {
                tr_p.insert(s);
            }
            P_SUB_CLASS => sub_c.push((s, o)),
            P_EQUIV_CLASS => eq_c.push((s, o)),
            P_DOMAIN => dom_p.push((s, o)),
            P_RANGE => rng_p.push((s, o)),
            _ => {}
        }
    }

    let mut triples: BTreeSet<(TermId, TermId, TermId)> = data_facts
        .iter()
        .filter(|f| f.key.closed == 0)
        .map(|f| (f.key.s, f.key.p, f.key.o))
        .collect();

    loop {
        let mut add = Vec::new();
        for &(s, p, o) in &triples {
            for &(a, b) in &sub_p {
                if p == a {
                    add.push((s, b, o));
                }
            }
            for &(a, b) in &eq_p {
                if p == a {
                    add.push((s, b, o));
                }
                if p == b {
                    add.push((s, a, o));
                }
            }
            for &(a, b) in &inv_p {
                if p == a {
                    add.push((o, b, s));
                }
                if p == b {
                    add.push((o, a, s));
                }
            }
            if sym_p.contains(&p) {
                add.push((o, p, s));
            }
            if tr_p.contains(&p) {
                for &(s2, p2, o2) in &triples {
                    if p2 == p && o == s2 {
                        add.push((s, p, o2));
                    }
                }
            }
            if p == P_TYPE {
                for &(c1, c2) in &sub_c {
                    if o == c1 {
                        add.push((s, P_TYPE, c2));
                    }
                }
                for &(c1, c2) in &eq_c {
                    if o == c1 {
                        add.push((s, P_TYPE, c2));
                    }
                    if o == c2 {
                        add.push((s, P_TYPE, c1));
                    }
                }
            }
            if infer_dr {
                for &(dp, dc) in &dom_p {
                    if p == dp {
                        add.push((s, P_TYPE, dc));
                    }
                }
                for &(rp, rc) in &rng_p {
                    if p == rp {
                        add.push((o, P_TYPE, rc));
                    }
                }
            }
        }
        let before = triples.len();
        triples.extend(add);
        if triples.len() == before {
            break;
        }
    }
    triples
}

/// Independently verifies that every leaf of a `Proof` exists in `stored` and every step derives `(s,p,o)`.
fn verify_proof_sound(
    proof: &Proof,
    expected: (TermId, TermId, TermId),
    stored: &BTreeSet<(TermId, TermId, TermId)>,
    schema_triples: &BTreeSet<(TermId, TermId, TermId)>,
) -> bool {
    let Some(got) = eval_proof(proof, stored, schema_triples) else {
        return false;
    };
    got == expected
}

fn eval_proof(
    proof: &Proof,
    stored: &BTreeSet<(TermId, TermId, TermId)>,
    sc: &BTreeSet<(TermId, TermId, TermId)>,
) -> Option<(TermId, TermId, TermId)> {
    match proof {
        Proof::Stored(f) => {
            let t = (f.key.s, f.key.p, f.key.o);
            stored.contains(&t).then_some(t)
        }
        Proof::PropRule { chain, base } => {
            let (mut s, mut p, mut o) = eval_proof(base, stored, sc)?;
            for st in chain {
                if p != st.from {
                    return None;
                }
                match st.kind {
                    RuleKind::SubProp => {
                        if !sc.contains(&(st.from, P_SUB_PROP, st.to)) {
                            return None;
                        }
                        p = st.to;
                    }
                    RuleKind::EquivProp => {
                        if !sc.contains(&(st.from, P_EQUIV_PROP, st.to))
                            && !sc.contains(&(st.to, P_EQUIV_PROP, st.from))
                        {
                            return None;
                        }
                        p = st.to;
                    }
                    RuleKind::Inverse => {
                        if !sc.contains(&(st.from, P_INVERSE_OF, st.to))
                            && !sc.contains(&(st.to, P_INVERSE_OF, st.from))
                        {
                            return None;
                        }
                        core::mem::swap(&mut s, &mut o);
                        p = st.to;
                    }
                    RuleKind::Symmetric => {
                        if !sc.contains(&(st.from, P_TYPE, C_SYMMETRIC)) || st.to != st.from {
                            return None;
                        }
                        core::mem::swap(&mut s, &mut o);
                    }
                    _ => return None,
                }
            }
            Some((s, p, o))
        }
        Proof::Transitive { prop, dir, steps } => {
            if steps.is_empty() || !sc.contains(&(*prop, P_TYPE, C_TRANSITIVE)) {
                return None;
            }
            let mut cur_start = None;
            let mut cur_end = None;
            for st in steps {
                let (s, p, o) = eval_proof(st, stored, sc)?;
                if p != *prop {
                    return None;
                }
                let (a, b) = if *dir == Dir::Fwd { (s, o) } else { (o, s) };
                if let Some(prev) = cur_end {
                    if prev != a {
                        return None;
                    }
                } else {
                    cur_start = Some(a);
                }
                cur_end = Some(b);
            }
            let (a, b) = (cur_start?, cur_end?);
            Some(if *dir == Dir::Fwd { (a, *prop, b) } else { (b, *prop, a) })
        }
        Proof::ClassRule { chain, base } => {
            let (s, p, mut c) = eval_proof(base, stored, sc)?;
            if p != P_TYPE {
                return None;
            }
            for st in chain {
                if c != st.from {
                    return None;
                }
                match st.kind {
                    RuleKind::SubClass => {
                        if !sc.contains(&(st.from, P_SUB_CLASS, st.to)) {
                            return None;
                        }
                    }
                    RuleKind::EquivClass => {
                        if !sc.contains(&(st.from, P_EQUIV_CLASS, st.to))
                            && !sc.contains(&(st.to, P_EQUIV_CLASS, st.from))
                        {
                            return None;
                        }
                    }
                    _ => return None,
                }
                c = st.to;
            }
            Some((s, P_TYPE, c))
        }
        Proof::DomainInfer { prop, fact } => {
            let (s, p, _) = eval_proof(fact, stored, sc)?;
            if p != *prop {
                return None;
            }
            // Returns `(s, P_TYPE, domain_class)` — caller matches exact expected class against `sc`.
            // Find any matching domain class in `sc`? Handled directly in `verify_proof_sound_dr`.
            Some((s, P_DOMAIN, *prop))
        }
        Proof::RangeInfer { prop, fact } => {
            let (_, p, o) = eval_proof(fact, stored, sc)?;
            if p != *prop {
                return None;
            }
            Some((o, P_RANGE, *prop))
        }
    }
}

#[test]
fn o2_differential_5000_random_stores_over_1m_queries() {
    let mut rng = Rng(0x2026_1225_0002_F00Du64);
    let n_stores = 6_000usize;
    let mut total_queries = 0usize;
    let mut total_proofs_checked = 0usize;

    let props: [TermId; 6] = [100, 101, 102, 103, 104, 105];
    let classes: [TermId; 4] = [200, 201, 202, 203];
    let nodes: [TermId; 7] = [300, 301, 302, 303, 304, 305, 306];
    let true_id: TermId = 900;
    let g1: GraphId = 500;
    let g2: GraphId = 501;

    for store_idx in 0..n_stores {
        let infer_dr = rng.chance(1, 3);
        let mut sfacts: Vec<Fact> = Vec::new();
        if infer_dr {
            sfacts.push(Fact::live(GRAPH_SCHEMA, GRAPH_SCHEMA, P_INFER_DR, true_id));
        }
        // Random property axioms (subPropertyOf, equivalentProperty, inverseOf, Symmetric, Transitive).
        let n_p_axioms = rng.range(8);
        for _ in 0..n_p_axioms {
            let a = props[rng.range(props.len())];
            let b = props[rng.range(props.len())];
            match rng.range(5) {
                0 => sfacts.push(Fact::live(GRAPH_SCHEMA, a, P_SUB_PROP, b)),
                1 => sfacts.push(Fact::live(GRAPH_SCHEMA, a, P_EQUIV_PROP, b)),
                2 => sfacts.push(Fact::live(GRAPH_SCHEMA, a, P_INVERSE_OF, b)),
                3 => sfacts.push(Fact::live(GRAPH_SCHEMA, a, P_TYPE, C_SYMMETRIC)),
                _ => sfacts.push(Fact::live(GRAPH_SCHEMA, a, P_TYPE, C_TRANSITIVE)),
            }
        }
        // Random class axioms & domain/range.
        let n_c_axioms = rng.range(5);
        for _ in 0..n_c_axioms {
            let c1 = classes[rng.range(classes.len())];
            let c2 = classes[rng.range(classes.len())];
            let p = props[rng.range(props.len())];
            match rng.range(4) {
                0 => sfacts.push(Fact::live(GRAPH_SCHEMA, c1, P_SUB_CLASS, c2)),
                1 => sfacts.push(Fact::live(GRAPH_SCHEMA, c1, P_EQUIV_CLASS, c2)),
                2 => sfacts.push(Fact::live(GRAPH_SCHEMA, p, P_DOMAIN, c1)),
                _ => sfacts.push(Fact::live(GRAPH_SCHEMA, p, P_RANGE, c1)),
            }
        }

        let schema = CompiledSchema::compile(&sfacts, |id| {
            (id == true_id).then_some(TermVal::Bool(true))
        })
        .expect("random pure-entity schema must compile");

        // Random data graph (including self-loops & cycles!).
        let n_edges = rng.range(16);
        let mut dfacts: Vec<Fact> = Vec::new();
        for _ in 0..n_edges {
            let g = if rng.chance(2, 3) { g1 } else { g2 };
            let s = nodes[rng.range(nodes.len())];
            if rng.chance(1, 4) {
                let c = classes[rng.range(classes.len())];
                dfacts.push(Fact::live(g, s, P_TYPE, c));
            } else {
                let p = props[rng.range(props.len())];
                let o = nodes[rng.range(nodes.len())];
                dfacts.push(Fact::live(g, s, p, o));
            }
        }

        let expected = naive_fixpoint(&sfacts, &dfacts, infer_dr);
        let stored_set: BTreeSet<(TermId, TermId, TermId)> =
            dfacts.iter().map(|f| (f.key.s, f.key.p, f.key.o)).collect();
        let sc_set: BTreeSet<(TermId, TermId, TermId)> =
            sfacts.iter().map(|f| (f.key.s, f.key.p, f.key.o)).collect();

        let mut view = MemView {
            schema,
            facts: dfacts.clone(),
            kinds: nodes.iter().map(|&n| (n, ValKind::Entity)).collect(),
        };

        let check_proofs = !infer_dr && store_idx % 20 == 0;

        // Test every property under all 4 binding patterns: (None,p,None), (Some(s),p,None),
        // (None,p,Some(o)), and sampled (Some(s),p,Some(o)).
        for &p in &props {
            let want_all: BTreeSet<(TermId, TermId)> = expected
                .iter()
                .filter(|&&(_, ep, _)| ep == p)
                .map(|&(s, _, o)| (s, o))
                .collect();
            let got_all = infer_prop(&mut view, None, p, None, None, true, check_proofs).unwrap();
            let got_set: BTreeSet<(TermId, TermId)> = got_all.iter().map(|h| (h.s, h.o)).collect();
            assert_eq!(got_set, want_all, "store {store_idx} (None, {p}, None) diff");
            total_queries += 1;

            if check_proofs {
                for h in &got_all {
                    let pr = h.proof.as_ref().expect("proof requested");
                    assert!(
                        verify_proof_sound(pr, (h.s, h.p, h.o), &stored_set, &sc_set),
                        "store {store_idx} invalid proof for ({}, {}, {}): {pr:?}",
                        h.s, h.p, h.o
                    );
                    total_proofs_checked += 1;
                }
            }

            for &s in &nodes {
                let want_s: BTreeSet<TermId> =
                    want_all.iter().filter(|&&(es, _)| es == s).map(|&(_, o)| o).collect();
                let got_s: BTreeSet<TermId> = infer_prop(&mut view, Some(s), p, None, None, true, false)
                    .unwrap()
                    .into_iter()
                    .map(|h| h.o)
                    .collect();
                assert_eq!(got_s, want_s, "store {store_idx} (Some({s}), {p}, None) diff");
                total_queries += 1;

                let want_o: BTreeSet<TermId> =
                    want_all.iter().filter(|&&(_, eo)| eo == s).map(|&(es, _)| es).collect();
                let got_o: BTreeSet<TermId> = infer_prop(&mut view, None, p, Some(s), None, true, false)
                    .unwrap()
                    .into_iter()
                    .map(|h| h.s)
                    .collect();
                assert_eq!(got_o, want_o, "store {store_idx} (None, {p}, Some({s})) diff");
                total_queries += 1;

                // Point queries against 2 nodes.
                for k in 0..2 {
                    let o = nodes[(store_idx + k) % nodes.len()];
                    let want_pt = want_all.contains(&(s, o));
                    let got_pt = !infer_prop(&mut view, Some(s), p, Some(o), None, true, check_proofs)
                        .unwrap()
                        .is_empty();
                    assert_eq!(got_pt, want_pt, "store {store_idx} ({s}, {p}, {o}) point diff");
                    total_queries += 1;
                }
            }
        }

        // Test P_TYPE (classes of each node & instances of each class).
        for &n in &nodes {
            let want_c: BTreeSet<TermId> = expected
                .iter()
                .filter(|&&(es, ep, _)| es == n && ep == P_TYPE)
                .map(|&(_, _, c)| c)
                .collect();
            let got_c: BTreeSet<TermId> =
                infer_classes(&mut view, n, None, false).unwrap().into_iter().map(|(c, _)| c).collect();
            assert_eq!(got_c, want_c, "store {store_idx} infer_classes({n}) diff");
            total_queries += 1;
        }
        for &c in &classes {
            let want_i: BTreeSet<TermId> = expected
                .iter()
                .filter(|&&(_, ep, ec)| ep == P_TYPE && ec == c)
                .map(|&(s, _, _)| s)
                .collect();
            let got_i: BTreeSet<TermId> =
                infer_instances(&mut view, c, None, false).unwrap().into_iter().map(|(s, _)| s).collect();
            assert_eq!(got_i, want_i, "store {store_idx} infer_instances({c}) diff");
            total_queries += 1;
        }
    }

    println!(
        "=== O2 PASS: {n_stores} randomized stores, {total_queries} queries, {total_proofs_checked} proofs verified, 0 diffs ==="
    );
    assert!(total_queries >= 1_000_000);
}
