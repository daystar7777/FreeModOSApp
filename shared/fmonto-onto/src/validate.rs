//! Incremental pre-commit constraint validator (`DESIGN.ko.md` §5.3).
//! Uses `&mut dyn FactView` + `SmallMap` + single `BTreeSet<u64>` to stay tiny in `no_std`.

use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use crate::reason::{infer_classes, infer_instances, infer_prop, FactView};
use crate::schema::{
    is_schema_fact, CheckMode, CompiledConstraint, CompiledSchema, ConstraintKind, CountScope, Dir,
    SchemaError,
};
use crate::{Fact, FactKey, GraphId, OntoError, SmallMap, TermId, ValKind, GRAPH_SCHEMA, P_TYPE};

pub const MAX_ACYCLIC_VISITS: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViolationKind {
    Datatype, Domain, Range, MinCount, MaxCount, UniqueKey, Acyclic, AcyclicLimitExceeded,
    LiteralInReverseProp,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    pub kind: ViolationKind, pub mode: CheckMode, pub constraint: TermId,
    pub subject: TermId, pub prop: TermId, pub object: Option<TermId>, pub graph: Option<GraphId>,
}

fn push_v(
    out: &mut Vec<Violation>, kind: ViolationKind, mode: CheckMode, constraint: TermId,
    subject: TermId, prop: TermId, object: Option<TermId>, graph: Option<GraphId>,
) {
    out.push(Violation { kind, mode, constraint, subject, prop, object, graph });
}

fn dedup_sort<T: Ord>(v: &mut Vec<T>) { crate::compact_sort(v); v.dedup(); }

/// Overlay `FactView` representing the post-transaction state without mutating `Store`.
pub struct OverlayView<'a> {
    pub base: &'a mut dyn FactView,
    pub schema_after: CompiledSchema,
    pub added: &'a [Fact],
    pub removed_sorted: &'a [FactKey],
    pub extra_kinds: &'a SmallMap<TermId, ValKind>,
}

impl<'a> FactView for OverlayView<'a> {
    fn schema(&self) -> &CompiledSchema { &self.schema_after }

    fn term_kind(&mut self, id: TermId) -> Result<Option<ValKind>, OntoError> {
        if let Some(&k) = self.extra_kinds.get(&id) { return Ok(Some(k)); }
        self.base.term_kind(id)
    }

    fn stored_live(
        &mut self, s: Option<TermId>, p: Option<TermId>, o: Option<TermId>, graphs: Option<&[GraphId]>,
    ) -> Result<Vec<Fact>, OntoError> {
        let mut out: Vec<Fact> = self.base.stored_live(s, p, o, graphs)?.into_iter()
            .filter(|f| self.removed_sorted.binary_search(&f.key).is_err()).collect();
        for &f in self.added {
            if f.key.closed == 0
                && s.is_none_or(|x| f.key.s == x)
                && p.is_none_or(|x| f.key.p == x)
                && o.is_none_or(|x| f.key.o == x)
                && graphs.is_none_or(|gs| gs.contains(&f.key.g))
            {
                out.push(f);
            }
        }
        crate::compact_sort(&mut out);
        out.dedup_by_key(|f| f.key);
        Ok(out)
    }
}

pub fn check_schema_graph_isolation(added: &[Fact]) -> Result<(), SchemaError> {
    for f in added {
        if f.key.closed == 0 && f.key.g != GRAPH_SCHEMA && is_schema_fact(f.key.p, f.key.o) {
            return Err(SchemaError::SchemaOutsideSchemaGraph { prop: f.key.p, graph: f.key.g });
        }
    }
    Ok(())
}

fn classes_set(view: &mut dyn FactView, u: TermId, gs: Option<&[GraphId]>) -> Result<BTreeSet<TermId>, OntoError> {
    Ok(infer_classes(view, u, gs, false)?.into_iter().map(|(c, _)| c).collect())
}

