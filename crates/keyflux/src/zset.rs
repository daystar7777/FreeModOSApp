//! Pure-integer Sorted Set (ZSet) implementation (`#![deny(clippy::float_arithmetic)]`).
//!
//! Scores are represented in fixed-point micro-units (`SCALE = 1_000_000`, so `12.5` = `12_500_000`)
//! with `i64::MIN` = `-inf` and `i64::MAX` = `+inf`. This supports full Redis `ZADD`, `ZINCRBY`,
//! `ZSCORE`, `ZRANK`/`ZREVRANK`, `ZRANGE`/`ZREVRANGE`, `ZRANGEBYSCORE` (inclusive & exclusive `(`),
//! `ZCOUNT`, `ZPOPMIN`, `ZPOPMAX` with exact decimal string fidelity and zero floating-point ops.

#![deny(clippy::float_arithmetic)]

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

pub const SCORE_SCALE: i64 = 1_000_000;
pub const NEG_INF: i64 = i64::MIN;
pub const POS_INF: i64 = i64::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoreBound {
    NegInf,
    PosInf,
    Inclusive(i64),
    Exclusive(i64),
}

impl ScoreBound {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("-inf") || s.eq_ignore_ascii_case("-infinity") {
            return Ok(Self::NegInf);
        }
        if s.eq_ignore_ascii_case("+inf")
            || s.eq_ignore_ascii_case("inf")
            || s.eq_ignore_ascii_case("+infinity")
        {
            return Ok(Self::PosInf);
        }
        if let Some(rest) = s.strip_prefix('(') {
            Ok(Self::Exclusive(parse_score(rest)?))
        } else {
            Ok(Self::Inclusive(parse_score(s)?))
        }
    }

    pub fn matches_min(self, score: i64) -> bool {
        match self {
            Self::NegInf => true,
            Self::PosInf => score == POS_INF,
            Self::Inclusive(v) => score >= v,
            Self::Exclusive(v) => score > v,
        }
    }

    pub fn matches_max(self, score: i64) -> bool {
        match self {
            Self::NegInf => score == NEG_INF,
            Self::PosInf => true,
            Self::Inclusive(v) => score <= v,
            Self::Exclusive(v) => score < v,
        }
    }
}

/// Parse a Redis decimal score string (e.g. `42`, `-3.14159`, `+1.5`, `-inf`, `inf`)
/// into fixed-point micro-units (`i64`) without using any floating-point operations.
pub fn parse_score(raw: &str) -> Result<i64, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(String::from("ERR value is not a valid float"));
    }
    if s.eq_ignore_ascii_case("-inf") || s.eq_ignore_ascii_case("-infinity") {
        return Ok(NEG_INF);
    }
    if s.eq_ignore_ascii_case("+inf")
        || s.eq_ignore_ascii_case("inf")
        || s.eq_ignore_ascii_case("+infinity")
    {
        return Ok(POS_INF);
    }
    let bytes = s.as_bytes();
    let mut idx = 0usize;
    let neg = if bytes[0] == b'-' {
        idx = 1;
        true
    } else if bytes[0] == b'+' {
        idx = 1;
        false
    } else {
        false
    };
    if idx >= bytes.len() {
        return Err(String::from("ERR value is not a valid float"));
    }

    let mut int_part: i128 = 0;
    let mut frac_part: i128 = 0;
    let mut frac_digits: u32 = 0;
    let mut seen_dot = false;
    let mut seen_digit = false;
    let mut exp_val: i32 = 0;

    while idx < bytes.len() {
        let c = bytes[idx];
        if c.is_ascii_digit() {
            seen_digit = true;
            let d = (c - b'0') as i128;
            if !seen_dot {
                int_part = int_part
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(d))
                    .ok_or_else(|| String::from("ERR score overflow"))?;
            } else if frac_digits < 6 {
                frac_part = frac_part * 10 + d;
                frac_digits += 1;
            }
            idx += 1;
        } else if c == b'.' && !seen_dot {
            seen_dot = true;
            idx += 1;
        } else if (c == b'e' || c == b'E') && seen_digit {
            let exp_str = core::str::from_utf8(&bytes[idx + 1..])
                .map_err(|_| String::from("ERR value is not a valid float"))?;
            exp_val = exp_str
                .parse::<i32>()
                .map_err(|_| String::from("ERR value is not a valid float"))?;
            break;
        } else {
            return Err(String::from("ERR value is not a valid float"));
        }
    }
    if !seen_digit {
        return Err(String::from("ERR value is not a valid float"));
    }
    while frac_digits < 6 {
        frac_part *= 10;
        frac_digits += 1;
    }
    let mut scaled: i128 = int_part
        .checked_mul(SCORE_SCALE as i128)
        .and_then(|v| v.checked_add(frac_part))
        .ok_or_else(|| String::from("ERR score overflow"))?;

    if exp_val > 0 {
        for _ in 0..exp_val.min(12) {
            scaled = scaled.saturating_mul(10);
        }
    } else if exp_val < 0 {
        for _ in 0..(-exp_val).min(12) {
            scaled /= 10;
        }
    }
    if neg {
        scaled = -scaled;
    }
    if scaled <= NEG_INF as i128 + 1 {
        Ok(NEG_INF + 1)
    } else if scaled >= POS_INF as i128 - 1 {
        Ok(POS_INF - 1)
    } else {
        Ok(scaled as i64)
    }
}

