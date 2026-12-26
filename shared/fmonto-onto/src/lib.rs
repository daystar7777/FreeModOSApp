//! `fmonto-onto` — `no_std + alloc` ontology layer over `fmonto`.
//! Schema rules, query-time lazy inference with single-witness proofs, incremental validation,
//! 7 query APIs, and lossless JSONL/D31/N-Quads I/O (`DESIGN.ko.md` §§4–5).

#![no_std]
#![forbid(unsafe_op_in_unsafe_fn)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;

pub mod codec;
pub mod io;
pub mod query;
pub mod reason;
pub mod schema;
pub mod validate;

pub use query::{
    ChangeEntry, ChangeKind, CommitReport, FactRow, Granularity, MatchMode, OntoStore, ReachRow,
    ReachStart, RecentQuery, ScanQuery,
};
pub use reason::{InferredFact, Proof};
pub use schema::{
    CheckMode, CompiledConstraint, CompiledSchema, ConstraintKind, CountScope, Dir, PropSource,
    RuleKind, RuleStep, SchemaError,
};
pub use validate::{Violation, ViolationKind};

pub type TermId = u64;
pub type GraphId = u64;

// Physical tables (`FORMAT.ko.md` §12 finalized 9-table layout).
pub const TBL_TERM: u32 = 1; pub const TBL_TEXT: u32 = 2; pub const TBL_SPO: u32 = 3;
pub const TBL_POS: u32 = 4; pub const TBL_GS: u32 = 5; pub const TBL_COMMIT: u32 = 6;
pub const TBL_NAME: u32 = 7; pub const TBL_META: u32 = 8; pub const TBL_TIME: u32 = 9;

// Reserved built-in vocabulary IDs (`1..=63`).
pub const GRAPH_SCHEMA: GraphId = 1; pub const P_TYPE: TermId = 2; pub const C_CLASS: TermId = 3;
pub const C_PROPERTY: TermId = 4; pub const P_SUB_CLASS: TermId = 5; pub const P_EQUIV_CLASS: TermId = 6;
pub const P_SUB_PROP: TermId = 7; pub const P_EQUIV_PROP: TermId = 8; pub const P_INVERSE_OF: TermId = 9;
pub const C_SYMMETRIC: TermId = 10; pub const C_TRANSITIVE: TermId = 11; pub const P_DOMAIN: TermId = 12;
pub const P_RANGE: TermId = 13; pub const P_DATATYPE: TermId = 14; pub const P_MIN_COUNT: TermId = 15;
pub const P_MAX_COUNT: TermId = 16; pub const C_FUNCTIONAL: TermId = 17; pub const P_UNIQUE_KEY: TermId = 18;
pub const C_ACYCLIC: TermId = 19; pub const P_INFER_DR: TermId = 20; pub const C_CONSTRAINT: TermId = 21;
pub const P_ON_CLASS: TermId = 22; pub const P_ON_PROP: TermId = 23; pub const P_MODE: TermId = 24;
pub const P_SCOPE: TermId = 25; pub const P_LABEL: TermId = 26; pub const V_REJECT: TermId = 28;
pub const V_REPORT: TermId = 29; pub const V_STORE: TermId = 30; pub const V_GRAPH: TermId = 31;
pub const DT_ENTITY: TermId = 32; pub const DT_STRING: TermId = 33; pub const DT_INT64: TermId = 34;
pub const DT_BOOL: TermId = 35; pub const DT_TIMESTAMP: TermId = 36; pub const DT_BYTES: TermId = 37;
pub const RESERVED_MAX_ID: TermId = 63; pub const USER_ID_START: TermId = 64;