pub fn validate_incremental(
    before: &mut dyn FactView, schema_after: CompiledSchema, added: &[Fact], removed: &[Fact],
    extra_kinds: &SmallMap<TermId, ValKind>, schema_changed: bool,
) -> Result<Vec<Violation>, OntoError> {
    check_schema_graph_isolation(added)?;
    let mut removed_sorted: Vec<FactKey> = removed.iter().map(|f| f.key).collect();
    dedup_sort(&mut removed_sorted);
    if schema_changed {
        let mut after = OverlayView { base: before, schema_after, added, removed_sorted: &removed_sorted, extra_kinds };
        return validate_full(&mut after);
    }

    let (mut touched_nodes, mut touched_ng) = (BTreeSet::new(), Vec::new());
    for f in added.iter().chain(removed.iter()) {
        touched_nodes.extend([f.key.s, f.key.o]);
        touched_ng.push((f.key.s, f.key.g));
        touched_ng.push((f.key.o, f.key.g));
    }
    dedup_sort(&mut touched_ng);

    let mut before_cls: SmallMap<TermId, BTreeSet<TermId>> = SmallMap::default();
    for &u in &touched_nodes { before_cls.insert(u, classes_set(before, u, None)?); }
    let has_g_scope = schema_after.constraints.iter().any(|c| matches!(
        c.kind,
        ConstraintKind::MinCount { scope: CountScope::Graph, .. }
            | ConstraintKind::MaxCount { scope: CountScope::Graph, .. }
            | ConstraintKind::UniqueKey { scope: CountScope::Graph, .. }
    ));
    let mut before_cls_g: SmallMap<(TermId, GraphId), BTreeSet<TermId>> = SmallMap::default();
    if has_g_scope {
        for &(u, g) in &touched_ng { before_cls_g.insert((u, g), classes_set(before, u, Some(&[g]))?); }
    }

    let mut after = OverlayView { base: before, schema_after: schema_after.clone(), added, removed_sorted: &removed_sorted, extra_kinds };
    let mut viols: Vec<Violation> = Vec::new();

    for f in added {
        if f.key.closed == 0 && schema_after.reverse_involved.contains(&f.key.p)
            && after.term_kind(f.key.o)?.is_some_and(ValKind::is_literal)
        {
            push_v(&mut viols, ViolationKind::LiteralInReverseProp, CheckMode::Reject, f.key.p, f.key.s, f.key.p, Some(f.key.o), Some(f.key.g));
        }
    }

    let (mut after_cls, mut gained_cls, mut lost_cls): (SmallMap<TermId, BTreeSet<TermId>>, SmallMap<TermId, Vec<TermId>>, SmallMap<TermId, Vec<TermId>>) = Default::default();
    for &u in &touched_nodes {
        let a = classes_set(&mut after, u, None)?;
        let b = before_cls.get(&u).cloned().unwrap_or_default();
        for &c in a.difference(&b) { gained_cls.get_or_insert_with(c, Vec::new).push(u); }
        for &c in b.difference(&a) { lost_cls.get_or_insert_with(c, Vec::new).push(u); }
        after_cls.insert(u, a);
    }
    let mut gained_cls_g: SmallMap<TermId, Vec<(TermId, GraphId)>> = SmallMap::default();
    if has_g_scope {
        for &(u, g) in &touched_ng {
            let a = classes_set(&mut after, u, Some(&[g]))?;
            let b = before_cls_g.get(&(u, g)).cloned().unwrap_or_default();
            for &c in a.difference(&b) { gained_cls_g.get_or_insert_with(c, Vec::new).push((u, g)); }
        }
    }

    let map_by_prop = |list: &[Fact], only_live: bool| {
        let mut m: SmallMap<TermId, Vec<(TermId, TermId, GraphId)>> = SmallMap::default();
        for f in list {
            if only_live && f.key.closed != 0 { continue; }
            for (q, dir) in schema_after.targets_for(f.key.p) {
                let (s, o) = if dir == Dir::Fwd { (f.key.s, f.key.o) } else { (f.key.o, f.key.s) };
                m.get_or_insert_with(q, Vec::new).push((s, o, f.key.g));
            }
        }
        m
    };
    let added_by_prop = map_by_prop(added, true);
    let removed_by_prop = map_by_prop(removed, false);

    for c in &schema_after.constraints {
        match c.kind {
            ConstraintKind::Datatype { prop, kind } => {
                for &(s, o, _) in added_by_prop.get(&prop).into_iter().flatten() {
                    if after.term_kind(o)? != Some(kind) {
                        push_v(&mut viols, ViolationKind::Datatype, c.mode, c.id, s, prop, Some(o), None);
                    }
                }
            }
            ConstraintKind::Domain { prop, class } => {
                let mut subjects: BTreeSet<TermId> = added_by_prop.get(&prop).into_iter().flatten().map(|&(s, _, _)| s).collect();
                if let Some(lost) = lost_cls.get(&class) { subjects.extend(lost.iter().copied()); }
                for s in subjects {
                    if !node_has_class(&mut after, &after_cls, s, class)?
                        && !infer_prop(&mut after, Some(s), prop, None, None, true, false)?.is_empty()
                    {
                        push_v(&mut viols, ViolationKind::Domain, c.mode, c.id, s, prop, None, None);
                    }
                }
            }
            ConstraintKind::Range { prop, class } => {
                let mut objects: BTreeSet<TermId> = added_by_prop.get(&prop).into_iter().flatten().map(|&(_, o, _)| o).collect();
                if let Some(lost) = lost_cls.get(&class) { objects.extend(lost.iter().copied()); }
                for o in objects {
                    if !node_has_class(&mut after, &after_cls, o, class)? {
                        for inf in infer_prop(&mut after, None, prop, Some(o), None, true, false)? {
                            push_v(&mut viols, ViolationKind::Range, c.mode, c.id, inf.s, prop, Some(o), None);
                        }
                    }
                }
            }
            ConstraintKind::MinCount { class, prop, min, scope } => check_count_inc(
                &mut after, &after_cls, c, class, prop, true, min, scope, &gained_cls, &gained_cls_g, &removed_by_prop, &mut viols,
            )?,
            ConstraintKind::MaxCount { class, prop, max, scope } => check_count_inc(
                &mut after, &after_cls, c, class, prop, false, max, scope, &gained_cls, &gained_cls_g, &added_by_prop, &mut viols,
            )?,
            ConstraintKind::UniqueKey { class, prop, scope } => check_unique_key_inc(
                &mut after, &after_cls, c, class, prop, scope, &gained_cls, &gained_cls_g, &added_by_prop, &mut viols,
            )?,
            ConstraintKind::Acyclic { prop } => {
                for &(s, o, _) in added_by_prop.get(&prop).into_iter().flatten() {
                    if let Some(vk) = check_acyclic_edge(&mut after, prop, s, o)? {
                        let mode = if vk == ViolationKind::AcyclicLimitExceeded { CheckMode::Reject } else { c.mode };
                        push_v(&mut viols, vk, mode, c.id, s, prop, Some(o), None);
                    }
                }
            }
        }
    }
    dedup_sort(&mut viols);
    Ok(viols)
}