/// Format fixed-point score into clean minimal Redis string (`100`, `42.5`, `-0.25`, `inf`, `-inf`).
pub fn format_score(score: i64) -> String {
    if score == NEG_INF {
        return String::from("-inf");
    }
    if score == POS_INF {
        return String::from("inf");
    }
    let neg = score < 0;
    let abs: u128 = if neg {
        (-(score as i128)) as u128
    } else {
        score as u128
    };
    let int_part = abs / (SCORE_SCALE as u128);
    let frac_part = abs % (SCORE_SCALE as u128);
    if frac_part == 0 {
        if neg {
            format!("-{int_part}")
        } else {
            format!("{int_part}")
        }
    } else {
        let mut frac = format!("{frac_part:06}");
        while frac.ends_with('0') {
            frac.pop();
        }
        if neg {
            format!("-{int_part}.{frac}")
        } else {
            format!("{int_part}.{frac}")
        }
    }
}

/// Sorted Set storage: dual index (`member -> score` and ordered `(score, member)`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZSetData {
    pub scores: BTreeMap<Vec<u8>, i64>,
    pub ordered: BTreeSet<(i64, Vec<u8>)>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ZAddOpts {
    pub nx: bool,
    pub xx: bool,
    pub gt: bool,
    pub lt: bool,
    pub ch: bool,
}

impl ZSetData {
    pub fn len(&self) -> usize {
        self.scores.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scores.is_empty()
    }

    pub fn score(&self, member: &[u8]) -> Option<i64> {
        self.scores.get(member).copied()
    }

    /// Insert or update a member respecting NX/XX/GT/LT/CH options.
    /// Returns `(added: bool, changed: bool, final_score: Option<i64>)`.
    pub fn add_with_opts(
        &mut self,
        member: Vec<u8>,
        new_score: i64,
        opts: ZAddOpts,
    ) -> (bool, bool, Option<i64>) {
        if let Some(&old) = self.scores.get(&member) {
            if opts.nx {
                return (false, false, Some(old));
            }
            if opts.gt && new_score <= old {
                return (false, false, Some(old));
            }
            if opts.lt && new_score >= old {
                return (false, false, Some(old));
            }
            if old == new_score {
                return (false, false, Some(old));
            }
            self.ordered.remove(&(old, member.clone()));
            self.scores.insert(member.clone(), new_score);
            self.ordered.insert((new_score, member));
            (false, true, Some(new_score))
        } else {
            if opts.xx {
                return (false, false, None);
            }
            self.scores.insert(member.clone(), new_score);
            self.ordered.insert((new_score, member));
            (true, true, Some(new_score))
        }
    }