pub const RESERVED_TERMS: &[(TermId, &str)] = &[
    (GRAPH_SCHEMA, "onto:schemaGraph"), (P_TYPE, "onto:type"), (C_CLASS, "onto:Class"),
    (C_PROPERTY, "onto:Property"), (P_SUB_CLASS, "onto:subClassOf"),
    (P_EQUIV_CLASS, "onto:equivalentClass"), (P_SUB_PROP, "onto:subPropertyOf"),
    (P_EQUIV_PROP, "onto:equivalentProperty"), (P_INVERSE_OF, "onto:inverseOf"),
    (C_SYMMETRIC, "onto:SymmetricProperty"), (C_TRANSITIVE, "onto:TransitiveProperty"),
    (P_DOMAIN, "onto:domain"), (P_RANGE, "onto:range"), (P_DATATYPE, "onto:datatype"),
    (P_MIN_COUNT, "onto:minCount"), (P_MAX_COUNT, "onto:maxCount"),
    (C_FUNCTIONAL, "onto:FunctionalProperty"), (P_UNIQUE_KEY, "onto:uniqueKey"),
    (C_ACYCLIC, "onto:AcyclicProperty"), (P_INFER_DR, "onto:inferDomainRange"),
    (C_CONSTRAINT, "onto:Constraint"), (P_ON_CLASS, "onto:onClass"), (P_ON_PROP, "onto:onProperty"),
    (P_MODE, "onto:mode"), (P_SCOPE, "onto:scope"), (P_LABEL, "onto:label"),
    (V_REJECT, "onto:reject"), (V_REPORT, "onto:report"), (V_STORE, "onto:store"),
    (V_GRAPH, "onto:graph"), (DT_ENTITY, "onto:Entity"), (DT_STRING, "onto:String"),
    (DT_INT64, "onto:Int64"), (DT_BOOL, "onto:Bool"), (DT_TIMESTAMP, "onto:TimestampMs"),
    (DT_BYTES, "onto:Bytes"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ValKind { Entity = 0, String = 1, Int64 = 2, Bool = 3, TimestampMs = 4, Bytes = 5 }

impl ValKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Entity), 1 => Some(Self::String), 2 => Some(Self::Int64),
            3 => Some(Self::Bool), 4 => Some(Self::TimestampMs), 5 => Some(Self::Bytes),
            _ => None,
        }
    }
    pub const fn from_dt_term(id: TermId) -> Option<Self> {
        match id {
            DT_ENTITY => Some(Self::Entity), DT_STRING => Some(Self::String),
            DT_INT64 => Some(Self::Int64), DT_BOOL => Some(Self::Bool),
            DT_TIMESTAMP => Some(Self::TimestampMs), DT_BYTES => Some(Self::Bytes),
            _ => None,
        }
    }
    #[inline]
    pub const fn is_literal(self) -> bool { !matches!(self, Self::Entity) }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TermVal { Entity(String), Str(String), Int(i64), Bool(bool), Timestamp(i64), Bytes(Vec<u8>) }

