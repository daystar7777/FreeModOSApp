//! `OntoStore<E, C>` lifecycle, atomic transactions, and the 7 query APIs (`DESIGN.ko.md` §5.4).

use alloc::collections::{BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::{Bound, ControlFlow};

use fmonto::format::TABLE_HAS_VALUES;
use fmonto::{Cipher, CommitInfo, Config, Env, NoCipher, Op, Store};

use crate::codec::{
    ascii_fold, decode_commit_val, decode_gs_key, decode_name_key, decode_ov, decode_pos_key,
    decode_spo_key, decode_spo_val, decode_term_val, decode_time_key, encode_commit_key,
    encode_commit_val, encode_gs_key, encode_name_key, encode_ov, encode_pos_key, encode_spo_key,
    encode_spo_val, encode_term_key, encode_term_val, encode_text_key, encode_time_key,
    i64_to_ordered, next_prefix, pack_rel, unpack_rel,
};
use crate::reason::{infer_classes, infer_instances, infer_prop, FactView, Proof};
use crate::schema::{CheckMode, CompiledSchema, Dir};
use crate::validate::{validate_incremental, Violation};
use crate::{
    Completeness, Fact, FactKey, GraphId, OntoError, OntoOp, Origin, PartialReason, QueryResult,
    SmallMap, StaleStatus, TermId, TermMeta, TermVal, UnreadableReason, ValKind, GRAPH_SCHEMA,
    P_LABEL, RESERVED_TERMS, TBL_COMMIT, TBL_GS, TBL_META, TBL_NAME, TBL_POS, TBL_SPO, TBL_TERM,
    TBL_TEXT, TBL_TIME, USER_ID_START,
};

const ONTO_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode { Exact, Prefix, Contains }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Granularity { Relation, Occurrence }
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReachStart { Nodes(Vec<TermId>), Graph(GraphId) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanQuery {
    pub s: Option<TermId>, pub p: Option<TermId>, pub o: Option<TermId>,
    pub graphs: Option<Vec<GraphId>>, pub include_inferred: bool, pub granularity: Granularity,
    pub include_closed: bool, pub with_proof: bool, pub limit: usize,
}
impl Default for ScanQuery {
    fn default() -> Self {
        Self { s: None, p: None, o: None, graphs: None, include_inferred: true, granularity: Granularity::Relation, include_closed: false, with_proof: false, limit: 1000 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentQuery { pub time_prop: TermId, pub class_filter: Option<TermId>, pub graph_filter: Option<GraphId>, pub cursor: Option<(i64, TermId)>, pub limit: usize }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactRow { pub s: TermId, pub p: TermId, pub o: TermId, pub graph: Option<GraphId>, pub detail: i64, pub closed: u64, pub origin: Origin, pub rule: Option<TermId>, pub proof: Option<Proof> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReachRow { pub node: TermId, pub depth: u32, pub via: TermId, pub prop: TermId, pub proof: Option<Proof> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChangeKind { Added = 1, Retracted = 2, Invalidated = 3, Purged = 4, GraphReplaced = 5, GraphDropped = 6 }
impl ChangeKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v { 1 => Some(Self::Added), 2 => Some(Self::Retracted), 3 => Some(Self::Invalidated), 4 => Some(Self::Purged), 5 => Some(Self::GraphReplaced), 6 => Some(Self::GraphDropped), _ => None }
    }
    pub const fn has_fact(self) -> bool { matches!(self, Self::Added | Self::Retracted | Self::Invalidated | Self::Purged) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEntry { pub commit_no: u64, pub kind: ChangeKind, pub g: GraphId, pub fact: Option<Fact> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitReport { pub commit_no: u64, pub warnings: Vec<Violation> }

pub struct OntoStore<E: Env, C: Cipher = NoCipher> {
    store: Store<E, C>, schema: CompiledSchema, next_id: TermId, uid: Option<u64>,
    term_info_cache: SmallMap<TermId, (GraphId, i64, ValKind)>,
}

impl<E: Env> OntoStore<E, NoCipher> {
    pub fn create(env: E, config: Config) -> Result<Self, OntoError> { Self::create_with_cipher(env, config, NoCipher) }
    pub fn open(env: E, config: Config) -> Result<Self, OntoError> { Self::open_with_cipher(env, config, NoCipher) }
    pub fn look(env: E, config: Config) -> Result<Self, OntoError> { Self::look_with_cipher(env, config, NoCipher) }
}

impl<E: Env, C: Cipher> OntoStore<E, C> {
    pub fn create_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, OntoError> {
        let mut store = Store::<E, C>::create_with_cipher(env, config, cipher)?;
        let tbls = [
            (TBL_TERM, TABLE_HAS_VALUES, "term"), (TBL_TEXT, TABLE_HAS_VALUES, "text"),
            (TBL_SPO, TABLE_HAS_VALUES, "spo"), (TBL_POS, 0, "pos"), (TBL_GS, 0, "gs"),
            (TBL_COMMIT, TABLE_HAS_VALUES, "commit"), (TBL_NAME, 0, "name"),
            (TBL_META, TABLE_HAS_VALUES, "meta"), (TBL_TIME, 0, "time"),
        ];
        let mut kvs: Vec<(u32, Vec<u8>, Vec<u8>)> = Vec::new();
        for &(id, text) in RESERVED_TERMS {
            let meta = TermMeta { id, val: TermVal::Entity(String::from(text)), def_graph: GRAPH_SCHEMA, def_detail: 0 };
            kvs.push((TBL_TERM, encode_term_key(id), encode_term_val(&meta)));
            let mut id_b = Vec::new(); encode_ov(id, &mut id_b);
            kvs.push((TBL_TEXT, encode_text_key(&meta.val), id_b));
        }
        kvs.push((TBL_META, b"onto_ver".to_vec(), ONTO_FORMAT_VERSION.to_le_bytes().to_vec()));
        kvs.push((TBL_META, b"next_id".to_vec(), USER_ID_START.to_le_bytes().to_vec()));
        let mut ops: Vec<Op<'_>> = tbls.iter().map(|&(table, flags, name)| Op::Create { table, flags, name }).collect();
        ops.extend(kvs.iter().map(|(t, k, v)| Op::Put { table: *t, key: k, value: v }));
        let info = Self::stamp_info(&store, None, b"onto:init");
        store.commit(&ops, info)?;
        Ok(Self { store, schema: CompiledSchema::default(), next_id: USER_ID_START, uid: None, term_info_cache: SmallMap::default() })
    }

    pub fn open_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, OntoError> { Self::finish_open(Store::<E, C>::open_with_cipher(env, config, cipher)?) }
    pub fn look_with_cipher(env: E, config: Config, cipher: C) -> Result<Self, OntoError> { Self::finish_open(Store::<E, C>::look_with_cipher(env, config, cipher)?) }

    fn finish_open(mut store: Store<E, C>) -> Result<Self, OntoError> {
        let next_id = match store.get(TBL_META, b"next_id")? {
            Some(b) if b.len() == 8 => u64::from_le_bytes(b.try_into().unwrap()), _ => USER_ID_START,
        };
        let mut this = Self { store, schema: CompiledSchema::default(), next_id, uid: None, term_info_cache: SmallMap::default() };
        this.reload_schema()?;
        Ok(this)
    }

    pub fn set_verified_uid(&mut self, uid: Option<u64>) { self.uid = uid; }
    pub fn store(&self) -> &Store<E, C> { &self.store }
    pub fn store_mut(&mut self) -> &mut Store<E, C> { &mut self.store }
    pub fn schema(&self) -> &CompiledSchema { &self.schema }
    pub fn last_commit(&self) -> u64 { self.store.stats().last_commit }

    fn stamp_info(store: &Store<E, C>, uid: Option<u64>, req: &[u8]) -> CommitInfo {
        let clk = store.env().now();
        CommitInfo { time_ms: clk.unix_ms, time_ok: clk.trusted, user: uid, request: req.to_vec() }
    }

    fn scan_prefix(&mut self, tbl: u32, pfx: &[u8], f: &mut dyn FnMut(&[u8], &[u8]) -> ControlFlow<()>) -> Result<(), OntoError> {
        let end = next_prefix(pfx);
        self.store.scan(tbl, Bound::Included(pfx), end.as_deref().map_or(Bound::Unbounded, Bound::Excluded), |k, v| f(k, v))?;
        Ok(())
    }

    fn reload_schema(&mut self) -> Result<(), OntoError> {
        let facts = self.load_graph_facts(GRAPH_SCHEMA, false)?;
        self.schema = self.compile_facts(&facts)?;
        Ok(())
    }

    fn compile_facts(&mut self, facts: &[Fact]) -> Result<CompiledSchema, OntoError> {
        let mut tv: SmallMap<TermId, TermVal> = SmallMap::default();
        for f in facts {
            for id in [f.key.s, f.key.p, f.key.o] {
                if !tv.contains_key(&id) { if let Some(m) = self.get_term(id)? { tv.insert(id, m.val); } }
            }
        }
        Ok(CompiledSchema::compile(facts, |id| tv.get(&id).cloned())?)
    }

    pub fn lookup_term(&mut self, val: &TermVal) -> Result<Option<TermId>, OntoError> {
        Ok(match self.store.get(TBL_TEXT, &encode_text_key(val))? { Some(b) => Some(decode_ov(&b)?.0), None => None })
    }

    pub fn get_term(&mut self, id: TermId) -> Result<Option<TermMeta>, OntoError> {
        let Some(v) = self.store.get(TBL_TERM, &encode_term_key(id))? else { return Ok(None); };
        let m = decode_term_val(id, &v)?;
        if self.term_info_cache.0.len() < 1024 { self.term_info_cache.insert(id, (m.def_graph, m.def_detail, m.val.kind())); }
        Ok(Some(m))
    }

    pub(crate) fn term_def_and_kind(&mut self, id: TermId) -> Result<Option<(GraphId, i64, ValKind)>, OntoError> {
        if let Some(&c) = self.term_info_cache.get(&id) { return Ok(Some(c)); }
        Ok(self.get_term(id)?.map(|m| (m.def_graph, m.def_detail, m.val.kind())))
    }

    pub fn intern_term(&mut self, val: TermVal, def_graph: GraphId, def_detail: i64) -> Result<TermId, OntoError> {
        if let Some(id) = self.lookup_term(&val)? { return Ok(id); }
        Ok(self.intern_batch(&[(val, def_graph, def_detail)])?[0])
    }

    pub fn intern_batch(&mut self, items: &[(TermVal, GraphId, i64)]) -> Result<Vec<TermId>, OntoError> {
        if self.store.is_read_only() { return Err(OntoError::ReadOnly); }
        let (mut ids, mut pending, mut seen_new, mut cur) = (Vec::with_capacity(items.len()), Vec::new(), SmallMap::default(), self.next_id);
        for (val, dg, dd) in items {
            let tk = encode_text_key(val);
            if let Some(&id) = seen_new.get(&tk) { ids.push(id); }
            else if let Some(b) = self.store.get(TBL_TEXT, &tk)? { ids.push(decode_ov(&b)?.0); }
            else {
                let id = cur; cur += 1; seen_new.insert(tk, id);
                pending.push(TermMeta { id, val: val.clone(), def_graph: *dg, def_detail: *dd });
                ids.push(id);
            }
        }
        if pending.is_empty() { return Ok(ids); }
        let mut kvs: Vec<(u32, Vec<u8>, Vec<u8>)> = Vec::with_capacity(pending.len() * 3 + 1);
        for m in &pending {
            kvs.push((TBL_TERM, encode_term_key(m.id), encode_term_val(m)));
            let mut v = Vec::new(); encode_ov(m.id, &mut v);
            kvs.push((TBL_TEXT, encode_text_key(&m.val), v));
            if let Some(t) = m.val.as_text() { kvs.push((TBL_NAME, encode_name_key(t, m.id), Vec::new())); }
        }
        kvs.push((TBL_META, b"next_id".to_vec(), cur.to_le_bytes().to_vec()));
        let ops: Vec<Op<'_>> = kvs.iter().map(|(t, k, v)| Op::Put { table: *t, key: k, value: v }).collect();
        let info = Self::stamp_info(&self.store, self.uid, b"onto:intern");
        self.store.commit(&ops, info)?;
        self.next_id = cur;
        for m in pending { if self.term_info_cache.0.len() < 1024 { self.term_info_cache.insert(m.id, (m.def_graph, m.def_detail, m.val.kind())); } }
        Ok(ids)
    }

    pub fn commit(&mut self, ops: &[OntoOp], request: &[u8]) -> Result<CommitReport, OntoError> {
        if self.store.is_read_only() { return Err(OntoError::ReadOnly); }
        let cno = self.store.next_commit_no();
        let (mut added, mut removed, mut invalidated, mut purged) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut gmetas, mut changes, mut replaced_gs) = (Vec::new(), Vec::new(), BTreeSet::new());

        for op in ops {
            match op {
                OntoOp::Assert(f) => {
                    let mut live = *f; live.key.closed = 0; added.push(live);
                    changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::Added, g: live.key.g, fact: Some(live) });
                }
                OntoOp::Retract(k) => if let Some(old) = self.find_exact_fact(*k)? {
                    removed.push(old);
                    changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::Retracted, g: old.key.g, fact: Some(old) });
                },
                OntoOp::Invalidate(k) => {
                    let mut lk = *k; lk.closed = 0;
                    if let Some(old) = self.find_exact_fact(lk)? {
                        removed.push(old);
                        let mut cl = old; cl.key.closed = cno; invalidated.push(cl);
                        changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::Invalidated, g: old.key.g, fact: Some(cl) });
                    }
                }
                OntoOp::Purge(k) => {
                    let mut lk = *k; lk.closed = 0;
                    let hit = self.find_exact_fact(lk)?.or(self.find_exact_fact(*k)?);
                    if let Some(old) = hit {
                        if old.key.closed == 0 { removed.push(old); }
                        purged.push(old);
                        changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::Purged, g: old.key.g, fact: Some(old) });
                    }
                }
                OntoOp::ReplaceGraph { g, facts } => {
                    removed.extend(self.load_graph_facts(*g, false)?);
                    for f in facts { let mut live = *f; live.key.g = *g; live.key.closed = 0; added.push(live); }
                    replaced_gs.insert(*g);
                    changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::GraphReplaced, g: *g, fact: None });
                }
                OntoOp::DropGraph { g, purge } => {
                    for f in self.load_graph_facts(*g, *purge)? {
                        if f.key.closed == 0 { removed.push(f); }
                        if *purge { purged.push(f); }
                    }
                    replaced_gs.insert(*g);
                    changes.push(ChangeEntry { commit_no: cno, kind: ChangeKind::GraphDropped, g: *g, fact: None });
                }
                OntoOp::SetGraphMeta { g, stamp } => gmetas.push((*g, stamp.clone())),
            }
        }

        let (mut add_m, mut rem_m) = (SmallMap::<FactKey, ()>::default(), SmallMap::<FactKey, ()>::default());
        for f in &added { add_m.insert(f.key, ()); }
        for f in &removed { rem_m.insert(f.key, ()); }
        let net_added: Vec<Fact> = added.iter().copied().filter(|f| !rem_m.contains_key(&f.key)).collect();
        let net_removed: Vec<Fact> = removed.iter().copied().filter(|f| !add_m.contains_key(&f.key)).collect();
        let schema_changed = net_added.iter().chain(net_removed.iter()).any(|f| f.key.g == GRAPH_SCHEMA);
        let schema_after = if schema_changed {
            let mut cur: SmallMap<FactKey, Fact> = SmallMap::default();
            for f in self.load_graph_facts(GRAPH_SCHEMA, false)? { cur.insert(f.key, f); }
            for f in &net_removed { if f.key.g == GRAPH_SCHEMA { cur.remove(&f.key); } }
            for f in &net_added { if f.key.g == GRAPH_SCHEMA { cur.insert(f.key, *f); } }
            let fv: Vec<Fact> = cur.into_iter().map(|(_, f)| f).collect();
            self.compile_facts(&fv)?
        } else { self.schema.clone() };

        let violations = validate_incremental(self, schema_after.clone(), &net_added, &net_removed, &SmallMap::default(), schema_changed)?;
        let rejects: Vec<Violation> = violations.iter().filter(|v| v.mode == CheckMode::Reject).cloned().collect();
        if !rejects.is_empty() { return Err(OntoError::ConstraintViolated(rejects)); }

        let (mut owned, mut gs_adds, mut purged_m) = (Vec::new(), SmallMap::<(GraphId, TermId), ()>::default(), SmallMap::<FactKey, ()>::default());
        for f in &purged { purged_m.insert(f.key, ()); self.push_fact_phys(f, FactMode::Purge, &mut owned)?; }
        for f in &net_removed { if !purged_m.contains_key(&f.key) { self.push_fact_phys(f, FactMode::Del, &mut owned)?; } }
        for f in &invalidated { self.push_fact_phys(f, FactMode::PutClosed, &mut owned)?; }
        for &g in &replaced_gs {
            let mut pfx = Vec::new(); encode_ov(g, &mut pfx);
            if let Some(end) = next_prefix(&pfx) { owned.push(PhysOp::DelRange(TBL_GS, pfx, end)); }
        }
        for f in &net_added {
            self.push_fact_phys(f, FactMode::PutLive, &mut owned)?;
            gs_adds.insert((f.key.g, f.key.s), ());
            if f.key.p == P_LABEL {
                if let Some(t) = self.get_term(f.key.o)?.and_then(|m| m.val.as_text().map(String::from)) {
                    owned.push(PhysOp::Put(TBL_NAME, encode_name_key(&t, f.key.s), Vec::new()));
                }
            }
        }
        for ((g, s), _) in gs_adds.into_iter() {
            let k_gs = encode_gs_key(g, s);
            if replaced_gs.contains(&g) || self.store.get(TBL_GS, &k_gs)?.is_none() { owned.push(PhysOp::Put(TBL_GS, k_gs, Vec::new())); }
        }
        for (g, stamp) in gmetas { let mut k = b"gmeta:".to_vec(); encode_ov(g, &mut k); owned.push(PhysOp::Put(TBL_META, k, stamp)); }

        let info = Self::stamp_info(&self.store, self.uid, request);
        owned.push(PhysOp::Put(TBL_COMMIT, encode_commit_key(cno).to_vec(), encode_commit_val(info.time_ms, info.time_ok, info.user, request, &changes)));
        let fm_ops: Vec<Op<'_>> = owned.iter().map(PhysOp::as_op).collect();
        let actual = self.store.commit(&fm_ops, info)?;
        self.schema = schema_after;
        Ok(CommitReport { commit_no: actual, warnings: violations })
    }

    fn push_fact_phys(&mut self, f: &Fact, mode: FactMode, out: &mut Vec<PhysOp>) -> Result<(), OntoError> {
        let (dg, dd, _) = self.term_def_and_kind(f.key.s)?.unwrap_or((0, 0, ValKind::Entity));
        let (gr, dr) = pack_rel(f.key.g, f.key.detail, dg, dd);
        let closed = if mode == FactMode::PutLive { 0 } else { f.key.closed };
        let (ks, kp) = (encode_spo_key(f.key.s, f.key.p, f.key.o, gr, dr, closed), encode_pos_key(f.key.p, f.key.o, f.key.s, gr, dr, closed));
        let kt = match self.get_term(f.key.o)? {
            Some(TermMeta { val: TermVal::Timestamp(ts), .. }) if mode != FactMode::PutClosed => Some(encode_time_key(f.key.p, ts, f.key.s, f.key.g, f.key.detail)),
            _ => None,
        };
        let end_of = |k: &Vec<u8>| next_prefix(k).unwrap_or_else(|| { let mut x = k.clone(); x.push(0); x });
        match mode {
            FactMode::PutLive | FactMode::PutClosed => {
                out.push(PhysOp::Put(TBL_SPO, ks, encode_spo_val(f.origin, f.rule)));
                out.push(PhysOp::Put(TBL_POS, kp, Vec::new()));
                if let Some(k) = kt { out.push(PhysOp::Put(TBL_TIME, k, Vec::new())); }
            }
            FactMode::Del => {
                out.push(PhysOp::Del(TBL_SPO, ks)); out.push(PhysOp::Del(TBL_POS, kp));
                if let Some(k) = kt { out.push(PhysOp::Del(TBL_TIME, k)); }
            }
            FactMode::Purge => {
                let (es, ep) = (end_of(&ks), end_of(&kp));
                out.push(PhysOp::Purge(TBL_SPO, ks, es)); out.push(PhysOp::Purge(TBL_POS, kp, ep));
                if let Some(k) = kt { let et = end_of(&k); out.push(PhysOp::Purge(TBL_TIME, k, et)); }
            }
        }
        Ok(())
    }

    pub fn bulk_import(&mut self, terms: &[TermMeta], facts: &[Fact], request: &[u8]) -> Result<u64, OntoError> {
        let mut max_id = self.next_id;
        let mut defs: Vec<(TermId, GraphId, i64)> = Vec::with_capacity(terms.len());
        let mut kvs: Vec<(u32, Vec<u8>, Vec<u8>)> = Vec::with_capacity(terms.len() * 3 + facts.len() * 2 + 8);
        for m in terms {
            max_id = max_id.max(m.id + 1); defs.push((m.id, m.def_graph, m.def_detail));
            kvs.push((TBL_TERM, encode_term_key(m.id), encode_term_val(m)));
            let mut v = Vec::new(); encode_ov(m.id, &mut v);
            kvs.push((TBL_TEXT, encode_text_key(&m.val), v));
            if let Some(t) = m.val.as_text() { kvs.push((TBL_NAME, encode_name_key(t, m.id), Vec::new())); }
        }
        crate::compact_sort(&mut defs);
        let mut gs_vec = Vec::with_capacity(facts.len());
        for f in facts {
            let (dg, dd) = defs.binary_search_by_key(&f.key.s, |d| d.0).map_or((0, 0), |i| (defs[i].1, defs[i].2));
            let (gr, dr) = pack_rel(f.key.g, f.key.detail, dg, dd);
            kvs.push((TBL_SPO, encode_spo_key(f.key.s, f.key.p, f.key.o, gr, dr, f.key.closed), encode_spo_val(f.origin, f.rule)));
            kvs.push((TBL_POS, encode_pos_key(f.key.p, f.key.o, f.key.s, gr, dr, f.key.closed), Vec::new()));
            gs_vec.push((f.key.g, f.key.s));
        }
        crate::compact_sort(&mut gs_vec); gs_vec.dedup();
        for (g, s) in gs_vec { kvs.push((TBL_GS, encode_gs_key(g, s), Vec::new())); }
        kvs.push((TBL_META, b"next_id".to_vec(), max_id.to_le_bytes().to_vec()));
        let info = Self::stamp_info(&self.store, self.uid, request);
        let ops: Vec<Op<'_>> = kvs.iter().map(|(t, k, v)| Op::Put { table: *t, key: k, value: v }).collect();
        let no = self.store.bulk_import(&ops, info)?;
        self.next_id = max_id; self.term_info_cache.0.clear(); self.reload_schema()?;
        Ok(no)
    }

    fn find_exact_fact(&mut self, k: FactKey) -> Result<Option<Fact>, OntoError> {
        let (dg, dd, _) = self.term_def_and_kind(k.s)?.unwrap_or((0, 0, ValKind::Entity));
        let (gr, dr) = pack_rel(k.g, k.detail, dg, dd);
        Ok(match self.store.get(TBL_SPO, &encode_spo_key(k.s, k.p, k.o, gr, dr, k.closed))? {
            Some(v) => { let (origin, rule) = decode_spo_val(&v)?; Some(Fact { key: k, origin, rule }) }
            None => None,
        })
    }

    pub fn load_graph_facts(&mut self, g: GraphId, include_closed: bool) -> Result<Vec<Fact>, OntoError> {
        let (mut pfx, mut subjects) = (Vec::new(), Vec::new());
        encode_ov(g, &mut pfx);
        self.scan_prefix(TBL_GS, &pfx, &mut |k, _| {
            if let Ok((kg, s)) = decode_gs_key(k) { if kg == g { subjects.push(s); } }
            ControlFlow::Continue(())
        })?;
        let mut out = Vec::new();
        for s in subjects { out.extend(self.scan_stored_facts(Some(s), None, None, Some(&[g]), include_closed)?); }
        Ok(out)
    }

    fn scan_stored_facts(&mut self, s: Option<TermId>, p: Option<TermId>, o: Option<TermId>, graphs: Option<&[GraphId]>, include_closed: bool) -> Result<Vec<Fact>, OntoError> {
        let mut raw: Vec<(TermId, TermId, TermId, u64, u64, u64, Option<(Origin, Option<TermId>)>)> = Vec::new();
        let mut on_spo = |k: &[u8], v: &[u8]| {
            if let Ok((ks, kp, ko, gr, dr, cl)) = decode_spo_key(k) {
                if (include_closed || cl == 0) && p.is_none_or(|x| kp == x) && o.is_none_or(|x| ko == x) {
                    if let Ok(ov) = decode_spo_val(v) { raw.push((ks, kp, ko, gr, dr, cl, Some(ov))); }
                }
            }
            ControlFlow::Continue(())
        };
        if let Some(sv) = s {
            let mut pfx = Vec::new(); encode_ov(sv, &mut pfx);
            if let Some(pv) = p { encode_ov(pv, &mut pfx); if let Some(ov) = o { encode_ov(ov, &mut pfx); } }
            self.scan_prefix(TBL_SPO, &pfx, &mut on_spo)?;
        } else if let Some(pv) = p {
            let mut pfx = Vec::new(); encode_ov(pv, &mut pfx);
            if let Some(ov) = o { encode_ov(ov, &mut pfx); }
            self.scan_prefix(TBL_POS, &pfx, &mut |k, _| {
                if let Ok((kp, ko, ks, gr, dr, cl)) = decode_pos_key(k) {
                    if (include_closed || cl == 0) && o.is_none_or(|x| ko == x) { raw.push((ks, kp, ko, gr, dr, cl, None)); }
                }
                ControlFlow::Continue(())
            })?;
        } else {
            self.store.scan(TBL_SPO, Bound::Unbounded, Bound::Unbounded, on_spo)?;
        }
        let mut out = Vec::with_capacity(raw.len());
        for (ks, kp, ko, gr, dr, cl, val_opt) in raw {
            let (dg, dd, _) = self.term_def_and_kind(ks)?.unwrap_or((0, 0, ValKind::Entity));
            let (fg, detail) = unpack_rel(gr, dr, dg, dd);
            if graphs.is_some_and(|gs| !gs.contains(&fg)) { continue; }
            let (origin, rule) = match val_opt {
                Some(v) => v,
                None => match self.store.get(TBL_SPO, &encode_spo_key(ks, kp, ko, gr, dr, cl))? { Some(v) => decode_spo_val(&v)?, None => (Origin::Extracted, None) },
            };
            out.push(Fact { key: FactKey { g: fg, s: ks, p: kp, o: ko, detail, closed: cl }, origin, rule });
        }
        Ok(out)
    }

    fn wrap<T>(&self, rows: Vec<T>, truncated: bool, total_hint: Option<usize>) -> QueryResult<T> {
        let completeness = if self.store.is_lossy() { Completeness::Partial(PartialReason::LossyStore) }
            else if truncated { Completeness::Partial(PartialReason::LimitReached) }
            else { Completeness::Complete };
        QueryResult { commit: self.last_commit(), completeness, stale: StaleStatus::Current, total_hint, rows }
    }

    pub fn check_stale(&mut self, expected: &[(GraphId, &[u8])]) -> Result<StaleStatus, OntoError> {
        let mut stale = Vec::new();
        for &(g, want) in expected {
            let mut k = b"gmeta:".to_vec(); encode_ov(g, &mut k);
            if self.store.get(TBL_META, &k)?.as_deref() != Some(want) { stale.push(g); }
        }
        Ok(if stale.is_empty() { StaleStatus::Current } else { StaleStatus::Stale(stale) })
    }

    pub fn search(&mut self, query: &str, mode: MatchMode, ignore_case: bool, class_filter: Option<TermId>, limit: usize) -> Result<QueryResult<TermMeta>, OntoError> {
        let needle = ascii_fold(query);
        let class_members: Option<BTreeSet<TermId>> = match class_filter {
            Some(c) => Some(infer_instances(self, c, None, false)?.into_iter().map(|(id, _)| id).collect()), None => None,
        };
        let (mut cands, mut seen) = (Vec::new(), BTreeSet::new());
        match mode {
            MatchMode::Exact => {
                let mut pfx = needle.clone(); pfx.push(0);
                self.scan_prefix(TBL_NAME, &pfx, &mut |k, _| {
                    if let Ok((_, id)) = decode_name_key(k) { if seen.insert(id) { cands.push(id); } }
                    ControlFlow::Continue(())
                })?;
            }
            MatchMode::Prefix => self.scan_prefix(TBL_NAME, &needle, &mut |k, _| {
                if let Ok((nm, id)) = decode_name_key(k) { if nm.starts_with(&needle) && seen.insert(id) { cands.push(id); } }
                ControlFlow::Continue(())
            })?,
            MatchMode::Contains => self.store.scan(TBL_NAME, Bound::Unbounded, Bound::Unbounded, |k, _| {
                if let Ok((nm, id)) = decode_name_key(k) {
                    if (needle.is_empty() || nm.windows(needle.len()).any(|w| w == needle.as_slice())) && seen.insert(id) { cands.push(id); }
                }
                ControlFlow::Continue(())
            })?,
        }
        let (mut rows, mut total) = (Vec::new(), 0);
        for id in cands {
            if class_members.as_ref().is_some_and(|m| !m.contains(&id)) { continue; }
            let Some(meta) = self.get_term(id)? else { continue; };
            if !ignore_case {
                let t = meta.val.as_text().unwrap_or("");
                if !match mode { MatchMode::Exact => t == query, MatchMode::Prefix => t.starts_with(query), MatchMode::Contains => t.contains(query) } { continue; }
            }
            total += 1;
            if rows.len() < limit { rows.push(meta); }
        }
        Ok(self.wrap(rows, total > limit, Some(total)))
    }

    pub fn scan(&mut self, q: &ScanQuery) -> Result<QueryResult<FactRow>, OntoError> {
        let (gs, mut rows) = (q.graphs.as_deref(), Vec::new());
        if q.include_inferred && !q.include_closed && q.granularity == Granularity::Relation {
            let props: Vec<TermId> = if let Some(pv) = q.p { alloc::vec![pv] } else {
                let mut ps: BTreeSet<TermId> = self.schema.prop_sources.keys().copied().collect();
                for f in self.scan_stored_facts(q.s, None, q.o, gs, false)? { ps.insert(f.key.p); }
                ps.into_iter().collect()
            };
            for pv in props {
                for inf in infer_prop(self, q.s, pv, q.o, gs, true, q.with_proof)? {
                    let (origin, rule) = inf.stored.map_or((Origin::Inferred, None), |f| (f.origin, f.rule));
                    rows.push(FactRow { s: inf.s, p: inf.p, o: inf.o, graph: inf.graph, detail: inf.detail, closed: 0, origin, rule, proof: inf.proof });
                }
            }
        } else {
            for f in self.scan_stored_facts(q.s, q.p, q.o, gs, q.include_closed)? {
                rows.push(FactRow { s: f.key.s, p: f.key.p, o: f.key.o, graph: Some(f.key.g), detail: f.key.detail, closed: f.key.closed, origin: f.origin, rule: f.rule, proof: q.with_proof.then_some(Proof::Stored(f)) });
            }
            if q.granularity == Granularity::Relation {
                let mut seen: SmallMap<(TermId, TermId, TermId, u64), ()> = SmallMap::default();
                rows.retain(|r| seen.insert((r.s, r.p, r.o, r.closed), ()).is_none());
            }
        }
        let total = rows.len();
        rows.truncate(q.limit);
        Ok(self.wrap(rows, total > q.limit, Some(total)))
    }

    pub fn reach(&mut self, starts: ReachStart, props: &[TermId], dir: Dir, max_depth: u32, graphs: Option<&[GraphId]>, include_inferred: bool, with_proof: bool, limit: usize) -> Result<QueryResult<ReachRow>, OntoError> {
        let start_nodes = match starts {
            ReachStart::Nodes(ns) => ns,
            ReachStart::Graph(g) => {
                let (mut pfx, mut ns) = (Vec::new(), Vec::new()); encode_ov(g, &mut pfx);
                self.scan_prefix(TBL_GS, &pfx, &mut |k, _| { if let Ok((kg, s)) = decode_gs_key(k) { if kg == g { ns.push(s); } } ControlFlow::Continue(()) })?;
                ns
            }
        };
        let (mut visited, mut queue, mut rows, mut trunc) = (BTreeSet::new(), VecDeque::new(), Vec::new(), false);
        for &s in &start_nodes { queue.push_back((s, 0)); }
        while let Some((u, d)) = queue.pop_front() {
            if d >= max_depth { continue; }
            for &p in props {
                let (qs, qo) = if dir == Dir::Fwd { (Some(u), None) } else { (None, Some(u)) };
                for inf in infer_prop(self, qs, p, qo, graphs, include_inferred, with_proof)? {
                    let nxt = if dir == Dir::Fwd { inf.o } else { inf.s };
                    if visited.insert(nxt) {
                        if rows.len() < limit { rows.push(ReachRow { node: nxt, depth: d + 1, via: u, prop: p, proof: inf.proof }); queue.push_back((nxt, d + 1)); }
                        else { trunc = true; }
                    }
                }
            }
        }
        let len = rows.len();
        Ok(self.wrap(rows, trunc, Some(len)))
    }

    pub fn recent(&mut self, q: &RecentQuery) -> Result<QueryResult<(i64, TermId, GraphId)>, OntoError> {
        let mut pfx = Vec::new(); encode_ov(q.time_prop, &mut pfx);
        let end = next_prefix(&pfx);
        let eb = end.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
        let start_buf;
        let sb = if let Some((ts, last_s)) = q.cursor {
            let mut ck = pfx.clone(); ck.extend_from_slice(&(!i64_to_ordered(ts)).to_be_bytes()); encode_ov(last_s, &mut ck);
            start_buf = next_prefix(&ck).unwrap_or(ck);
            Bound::Excluded(start_buf.as_slice())
        } else { Bound::Included(pfx.as_slice()) };
        let mut raw = Vec::new();
        self.store.scan(TBL_TIME, sb, eb, |k, _| {
            if let Ok((kp, ts, s, g, _)) = decode_time_key(k) { if kp == q.time_prop && q.graph_filter.is_none_or(|gf| gf == g) { raw.push((ts, s, g)); } }
            ControlFlow::Continue(())
        })?;
        let (mut rows, mut trunc) = (Vec::new(), false);
        for (ts, s, g) in raw {
            if let Some(cid) = q.class_filter { if !infer_classes(self, s, None, false)?.iter().any(|(c, _)| *c == cid) { continue; } }
            if rows.len() < q.limit { rows.push((ts, s, g)); } else { trunc = true; break; }
        }
        Ok(self.wrap(rows, trunc, None))
    }

    pub fn first_of(&mut self, subject: TermId, prop: TermId, graph_priority: &[GraphId], val_kind: Option<ValKind>, include_inferred: bool) -> Result<QueryResult<(GraphId, TermMeta)>, OntoError> {
        for &g in graph_priority {
            for inf in infer_prop(self, Some(subject), prop, None, Some(&[g]), include_inferred, false)? {
                if let Some(m) = self.get_term(inf.o)? { if val_kind.is_none_or(|vk| m.val.kind() == vk) { return Ok(self.wrap(alloc::vec![(g, m)], false, Some(1))); } }
            }
        }
        Ok(self.wrap(Vec::new(), false, Some(0)))
    }

    pub fn changes(&mut self, since_commit: u64, limit: usize) -> Result<QueryResult<ChangeEntry>, OntoError> {
        let (start_k, mut rows, mut trunc) = (encode_commit_key(since_commit), Vec::new(), false);
        self.store.scan(TBL_COMMIT, Bound::Excluded(start_k.as_slice()), Bound::Unbounded, |k, v| {
            if k.len() == 8 {
                if let Ok(dec) = decode_commit_val(u64::from_be_bytes(k.try_into().unwrap()), v) {
                    for ch in dec.changes { if rows.len() < limit { rows.push(ch); } else { trunc = true; return ControlFlow::Break(()); } }
                }
            }
            ControlFlow::Continue(())
        })?;
        Ok(self.wrap(rows, trunc, None))
    }

    pub fn explain(&mut self, s: TermId, p: TermId, o: TermId, graphs: Option<&[GraphId]>) -> Result<QueryResult<Proof>, OntoError> {
        let rows: Vec<Proof> = infer_prop(self, Some(s), p, Some(o), graphs, true, true)?.into_iter().filter_map(|h| h.proof).take(1).collect();
        let len = rows.len();
        Ok(self.wrap(rows, false, Some(len)))
    }

    pub fn map_unreadable<T>(commit: u64, err: &OntoError) -> QueryResult<T> {
        let reason = match err { OntoError::Store(fmonto::Error::Damaged(_)) => UnreadableReason::StoreDamaged, _ => UnreadableReason::CorruptBlock };
        QueryResult { commit, completeness: Completeness::Unreadable(reason), stale: StaleStatus::Unknown, total_hint: None, rows: Vec::new() }
    }
}