    pub fn incr_by(&mut self, member: Vec<u8>, delta: i64) -> i64 {
        let old = self.scores.get(&member).copied().unwrap_or(0);
        if self.scores.contains_key(&member) {
            self.ordered.remove(&(old, member.clone()));
        }
        let next = old.saturating_add(delta);
        self.scores.insert(member.clone(), next);
        self.ordered.insert((next, member));
        next
    }

    pub fn remove(&mut self, member: &[u8]) -> bool {
        if let Some(old) = self.scores.remove(member) {
            self.ordered.remove(&(old, member.to_vec()));
            true
        } else {
            false
        }
    }

    pub fn rank(&self, member: &[u8], rev: bool) -> Option<usize> {
        let score = self.scores.get(member).copied()?;
        let pos = self
            .ordered
            .iter()
            .position(|(s, m)| *s == score && m.as_slice() == member)?;
        if rev {
            Some(self.ordered.len() - 1 - pos)
        } else {
            Some(pos)
        }
    }

    pub fn range_by_rank(&self, start: i64, stop: i64, rev: bool) -> Vec<(Vec<u8>, i64)> {
        let len = self.ordered.len() as i64;
        if len == 0 {
            return Vec::new();
        }
        let mut s = if start < 0 { len + start } else { start };
        let mut e = if stop < 0 { len + stop } else { stop };
        if s < 0 {
            s = 0;
        }
        if e >= len {
            e = len - 1;
        }
        if s > e || s >= len || e < 0 {
            return Vec::new();
        }
        let s = s as usize;
        let e = e as usize;
        if !rev {
            self.ordered
                .iter()
                .skip(s)
                .take(e - s + 1)
                .map(|(sc, m)| (m.clone(), *sc))
                .collect()
        } else {
            self.ordered
                .iter()
                .rev()
                .skip(s)
                .take(e - s + 1)
                .map(|(sc, m)| (m.clone(), *sc))
                .collect()
        }
    }

    pub fn range_by_score(
        &self,
        min: ScoreBound,
        max: ScoreBound,
        rev: bool,
        offset: usize,
        count: Option<usize>,
    ) -> Vec<(Vec<u8>, i64)> {
        let iter_items: Vec<(Vec<u8>, i64)> = if !rev {
            self.ordered
                .iter()
                .filter(|(sc, _)| min.matches_min(*sc) && max.matches_max(*sc))
                .map(|(sc, m)| (m.clone(), *sc))
                .collect()
        } else {
            self.ordered
                .iter()
                .rev()
                .filter(|(sc, _)| min.matches_min(*sc) && max.matches_max(*sc))
                .map(|(sc, m)| (m.clone(), *sc))
                .collect()
        };
        let sliced = iter_items.into_iter().skip(offset);
        match count {
            Some(c) => sliced.take(c).collect(),
            None => sliced.collect(),
        }
    }

    pub fn count_by_score(&self, min: ScoreBound, max: ScoreBound) -> usize {
        self.ordered
            .iter()
            .filter(|(sc, _)| min.matches_min(*sc) && max.matches_max(*sc))
            .count()
    }

    pub fn pop_extremes(&mut self, count: usize, max_end: bool) -> Vec<(Vec<u8>, i64)> {
        let mut out = Vec::new();
        for _ in 0..count {
            let item = if max_end {
                self.ordered.iter().next_back().cloned()
            } else {
                self.ordered.iter().next().cloned()
            };
            let Some((sc, member)) = item else {
                break;
            };
            self.ordered.remove(&(sc, member.clone()));
            self.scores.remove(&member);
            out.push((member, sc));
        }
        out
    }
}