pub fn validate_full(view: &mut dyn FactView) -> Result<Vec<Violation>, OntoError> {
    let schema = view.schema().clone();
    let mut viols: Vec<Violation> = Vec::new();

    for &p in &schema.reverse_involved {
        for f in view.stored_live(None, Some(p), None, None)? {
            if view.term_kind(f.key.o)?.is_some_and(ValKind::is_literal) {
                push_v(&mut viols, ViolationKind::LiteralInReverseProp, CheckMode::Reject, p, f.key.s, p, Some(f.key.o), Some(f.key.g));
            }
        }
    }
    let all_graphs: Vec<GraphId> = view.stored_live(None, None, None, None)?
        .into_iter().map(|f| f.key.g).filter(|&g| g != GRAPH_SCHEMA).collect::<BTreeSet<_>>().into_iter().collect();

    for c in &schema.constraints {
        match c.kind {
            ConstraintKind::Datatype { prop, kind } => {
                for inf in infer_prop(view, None, prop, None, None, true, false)? {
                    if view.term_kind(inf.o)? != Some(kind) {
                        push_v(&mut viols, ViolationKind::Datatype, c.mode, c.id, inf.s, prop, Some(inf.o), None);
                    }
                }
            }
            ConstraintKind::Domain { prop, class } => {
                let mut seen = BTreeSet::new();
                for inf in infer_prop(view, None, prop, None, None, true, false)? {
                    if seen.insert(inf.s) && !classes_set(view, inf.s, None)?.contains(&class) {
                        push_v(&mut viols, ViolationKind::Domain, c.mode, c.id, inf.s, prop, None, None);
                    }
                }
            }
            ConstraintKind::Range { prop, class } => {
                for inf in infer_prop(view, None, prop, None, None, true, false)? {
                    if !classes_set(view, inf.o, None)?.contains(&class) {
                        push_v(&mut viols, ViolationKind::Range, c.mode, c.id, inf.s, prop, Some(inf.o), None);
                    }
                }
            }
            ConstraintKind::MinCount { class, prop, min, scope } | ConstraintKind::MaxCount { class, prop, max: min, scope } => {
                let is_min = matches!(c.kind, ConstraintKind::MinCount { .. });
                let vk = if is_min { ViolationKind::MinCount } else { ViolationKind::MaxCount };
                for g_opt in scopes_of(scope, &all_graphs) {
                    let gs = g_opt.map(|g| [g]);
                    let g_slice = gs.as_ref().map(|a| a.as_slice());
                    for u in scope_subjects(view, class, prop, g_slice)? {
                        let cnt = infer_prop(view, Some(u), prop, None, g_slice, true, false)?.len() as u64;
                        if (is_min && cnt < min) || (!is_min && cnt > min) {
                            push_v(&mut viols, vk, c.mode, c.id, u, prop, None, g_opt);
                        }
                    }
                }
            }
            ConstraintKind::UniqueKey { class, prop, scope } => {
                for g_opt in scopes_of(scope, &all_graphs) {
                    let gs = g_opt.map(|g| [g]);
                    let g_slice = gs.as_ref().map(|a| a.as_slice());
                    let mut by_val: SmallMap<TermId, BTreeSet<TermId>> = SmallMap::default();
                    for inf in infer_prop(view, None, prop, None, g_slice, true, false)? {
                        if class.is_none_or(|cid| classes_set(view, inf.s, g_slice).ok().is_some_and(|m| m.contains(&cid))) {
                            by_val.get_or_insert_with(inf.o, BTreeSet::new).insert(inf.s);
                        }
                    }
                    for (val, holders) in by_val.into_iter() {
                        if holders.len() > 1 {
                            for s in holders { push_v(&mut viols, ViolationKind::UniqueKey, c.mode, c.id, s, prop, Some(val), g_opt); }
                        }
                    }
                }
            }
            ConstraintKind::Acyclic { prop } => {
                let mut edges = Vec::new();
                for ps in &schema.sources_for(prop, Dir::Fwd) {
                    for f in view.stored_live(None, Some(ps.prop), None, None)? {
                        edges.push(if ps.dir == Dir::Fwd { (f.key.s, f.key.o) } else { (f.key.o, f.key.s) });
                    }
                }
                dedup_sort(&mut edges);
                for (s, o) in edges {
                    if let Some(vk) = check_acyclic_edge(view, prop, s, o)? {
                        let mode = if vk == ViolationKind::AcyclicLimitExceeded { CheckMode::Reject } else { c.mode };
                        push_v(&mut viols, vk, mode, c.id, s, prop, Some(o), None);
                    }
                }
            }
        }
    }
    dedup_sort(&mut viols);
    Ok(viols)
}

