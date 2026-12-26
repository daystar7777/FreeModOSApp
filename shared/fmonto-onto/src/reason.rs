//! Query-time lazy inference and single-witness proofs (`DESIGN.ko.md` §5.2).
//! Uses `&mut dyn FactView` + single `BTreeSet<u64>` to eliminate generic & BTree code bloat.

use alloc::boxed::Box;
use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use crate::schema::{CompiledSchema, Dir, PropSource, RuleStep};
use crate::{Fact, GraphId, OntoError, SmallMap, TermId, ValKind, P_TYPE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    Stored(Fact),
    PropRule { chain: Vec<RuleStep>, base: Box<Proof> },
    Transitive { prop: TermId, dir: Dir, steps: Vec<Proof> },
    ClassRule { chain: Vec<RuleStep>, base: Box<Proof> },
    DomainInfer { prop: TermId, fact: Box<Proof> },
    RangeInfer { prop: TermId, fact: Box<Proof> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferredFact {
    pub s: TermId, pub p: TermId, pub o: TermId,
    pub graph: Option<GraphId>, pub detail: i64, pub stored: Option<Fact>, pub proof: Option<Proof>,
}

pub trait FactView {
    fn schema(&self) -> &CompiledSchema;
    fn term_kind(&mut self, id: TermId) -> Result<Option<ValKind>, OntoError>;
    fn stored_live(&mut self, s: Option<TermId>, p: Option<TermId>, o: Option<TermId>, graphs: Option<&[GraphId]>) -> Result<Vec<Fact>, OntoError>;
}

pub fn infer_prop(
    view: &mut dyn FactView, s_opt: Option<TermId>, p: TermId, o_opt: Option<TermId>,
    graphs: Option<&[GraphId]>, include_inferred: bool, with_proof: bool,
) -> Result<Vec<InferredFact>, OntoError> {
    if !include_inferred {
        return Ok(view.stored_live(s_opt, Some(p), o_opt, graphs)?.into_iter().map(|f| InferredFact {
            s: f.key.s, p: f.key.p, o: f.key.o, graph: Some(f.key.g), detail: f.key.detail,
            proof: with_proof.then_some(Proof::Stored(f)), stored: Some(f),
        }).collect());
    }
    if p == P_TYPE { return infer_type_facts(view, s_opt, o_opt, graphs, with_proof); }

    let sources = view.schema().sources_for(p, Dir::Fwd);
    let trans_bases = view.schema().prop_transitive.get(&p).cloned().unwrap_or_default();
    let mut found: Vec<InferredFact> = Vec::new();
    let mut seen_single: BTreeSet<TermId> = BTreeSet::new();
    let use_single_s = s_opt.is_some();
    let use_single_o = !use_single_s && o_opt.is_some();

    let push_hit = |found: &mut Vec<InferredFact>, seen_single: &mut BTreeSet<TermId>, inf: InferredFact| {
        if use_single_s {
            if seen_single.insert(inf.o) { found.push(inf); }
        } else if use_single_o {
            if seen_single.insert(inf.s) { found.push(inf); }
        } else {
            found.push(inf);
        }
    };

    for ps in &sources {
        for (s, o, fact, proof) in step_hits(view, ps, s_opt, o_opt, graphs, with_proof)? {
            push_hit(&mut found, &mut seen_single, InferredFact {
                s, p, o, graph: Some(fact.key.g), detail: fact.key.detail,
                stored: ps.chain.is_empty().then_some(fact), proof,
            });
        }
    }

    if s_opt.is_some() && o_opt.is_some() && !found.is_empty() { return Ok(found); }

    for tb in &trans_bases {
        let step_sources = view.schema().sources_for(tb.prop, tb.dir);
        let mk_tr = |s: TermId, o: TermId, steps: Vec<Proof>| InferredFact {
            s, p, o, graph: None, detail: 0, stored: None,
            proof: with_proof.then(|| wrap_transitive_proof(tb, steps)),
        };
        match (s_opt, o_opt) {
            (Some(start), target_opt) => {
                for (dst, steps) in bfs_transitive(view, start, Dir::Fwd, &step_sources, target_opt, graphs, with_proof)? {
                    if target_opt.is_none_or(|t| t == dst) { push_hit(&mut found, &mut seen_single, mk_tr(start, dst, steps)); }
                }
            }
            (None, Some(end)) => {
                for (src, mut steps) in bfs_transitive(view, end, Dir::Rev, &step_sources, None, graphs, with_proof)? {
                    steps.reverse();
                    push_hit(&mut found, &mut seen_single, mk_tr(src, end, steps));
                }
            }
            (None, None) => {
                let mut starts = BTreeSet::new();
                for ss in &step_sources {
                    for f in view.stored_live(None, Some(ss.prop), None, graphs)? {
                        starts.insert(if ss.dir == Dir::Fwd { f.key.s } else { f.key.o });
                    }
                }
                for start in starts {
                    for (dst, steps) in bfs_transitive(view, start, Dir::Fwd, &step_sources, None, graphs, with_proof)? {
                        push_hit(&mut found, &mut seen_single, mk_tr(start, dst, steps));
                    }
                }
            }
        }
    }

    if !use_single_s && !use_single_o {
        // Stable deduplication preferring earlier (shorter/direct) hits.
        let mut idx: Vec<(TermId, TermId, usize)> = found.iter().enumerate().map(|(i, f)| (f.s, f.o, i)).collect();
        crate::compact_sort(&mut idx);
        idx.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        let mut keep = vec![false; found.len()];
        for (_, _, i) in idx { keep[i] = true; }
        let mut ki = 0;
        found.retain(|_| { let k = keep[ki]; ki += 1; k });
    }
    Ok(found)
}

pub fn infer_classes(
    view: &mut dyn FactView, node: TermId, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Vec<(TermId, Option<Proof>)>, OntoError> {
    let mut seen = BTreeSet::new();
    let mut classes: Vec<(TermId, Option<Proof>)> = Vec::new();
    let mut seeds: Vec<(TermId, Option<Proof>)> = view.stored_live(Some(node), Some(P_TYPE), None, graphs)?
        .into_iter().map(|f| (f.key.o, with_proof.then_some(Proof::Stored(f)))).collect();

    if view.schema().infer_domain_range {
        let doms = view.schema().domains.0.clone();
        let rngs = view.schema().ranges.0.clone();
        for (is_dom, list) in [(true, doms), (false, rngs)] {
            for (prop, dcs) in list {
                let sources = view.schema().sources_for(prop, Dir::Fwd);
                let (s_o, o_o) = if is_dom { (Some(node), None) } else { (None, Some(node)) };
                if let Some(proof) = first_incident_proof(view, &sources, s_o, o_o, graphs, with_proof)? {
                    for c in dcs {
                        let p = proof.as_ref().map(|b| if is_dom {
                            Proof::DomainInfer { prop, fact: Box::new(b.clone()) }
                        } else {
                            Proof::RangeInfer { prop, fact: Box::new(b.clone()) }
                        });
                        seeds.push((c, p));
                    }
                }
            }
        }
    }

    let supers_map = view.schema().super_classes.clone();
    for (c, base_proof) in seeds {
        if seen.insert(c) { classes.push((c, base_proof.clone())); }
        if let Some(supers) = supers_map.get(&c) {
            for (sup, chain) in supers {
                if seen.insert(*sup) {
                    let pr = base_proof.as_ref().map(|b| Proof::ClassRule { chain: chain.clone(), base: Box::new(b.clone()) });
                    classes.push((*sup, pr));
                }
            }
        }
    }
    Ok(classes)
}

pub fn infer_instances(
    view: &mut dyn FactView, class: TermId, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Vec<(TermId, Option<Proof>)>, OntoError> {
    let mut seen = BTreeSet::new();
    let mut insts: Vec<(TermId, Option<Proof>)> = Vec::new();
    let mut target_classes: Vec<(TermId, Vec<RuleStep>)> = vec![(class, Vec::new())];
    if let Some(subs) = view.schema().sub_classes.get(&class) {
        for (sub, rev_chain) in subs {
            target_classes.push((*sub, rev_chain.iter().copied().rev().collect()));
        }
    }
    for (tc, chain) in &target_classes {
        for f in view.stored_live(None, Some(P_TYPE), Some(*tc), graphs)? {
            if seen.insert(f.key.s) {
                let pr = with_proof.then(|| {
                    let b = Proof::Stored(f);
                    if chain.is_empty() { b } else { Proof::ClassRule { chain: chain.clone(), base: Box::new(b) } }
                });
                insts.push((f.key.s, pr));
            }
        }
    }
    if view.schema().infer_domain_range {
        let mut tc_map: SmallMap<TermId, Vec<RuleStep>> = SmallMap::default();
        for (tc, ch) in target_classes { tc_map.insert(tc, ch); }
        let doms = view.schema().domains.0.clone();
        let rngs = view.schema().ranges.0.clone();
        for (is_dom, list) in [(true, doms), (false, rngs)] {
            for (prop, dcs) in list {
                for dc in dcs {
                    if let Some(chain) = tc_map.get(&dc) {
                        for ps in &view.schema().sources_for(prop, Dir::Fwd) {
                            for (s, o, _, proof) in step_hits(view, ps, None, None, graphs, with_proof)? {
                                let node = if is_dom { s } else { o };
                                if seen.insert(node) {
                                    let pr = proof.map(|b| {
                                        let dr = if is_dom { Proof::DomainInfer { prop, fact: Box::new(b) } }
                                                 else { Proof::RangeInfer { prop, fact: Box::new(b) } };
                                        if chain.is_empty() { dr } else { Proof::ClassRule { chain: chain.clone(), base: Box::new(dr) } }
                                    });
                                    insts.push((node, pr));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(insts)
}

fn infer_type_facts(
    view: &mut dyn FactView, s_opt: Option<TermId>, o_opt: Option<TermId>, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Vec<InferredFact>, OntoError> {
    let mk = |s: TermId, c: TermId, proof: Option<Proof>| {
        let stored = match &proof { Some(Proof::Stored(f)) => Some(*f), _ => None };
        InferredFact { s, p: P_TYPE, o: c, graph: stored.map(|f| f.key.g), detail: 0, stored, proof }
    };
    let mut out = Vec::new();
    match (s_opt, o_opt) {
        (Some(s), Some(c)) => {
            for (cls, pr) in infer_classes(view, s, graphs, with_proof)? {
                if cls == c { out.push(mk(s, c, pr)); break; }
            }
        }
        (Some(s), None) => {
            for (c, pr) in infer_classes(view, s, graphs, with_proof)? { out.push(mk(s, c, pr)); }
        }
        (None, Some(c)) => {
            for (s, pr) in infer_instances(view, c, graphs, with_proof)? { out.push(mk(s, c, pr)); }
        }
        (None, None) => {
            let mut nodes: BTreeSet<TermId> = view.stored_live(None, Some(P_TYPE), None, graphs)?.into_iter().map(|f| f.key.s).collect();
            if view.schema().infer_domain_range {
                let props: Vec<TermId> = view.schema().domains.keys().chain(view.schema().ranges.keys()).copied().collect();
                for prop in props {
                    for ps in view.schema().sources_for(prop, Dir::Fwd) {
                        for f in view.stored_live(None, Some(ps.prop), None, graphs)? { nodes.extend([f.key.s, f.key.o]); }
                    }
                }
            }
            for n in nodes {
                for (c, pr) in infer_classes(view, n, graphs, with_proof)? { out.push(mk(n, c, pr)); }
            }
        }
    }
    Ok(out)
}

fn step_hits(
    view: &mut dyn FactView, ps: &PropSource, s_opt: Option<TermId>, o_opt: Option<TermId>, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Vec<(TermId, TermId, Fact, Option<Proof>)>, OntoError> {
    let (qs, qo) = if ps.dir == Dir::Fwd { (s_opt, o_opt) } else { (o_opt, s_opt) };
    let facts = view.stored_live(qs, Some(ps.prop), qo, graphs)?;
    Ok(facts.into_iter().map(|f| {
        let (s, o) = if ps.dir == Dir::Fwd { (f.key.s, f.key.o) } else { (f.key.o, f.key.s) };
        let proof = with_proof.then(|| {
            let b = Proof::Stored(f);
            if ps.chain.is_empty() { b } else { Proof::PropRule { chain: ps.chain.clone(), base: Box::new(b) } }
        });
        (s, o, f, proof)
    }).collect())
}

fn first_incident_proof(
    view: &mut dyn FactView, sources: &[PropSource], s_opt: Option<TermId>, o_opt: Option<TermId>, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Option<Option<Proof>>, OntoError> {
    for ps in sources {
        if let Some((_, _, _, proof)) = step_hits(view, ps, s_opt, o_opt, graphs, with_proof)?.into_iter().next() {
            return Ok(Some(proof));
        }
    }
    Ok(None)
}

fn bfs_transitive(
    view: &mut dyn FactView, start: TermId, walk_dir: Dir, step_sources: &[PropSource],
    stop_at: Option<TermId>, graphs: Option<&[GraphId]>, with_proof: bool,
) -> Result<Vec<(TermId, Vec<Proof>)>, OntoError> {
    let (mut visited, mut parent, mut queue) = (BTreeSet::new(), SmallMap::default(), VecDeque::from([start]));
    while let Some(u) = queue.pop_front() {
        for ps in step_sources {
            let (qs, qo) = if walk_dir == Dir::Fwd { (Some(u), None) } else { (None, Some(u)) };
            for (s, o, _, proof) in step_hits(view, ps, qs, qo, graphs, with_proof)? {
                let nxt = if walk_dir == Dir::Fwd { o } else { s };
                if visited.insert(nxt) {
                    if with_proof { parent.insert(nxt, (u, proof)); }
                    if stop_at == Some(nxt) { return Ok(vec![(nxt, reconstruct_steps(start, nxt, &parent, with_proof))]); }
                    if nxt != start { queue.push_back(nxt); }
                }
            }
        }
    }
    Ok(visited.into_iter().map(|dst| (dst, reconstruct_steps(start, dst, &parent, with_proof))).collect())
}

fn reconstruct_steps(start: TermId, dst: TermId, parent: &SmallMap<TermId, (TermId, Option<Proof>)>, with_proof: bool) -> Vec<Proof> {
    if !with_proof { return Vec::new(); }
    let (mut steps, mut cur) = (Vec::new(), dst);
    while let Some((prev, proof)) = parent.get(&cur) {
        if let Some(p) = proof { steps.push(p.clone()); }
        if *prev == start { break; }
        cur = *prev;
    }
    steps.reverse();
    steps
}

fn wrap_transitive_proof(tb: &PropSource, steps: Vec<Proof>) -> Proof {
    let tp = Proof::Transitive { prop: tb.prop, dir: tb.dir, steps };
    if tb.chain.is_empty() { tp } else { Proof::PropRule { chain: tb.chain.clone(), base: Box::new(tp) } }
}