impl<E: Env, C: Cipher> FactView for OntoStore<E, C> {
    fn schema(&self) -> &CompiledSchema { &self.schema }
    fn term_kind(&mut self, id: TermId) -> Result<Option<ValKind>, OntoError> { Ok(self.term_def_and_kind(id)?.map(|(_, _, k)| k)) }
    fn stored_live(&mut self, s: Option<TermId>, p: Option<TermId>, o: Option<TermId>, graphs: Option<&[GraphId]>) -> Result<Vec<Fact>, OntoError> {
        self.scan_stored_facts(s, p, o, graphs, false)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FactMode { PutLive, PutClosed, Del, Purge }
enum PhysOp { Put(u32, Vec<u8>, Vec<u8>), Del(u32, Vec<u8>), DelRange(u32, Vec<u8>, Vec<u8>), Purge(u32, Vec<u8>, Vec<u8>) }
impl PhysOp {
    fn as_op(&self) -> Op<'_> {
        match self {
            Self::Put(t, k, v) => Op::Put { table: *t, key: k, value: v },
            Self::Del(t, k) => Op::Del { table: *t, key: k },
            Self::DelRange(t, s, e) => Op::DelRange { table: *t, start: s, end: e },
            Self::Purge(t, s, e) => Op::Purge { table: *t, start: s, end: e },
        }
    }
}