fn scopes_of(scope: CountScope, all_graphs: &[GraphId]) -> Vec<Option<GraphId>> {
    match scope { CountScope::Store => vec![None], CountScope::Graph => all_graphs.iter().copied().map(Some).collect() }
}

fn node_has_class(after: &mut dyn FactView, cache: &SmallMap<TermId, BTreeSet<TermId>>, node: TermId, class: TermId) -> Result<bool, OntoError> {
    if let Some(set) = cache.get(&node) { return Ok(set.contains(&class)); }
    Ok(classes_set(after, node, None)?.contains(&class))
}

#[allow(clippy::too_many_arguments)]
fn check_count_inc(
    after: &mut dyn FactView, after_cls: &SmallMap<TermId, BTreeSet<TermId>>, c: &CompiledConstraint,
    class: Option<TermId>, prop: TermId, is_min: bool, bound: u64, scope: CountScope,
    gained_cls: &SmallMap<TermId, Vec<TermId>>, gained_cls_g: &SmallMap<TermId, Vec<(TermId, GraphId)>>,
    changed_by_prop: &SmallMap<TermId, Vec<(TermId, TermId, GraphId)>>, out: &mut Vec<Violation>,
) -> Result<(), OntoError> {
    let vk = if is_min { ViolationKind::MinCount } else { ViolationKind::MaxCount };
    let mut cands: Vec<(TermId, Option<GraphId>)> = Vec::new();
    match scope {
        CountScope::Store => {
            if let Some(cid) = class { cands.extend(gained_cls.get(&cid).into_iter().flatten().map(|&u| (u, None))); }
            cands.extend(changed_by_prop.get(&prop).into_iter().flatten().map(|&(s, _, _)| (s, None)));
        }
        CountScope::Graph => {
            if let Some(cid) = class { cands.extend(gained_cls_g.get(&cid).into_iter().flatten().map(|&(u, g)| (u, Some(g)))); }
            cands.extend(changed_by_prop.get(&prop).into_iter().flatten().map(|&(s, _, g)| (s, Some(g))));
        }
    }
    dedup_sort(&mut cands);
    for (u, g_opt) in cands {
        let gs = g_opt.map(|g| [g]);
        let g_slice = gs.as_ref().map(|a| a.as_slice());
        if let Some(cid) = class {
            let ok = if g_opt.is_none() { node_has_class(after, after_cls, u, cid)? }
                     else { classes_set(after, u, g_slice)?.contains(&cid) };
            if !ok { continue; }
        }
        let cnt = infer_prop(after, Some(u), prop, None, g_slice, true, false)?.len() as u64;
        if (is_min && cnt < bound) || (!is_min && cnt > bound) {
            push_v(out, vk, c.mode, c.id, u, prop, None, g_opt);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_unique_key_inc(
    after: &mut dyn FactView, after_cls: &SmallMap<TermId, BTreeSet<TermId>>, c: &CompiledConstraint,
    class: Option<TermId>, prop: TermId, scope: CountScope,
    gained_cls: &SmallMap<TermId, Vec<TermId>>, gained_cls_g: &SmallMap<TermId, Vec<(TermId, GraphId)>>,
    added_by_prop: &SmallMap<TermId, Vec<(TermId, TermId, GraphId)>>, out: &mut Vec<Violation>,
) -> Result<(), OntoError> {
    let mut check_vals: Vec<(TermId, Option<GraphId>)> = Vec::new();
    match scope {
        CountScope::Store => {
            check_vals.extend(added_by_prop.get(&prop).into_iter().flatten().map(|&(_, o, _)| (o, None)));
            if let Some(cid) = class {
                for &u in gained_cls.get(&cid).into_iter().flatten() {
                    for inf in infer_prop(after, Some(u), prop, None, None, true, false)? { check_vals.push((inf.o, None)); }
                }
            }
        }
        CountScope::Graph => {
            check_vals.extend(added_by_prop.get(&prop).into_iter().flatten().map(|&(_, o, g)| (o, Some(g))));
            if let Some(cid) = class {
                for &(u, g) in gained_cls_g.get(&cid).into_iter().flatten() {
                    for inf in infer_prop(after, Some(u), prop, None, Some(&[g]), true, false)? { check_vals.push((inf.o, Some(g))); }
                }
            }
        }
    }
    dedup_sort(&mut check_vals);
    for (val, g_opt) in check_vals {
        let gs = g_opt.map(|g| [g]);
        let g_slice = gs.as_ref().map(|a| a.as_slice());
        let mut holders = BTreeSet::new();
        for inf in infer_prop(after, None, prop, Some(val), g_slice, true, false)? {
            if let Some(cid) = class {
                let ok = if g_opt.is_none() { node_has_class(after, after_cls, inf.s, cid)? }
                         else { classes_set(after, inf.s, g_slice)?.contains(&cid) };
                if !ok { continue; }
            }
            holders.insert(inf.s);
        }
        if holders.len() > 1 {
            for s in holders { push_v(out, ViolationKind::UniqueKey, c.mode, c.id, s, prop, Some(val), g_opt); }
        }
    }
    Ok(())
}

fn check_acyclic_edge(view: &mut dyn FactView, prop: TermId, s: TermId, o: TermId) -> Result<Option<ViolationKind>, OntoError> {
    if s == o { return Ok(Some(ViolationKind::Acyclic)); }
    let sources = view.schema().sources_for(prop, Dir::Fwd);
    let (mut visited, mut queue) = (BTreeSet::from([o]), VecDeque::from([o]));
    while let Some(u) = queue.pop_front() {
        for ps in &sources {
            let (qs, qo) = if ps.dir == Dir::Fwd { (Some(u), None) } else { (None, Some(u)) };
            for f in view.stored_live(qs, Some(ps.prop), qo, None)? {
                let nxt = if ps.dir == Dir::Fwd { f.key.o } else { f.key.s };
                if nxt == s { return Ok(Some(ViolationKind::Acyclic)); }
                if visited.insert(nxt) {
                    if visited.len() > MAX_ACYCLIC_VISITS { return Ok(Some(ViolationKind::AcyclicLimitExceeded)); }
                    queue.push_back(nxt);
                }
            }
        }
    }
    Ok(None)
}

fn scope_subjects(view: &mut dyn FactView, class: Option<TermId>, prop: TermId, graphs: Option<&[GraphId]>) -> Result<Vec<TermId>, OntoError> {
    if let Some(cid) = class { return Ok(infer_instances(view, cid, graphs, false)?.into_iter().map(|(u, _)| u).collect()); }
    let mut set: BTreeSet<TermId> = infer_prop(view, None, prop, None, graphs, true, false)?.into_iter().map(|i| i.s).collect();
    if graphs.is_some() { set.extend(view.stored_live(None, Some(P_TYPE), None, graphs)?.into_iter().map(|f| f.key.s)); }
    Ok(set.into_iter().collect())
}