impl TermVal {
    pub const fn kind(&self) -> ValKind {
        match self {
            Self::Entity(_) => ValKind::Entity, Self::Str(_) => ValKind::String,
            Self::Int(_) => ValKind::Int64, Self::Bool(_) => ValKind::Bool,
            Self::Timestamp(_) => ValKind::TimestampMs, Self::Bytes(_) => ValKind::Bytes,
        }
    }
    pub fn as_text(&self) -> Option<&str> {
        match self { Self::Entity(s) | Self::Str(s) => Some(s.as_str()), _ => None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermMeta { pub id: TermId, pub val: TermVal, pub def_graph: GraphId, pub def_detail: i64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Origin { Extracted = 0, Declared = 1, Inferred = 2 }

impl Origin {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v { 0 => Some(Self::Extracted), 1 => Some(Self::Declared), 2 => Some(Self::Inferred), _ => None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FactKey { pub g: GraphId, pub s: TermId, pub p: TermId, pub o: TermId, pub detail: i64, pub closed: u64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fact { pub key: FactKey, pub origin: Origin, pub rule: Option<TermId> }

impl Fact {
    pub const fn live(g: GraphId, s: TermId, p: TermId, o: TermId) -> Self {
        Self { key: FactKey { g, s, p, o, detail: 0, closed: 0 }, origin: Origin::Extracted, rule: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OntoOp {
    Assert(Fact), Retract(FactKey), Invalidate(FactKey), Purge(FactKey),
    ReplaceGraph { g: GraphId, facts: Vec<Fact> }, DropGraph { g: GraphId, purge: bool },
    SetGraphMeta { g: GraphId, stamp: Vec<u8> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum PartialReason { LimitReached, LossyStore, MissingTerms }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum UnreadableReason { CorruptBlock, StoreDamaged }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Completeness { Complete, Partial(PartialReason), Unreadable(UnreadableReason) }
#[derive(Clone, Debug, PartialEq, Eq)] pub enum StaleStatus { Current, Stale(Vec<GraphId>), Unknown }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryResult<T> { pub commit: u64, pub completeness: Completeness, pub stale: StaleStatus, pub total_hint: Option<usize>, pub rows: Vec<T> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OntoError {
    Store(fmonto::Error), Schema(SchemaError), ConstraintViolated(Vec<Violation>),
    Codec(&'static str), NotFound, ReadOnly, InvalidInput(&'static str),
}
impl From<fmonto::Error> for OntoError { fn from(e: fmonto::Error) -> Self { Self::Store(e) } }
impl From<SchemaError> for OntoError { fn from(e: SchemaError) -> Self { Self::Schema(e) } }

/// In-place $O(n \log n)$ heapsort avoiding Rust stdlib `driftsort` per-type code bloat.
pub(crate) fn compact_sort<T: Ord>(s: &mut [T]) {
    let n = s.len();
    if n < 2 { return; }
    let sift = |a: &mut [T], mut r: usize, end: usize| {
        while r * 2 + 1 < end {
            let mut c = r * 2 + 1;
            if c + 1 < end && a[c] < a[c + 1] { c += 1; }
            if a[r] < a[c] { a.swap(r, c); r = c; } else { break; }
        }
    };
    for start in (0..n / 2).rev() { sift(s, start, n); }
    for end in (1..n).rev() { s.swap(0, end); sift(s, 0, end); }
}

/// Compact sorted-`Vec` map avoiding `BTreeMap` monomorphization bloat in `no_std` binaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmallMap<K, V>(pub Vec<(K, V)>);
impl<K, V> Default for SmallMap<K, V> { fn default() -> Self { Self(Vec::new()) } }
impl<K: Ord, V> SmallMap<K, V> {
    pub fn get(&self, k: &K) -> Option<&V> { self.0.binary_search_by(|(ek, _)| ek.cmp(k)).ok().map(|i| &self.0[i].1) }
    pub fn contains_key(&self, k: &K) -> bool { self.0.binary_search_by(|(ek, _)| ek.cmp(k)).is_ok() }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> {
        match self.0.binary_search_by(|(ek, _)| ek.cmp(&k)) {
            Ok(i) => Some(core::mem::replace(&mut self.0[i].1, v)), Err(i) => { self.0.insert(i, (k, v)); None }
        }
    }
    pub fn get_or_insert_with<F: FnOnce() -> V>(&mut self, k: K, f: F) -> &mut V {
        match self.0.binary_search_by(|(ek, _)| ek.cmp(&k)) {
            Ok(i) => &mut self.0[i].1, Err(i) => { self.0.insert(i, (k, f())); &mut self.0[i].1 }
        }
    }
    pub fn remove(&mut self, k: &K) -> Option<V> { self.0.binary_search_by(|(ek, _)| ek.cmp(k)).ok().map(|i| self.0.remove(i).1) }
    pub fn keys(&self) -> impl Iterator<Item = &K> { self.0.iter().map(|(k, _)| k) }
    pub fn iter(&self) -> core::slice::Iter<'_, (K, V)> { self.0.iter() }
    pub fn into_iter(self) -> alloc::vec::IntoIter<(K, V)> { self.0.into_iter() }
}

