//! Schema parsing, built-in vocabulary protection, closure compilation, and constraint rules
//! (`DESIGN.ko.md` §5.1–§5.3). Uses `SmallMap` + `BTreeSet<u64>` to avoid BTree bloat.

use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use crate::{
    Fact, SmallMap, TermId, TermVal, ValKind, C_ACYCLIC, C_CLASS, C_CONSTRAINT, C_FUNCTIONAL,
    C_PROPERTY, C_SYMMETRIC, C_TRANSITIVE, GRAPH_SCHEMA, P_DATATYPE, P_DOMAIN, P_EQUIV_CLASS,
    P_EQUIV_PROP, P_INFER_DR, P_INVERSE_OF, P_LABEL, P_MAX_COUNT, P_MIN_COUNT, P_MODE, P_ON_CLASS,
    P_ON_PROP, P_RANGE, P_SCOPE, P_SUB_CLASS, P_SUB_PROP, P_TYPE, P_UNIQUE_KEY, RESERVED_MAX_ID,
    V_GRAPH, V_REJECT, V_REPORT, V_STORE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dir { Fwd, Rev }
impl Dir {
    #[inline]
    pub const fn flip(self) -> Self { match self { Self::Fwd => Self::Rev, Self::Rev => Self::Fwd } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleKind { SubProp, EquivProp, Inverse, Symmetric, Transitive, SubClass, EquivClass, DomainInfer, RangeInfer }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleStep { pub kind: RuleKind, pub from: TermId, pub to: TermId }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropSource { pub prop: TermId, pub dir: Dir, pub chain: Vec<RuleStep> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CheckMode { Reject, Report }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CountScope { Store, Graph }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConstraintKind {
    Datatype { prop: TermId, kind: ValKind },
    Domain { prop: TermId, class: TermId },
    Range { prop: TermId, class: TermId },
    MinCount { class: Option<TermId>, prop: TermId, min: u64, scope: CountScope },
    MaxCount { class: Option<TermId>, prop: TermId, max: u64, scope: CountScope },
    UniqueKey { class: Option<TermId>, prop: TermId, scope: CountScope },
    Acyclic { prop: TermId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledConstraint { pub id: TermId, pub kind: ConstraintKind, pub mode: CheckMode }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaError {
    SchemaOutsideSchemaGraph { prop: TermId, graph: u64 },
    ReservedVocabularyRedefined { term: TermId },
    CardinalityOnTransitiveProperty { prop: TermId },
    LiteralDatatypeWithReverseRule { prop: TermId },
    InvalidConstraintValue { constraint: TermId },
}

#[inline]
pub const fn is_schema_predicate(p: TermId) -> bool {
    matches!(
        p, P_SUB_CLASS | P_EQUIV_CLASS | P_SUB_PROP | P_EQUIV_PROP | P_INVERSE_OF | P_DOMAIN
            | P_RANGE | P_DATATYPE | P_MIN_COUNT | P_MAX_COUNT | P_UNIQUE_KEY | P_INFER_DR
            | P_ON_CLASS | P_ON_PROP | P_MODE | P_SCOPE
    )
}

#[inline]
pub const fn is_schema_meta_class(c: TermId) -> bool {
    matches!(c, C_CLASS | C_PROPERTY | C_SYMMETRIC | C_TRANSITIVE | C_FUNCTIONAL | C_ACYCLIC | C_CONSTRAINT)
}

#[inline]
pub const fn is_schema_fact(p: TermId, o: TermId) -> bool {
    is_schema_predicate(p) || (p == P_TYPE && is_schema_meta_class(o))
}

#[derive(Clone, Debug, Default)]
pub struct CompiledSchema {
    pub prop_sources: SmallMap<TermId, Vec<PropSource>>,
    pub prop_transitive: SmallMap<TermId, Vec<PropSource>>,
    pub prop_targets: SmallMap<TermId, Vec<(TermId, Dir)>>,
    pub transitive_props: BTreeSet<TermId>,
    pub reverse_involved: BTreeSet<TermId>,
    pub super_classes: SmallMap<TermId, Vec<(TermId, Vec<RuleStep>)>>,
    pub sub_classes: SmallMap<TermId, Vec<(TermId, Vec<RuleStep>)>>,
    pub domains: SmallMap<TermId, Vec<TermId>>,
    pub ranges: SmallMap<TermId, Vec<TermId>>,
    pub infer_domain_range: bool,
    pub constraints: Vec<CompiledConstraint>,
}

impl CompiledSchema {
    pub fn compile<F>(schema_facts: &[Fact], mut term_val: F) -> Result<Self, SchemaError>
    where
        F: FnMut(TermId) -> Option<TermVal>,
    {
        let mut out = Self::default();
        let mut prop_rev: SmallMap<(TermId, Dir), Vec<((TermId, Dir), RuleStep)>> = SmallMap::default();
        let mut all_props: BTreeSet<TermId> = BTreeSet::new();
        let mut class_up: SmallMap<TermId, Vec<(TermId, RuleStep)>> = SmallMap::default();
        let mut class_dn: SmallMap<TermId, Vec<(TermId, RuleStep)>> = SmallMap::default();
        let mut all_classes: BTreeSet<TermId> = BTreeSet::new();
        let mut direct_modes: SmallMap<TermId, CheckMode> = SmallMap::default();
        let mut constraint_ids: BTreeSet<TermId> = BTreeSet::new();
        let mut by_subj: SmallMap<TermId, Vec<(TermId, TermId)>> = SmallMap::default();
        let mut literal_dt_props: BTreeSet<TermId> = BTreeSet::new();

        let add_prop_pair = |rev: &mut SmallMap<(TermId, Dir), Vec<((TermId, Dir), RuleStep)>>,
                             src: TermId, dst: TermId, kind: RuleKind, flip: bool| {
            let st = RuleStep { kind, from: src, to: dst };
            let (d_fwd, d_rev) = if flip { (Dir::Rev, Dir::Fwd) } else { (Dir::Fwd, Dir::Rev) };
            rev.get_or_insert_with((dst, Dir::Fwd), Vec::new).push(((src, d_fwd), st));
            rev.get_or_insert_with((dst, Dir::Rev), Vec::new).push(((src, d_rev), st));
        };

        for f in schema_facts {
            if f.key.closed != 0 { continue; }
            let (s, p, o) = (f.key.s, f.key.p, f.key.o);
            if f.key.g != GRAPH_SCHEMA {
                if is_schema_fact(p, o) {
                    return Err(SchemaError::SchemaOutsideSchemaGraph { prop: p, graph: f.key.g });
                }
                continue;
            }
            if s <= RESERVED_MAX_ID && !(s == GRAPH_SCHEMA && p == P_INFER_DR) && p != P_LABEL {
                return Err(SchemaError::ReservedVocabularyRedefined { term: s });
            }
            if o <= RESERVED_MAX_ID && matches!(
                p, P_SUB_CLASS | P_EQUIV_CLASS | P_SUB_PROP | P_EQUIV_PROP | P_INVERSE_OF
                    | P_DOMAIN | P_RANGE | P_ON_CLASS | P_ON_PROP
            ) {
                return Err(SchemaError::ReservedVocabularyRedefined { term: o });
            }
            by_subj.get_or_insert_with(s, Vec::new).push((p, o));
            match p {
                P_INFER_DR if s == GRAPH_SCHEMA => {
                    if let Some(TermVal::Bool(b)) = term_val(o) { out.infer_domain_range = b; }
                }
                P_TYPE if o == C_SYMMETRIC => {
                    all_props.insert(s);
                    add_prop_pair(&mut prop_rev, s, s, RuleKind::Symmetric, true);
                }
                P_TYPE if o == C_TRANSITIVE => { all_props.insert(s); out.transitive_props.insert(s); }
                P_TYPE if o == C_CONSTRAINT => { constraint_ids.insert(s); }
                P_SUB_PROP => { all_props.extend([s, o]); add_prop_pair(&mut prop_rev, s, o, RuleKind::SubProp, false); }
                P_EQUIV_PROP => {
                    all_props.extend([s, o]);
                    add_prop_pair(&mut prop_rev, s, o, RuleKind::EquivProp, false);
                    add_prop_pair(&mut prop_rev, o, s, RuleKind::EquivProp, false);
                }
                P_INVERSE_OF => {
                    all_props.extend([s, o]);
                    add_prop_pair(&mut prop_rev, s, o, RuleKind::Inverse, true);
                    add_prop_pair(&mut prop_rev, o, s, RuleKind::Inverse, true);
                }
                P_SUB_CLASS => {
                    all_classes.extend([s, o]);
                    let st = RuleStep { kind: RuleKind::SubClass, from: s, to: o };
                    class_up.get_or_insert_with(s, Vec::new).push((o, st));
                    class_dn.get_or_insert_with(o, Vec::new).push((s, st));
                }
                P_EQUIV_CLASS => {
                    all_classes.extend([s, o]);
                    for (a, b) in [(s, o), (o, s)] {
                        let st = RuleStep { kind: RuleKind::EquivClass, from: a, to: b };
                        class_up.get_or_insert_with(a, Vec::new).push((b, st));
                        class_dn.get_or_insert_with(b, Vec::new).push((a, st));
                    }
                }
                P_MODE if o == V_REPORT => { direct_modes.insert(s, CheckMode::Report); }
                P_MODE if o == V_REJECT => { direct_modes.insert(s, CheckMode::Reject); }
                _ => {}
            }
        }

        for &q in &all_props {
            let mut visited: SmallMap<(TermId, Dir), Vec<RuleStep>> = SmallMap::default();
            let mut queue = VecDeque::from([(q, Dir::Fwd)]);
            visited.insert((q, Dir::Fwd), Vec::new());
            while let Some(cur) = queue.pop_front() {
                let cur_chain = visited.get(&cur).unwrap().clone();
                if let Some(preds) = prop_rev.get(&cur) {
                    for &(src, step) in preds {
                        if !visited.contains_key(&src) {
                            let mut chain = Vec::with_capacity(cur_chain.len() + 1);
                            chain.push(step);
                            chain.extend_from_slice(&cur_chain);
                            visited.insert(src, chain);
                            queue.push_back(src);
                        }
                    }
                }
            }
            let (mut sources, mut trans) = (Vec::with_capacity(visited.0.len()), Vec::new());
            for ((bp, dir), chain) in visited.into_iter() {
                if dir == Dir::Rev { out.reverse_involved.insert(bp); }
                let ps = PropSource { prop: bp, dir, chain };
                out.prop_targets.get_or_insert_with(bp, Vec::new).push((q, dir));
                if out.transitive_props.contains(&bp) { trans.push(ps.clone()); }
                sources.push(ps);
            }
            out.prop_sources.insert(q, sources);
            if !trans.is_empty() { out.prop_transitive.insert(q, trans); }
        }

        for &c in &all_classes {
            out.super_classes.insert(c, bfs_classes(c, &class_up));
            out.sub_classes.insert(c, bfs_classes(c, &class_dn));
        }

        let push_common = |id: TermId, prop: TermId, mode: CheckMode, p: TermId, o: TermId,
                           out: &mut CompiledSchema, ldp: &mut BTreeSet<TermId>| -> Result<bool, SchemaError> {
            match p {
                P_DOMAIN => {
                    out.domains.get_or_insert_with(prop, Vec::new).push(o);
                    out.constraints.push(CompiledConstraint { id, kind: ConstraintKind::Domain { prop, class: o }, mode });
                }
                P_RANGE => {
                    out.ranges.get_or_insert_with(prop, Vec::new).push(o);
                    out.constraints.push(CompiledConstraint { id, kind: ConstraintKind::Range { prop, class: o }, mode });
                }
                P_DATATYPE => {
                    let kind = ValKind::from_dt_term(o).ok_or(SchemaError::InvalidConstraintValue { constraint: id })?;
                    if kind.is_literal() { ldp.insert(prop); }
                    out.constraints.push(CompiledConstraint { id, kind: ConstraintKind::Datatype { prop, kind }, mode });
                }
                P_TYPE if o == C_ACYCLIC => {
                    out.constraints.push(CompiledConstraint { id, kind: ConstraintKind::Acyclic { prop }, mode });
                }
                _ => return Ok(false),
            }
            Ok(true)
        };

        for (s, pairs) in by_subj.iter() {
            let s = *s;
            if constraint_ids.contains(&s) { continue; }
            let mode = direct_modes.get(&s).copied().unwrap_or(CheckMode::Reject);
            for &(p, o) in pairs {
                if push_common(s, s, mode, p, o, &mut out, &mut literal_dt_props)? { continue; }
                match p {
                    P_TYPE if o == C_FUNCTIONAL => out.constraints.push(CompiledConstraint {
                        id: s, kind: ConstraintKind::MaxCount { class: None, prop: s, max: 1, scope: CountScope::Store }, mode,
                    }),
                    P_UNIQUE_KEY => out.constraints.push(CompiledConstraint {
                        id: s, kind: ConstraintKind::UniqueKey { class: Some(s), prop: o, scope: CountScope::Store }, mode,
                    }),
                    _ => {}
                }
            }
        }

        for cid in constraint_ids {
            let pairs = by_subj.get(&cid).map(Vec::as_slice).unwrap_or(&[]);
            let (mut on_class, mut on_prop, mut mode, mut scope) = (None, None, CheckMode::Reject, CountScope::Store);
            for &(p, o) in pairs {
                match p {
                    P_ON_CLASS => on_class = Some(o),
                    P_ON_PROP => on_prop = Some(o),
                    P_MODE if o == V_REPORT => mode = CheckMode::Report,
                    P_MODE if o == V_REJECT => mode = CheckMode::Reject,
                    P_SCOPE if o == V_GRAPH => scope = CountScope::Graph,
                    P_SCOPE if o == V_STORE => scope = CountScope::Store,
                    _ => {}
                }
            }
            let prop = on_prop.ok_or(SchemaError::InvalidConstraintValue { constraint: cid })?;
            for &(p, o) in pairs {
                if push_common(cid, prop, mode, p, o, &mut out, &mut literal_dt_props)? { continue; }
                match p {
                    P_MIN_COUNT | P_MAX_COUNT => {
                        let Some(TermVal::Int(n)) = term_val(o) else { return Err(SchemaError::InvalidConstraintValue { constraint: cid }); };
                        if n < 0 { return Err(SchemaError::InvalidConstraintValue { constraint: cid }); }
                        let kind = if p == P_MIN_COUNT {
                            ConstraintKind::MinCount { class: on_class, prop, min: n as u64, scope }
                        } else {
                            ConstraintKind::MaxCount { class: on_class, prop, max: n as u64, scope }
                        };
                        out.constraints.push(CompiledConstraint { id: cid, kind, mode });
                    }
                    P_UNIQUE_KEY => out.constraints.push(CompiledConstraint {
                        id: cid, kind: ConstraintKind::UniqueKey { class: on_class, prop, scope }, mode,
                    }),
                    _ => {}
                }
            }
        }

        for p in literal_dt_props {
            if out.reverse_involved.contains(&p) { return Err(SchemaError::LiteralDatatypeWithReverseRule { prop: p }); }
        }
        for c in &out.constraints {
            if let ConstraintKind::MinCount { prop, .. } | ConstraintKind::MaxCount { prop, .. } | ConstraintKind::UniqueKey { prop, .. } = c.kind {
                if out.involves_transitivity(prop) { return Err(SchemaError::CardinalityOnTransitiveProperty { prop }); }
            }
        }
        Ok(out)
    }

    pub fn sources_for(&self, q: TermId, dir: Dir) -> Vec<PropSource> {
        let base = self.prop_sources.get(&q).cloned()
            .unwrap_or_else(|| vec![PropSource { prop: q, dir: Dir::Fwd, chain: Vec::new() }]);
        if dir == Dir::Fwd { base } else { base.into_iter().map(|mut ps| { ps.dir = ps.dir.flip(); ps }).collect() }
    }

    pub fn targets_for(&self, bp: TermId) -> Vec<(TermId, Dir)> {
        self.prop_targets.get(&bp).cloned().unwrap_or_else(|| vec![(bp, Dir::Fwd)])
    }

    pub fn involves_transitivity(&self, q: TermId) -> bool {
        self.transitive_props.contains(&q) || self.prop_transitive.contains_key(&q)
    }
}

fn bfs_classes(start: TermId, adj: &SmallMap<TermId, Vec<(TermId, RuleStep)>>) -> Vec<(TermId, Vec<RuleStep>)> {
    let mut visited: SmallMap<TermId, Vec<RuleStep>> = SmallMap::default();
    let mut queue = VecDeque::from([start]);
    visited.insert(start, Vec::new());
    while let Some(cur) = queue.pop_front() {
        let cur_chain = visited.get(&cur).unwrap().clone();
        if let Some(nexts) = adj.get(&cur) {
            for &(nxt, step) in nexts {
                if !visited.contains_key(&nxt) {
                    let mut chain = cur_chain.clone();
                    chain.push(step);
                    visited.insert(nxt, chain);
                    queue.push_back(nxt);
                }
            }
        }
    }
    visited.remove(&start);
    visited.0
}
