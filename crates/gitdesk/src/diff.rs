//! Pure-Rust line-level LCS diff engine (`no_std + alloc`, zero float).
//! Produces grouped unified hunks, side-by-side paired rows, diff statistics,
//! and exact single-hunk forward/reverse patching for hunk staging & unstaging.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    pub index: usize,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub header: String,
    pub lines: Vec<DiffLine>,
    /// Start/end line index (0-based) in the raw `old` line slice covered by this hunk.
    pub raw_old_start: usize,
    pub raw_old_end: usize,
    /// Start/end line index (0-based) in the raw `new` line slice covered by this hunk.
    pub raw_new_start: usize,
    pub raw_new_end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnifiedRow {
    HunkHeader {
        hunk_index: usize,
        header: String,
    },
    Line(DiffLine),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideCell {
    pub lineno: Option<u32>,
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitRow {
    HunkHeader {
        hunk_index: usize,
        header: String,
    },
    Pair {
        left: Option<SideCell>,
        right: Option<SideCell>,
    },
}

pub fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.lines().collect()
}

/// Raw edit operation produced by LCS diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawOp {
    Equal(usize, usize), // (old_idx, new_idx)
    Delete(usize),       // old_idx
    Insert(usize),       // new_idx
}

/// Compute line-level edit script between `old_lines` and `new_lines`.
/// Strips common prefix and suffix first, and falls back to linear diff if a file
/// is huge (keeping memory bounded on bare-metal).
fn compute_ops(old_lines: &[&str], new_lines: &[&str]) -> Vec<RawOp> {
    let mut prefix = 0usize;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < (old_lines.len() - prefix)
        && suffix < (new_lines.len() - prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(old_lines.len() + new_lines.len());
    for i in 0..prefix {
        ops.push(RawOp::Equal(i, i));
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];
    let n = mid_old.len();
    let m = mid_new.len();

    if n == 0 {
        for j in 0..m {
            ops.push(RawOp::Insert(prefix + j));
        }
    } else if m == 0 {
        for i in 0..n {
            ops.push(RawOp::Delete(prefix + i));
        }
    } else if n.saturating_mul(m) <= 65_536 {
        // Exact DP LCS table for crisp, minimal hunks.
        let cols = m + 1;
        let mut dp = vec![0u32; (n + 1) * cols];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * cols + j] = if mid_old[i] == mid_new[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < n && j < m {
            if mid_old[i] == mid_new[j] {
                ops.push(RawOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                ops.push(RawOp::Delete(prefix + i));
                i += 1;
            } else {
                ops.push(RawOp::Insert(prefix + j));
                j += 1;
            }
        }
        while i < n {
            ops.push(RawOp::Delete(prefix + i));
            i += 1;
        }
        while j < m {
            ops.push(RawOp::Insert(prefix + j));
            j += 1;
        }
    } else {
        // Bounded fallback for very large files.
        for i in 0..n {
            ops.push(RawOp::Delete(prefix + i));
        }
        for j in 0..m {
            ops.push(RawOp::Insert(prefix + j));
        }
    }

    let old_tail = old_lines.len() - suffix;
    let new_tail = new_lines.len() - suffix;
    for k in 0..suffix {
        ops.push(RawOp::Equal(old_tail + k, new_tail + k));
    }

    ops
}

fn find_section_hint(old_lines: &[&str], up_to: usize) -> Option<String> {
    let limit = up_to.min(old_lines.len());
    for i in (0..limit).rev() {
        let trimmed = old_lines[i].trim();
        if trimmed.starts_with("pub fn ")
            || trimmed.starts_with("fn ")
            || trimmed.starts_with("impl ")
            || trimmed.starts_with("pub struct ")
            || trimmed.starts_with("struct ")
            || trimmed.starts_with("pub enum ")
            || trimmed.starts_with("mod ")
        {
            let clean = trimmed.trim_end_matches('{').trim();
            return Some(clean.to_string());
        }
    }
    None
}

/// Compute grouped unified diff hunks with `context` surrounding unchanged lines.
pub fn diff_hunks(old_text: &str, new_text: &str, context: usize) -> Vec<DiffHunk> {
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);
    let ops = compute_ops(&old_lines, &new_lines);

    // Find ranges of changed ops, expanding by `context` and merging overlapping windows.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0usize;
    while idx < ops.len() {
        if matches!(ops[idx], RawOp::Equal(_, _)) {
            idx += 1;
            continue;
        }
        let change_start = idx;
        while idx < ops.len() && !matches!(ops[idx], RawOp::Equal(_, _)) {
            idx += 1;
        }
        let change_end = idx;
        let win_start = change_start.saturating_sub(context);
        let win_end = (change_end + context).min(ops.len());
        if let Some(last) = ranges.last_mut() {
            if win_start <= last.1 {
                last.1 = last.1.max(win_end);
                continue;
            }
        }
        ranges.push((win_start, win_end));
    }

    let mut hunks = Vec::with_capacity(ranges.len());
    for (hunk_idx, (start, end)) in ranges.into_iter().enumerate() {
        let mut lines = Vec::with_capacity(end - start);
        let mut raw_old_start: Option<usize> = None;
        let mut raw_old_end = 0usize;
        let mut raw_new_start: Option<usize> = None;
        let mut raw_new_end = 0usize;
        let mut old_count = 0u32;
        let mut new_count = 0u32;

        // Track anchor indices when a hunk is pure-insert or pure-delete.
        let mut first_old_anchor = 0usize;
        let mut first_new_anchor = 0usize;
        for &op in &ops[..start] {
            match op {
                RawOp::Equal(o, n) => {
                    first_old_anchor = o + 1;
                    first_new_anchor = n + 1;
                }
                RawOp::Delete(o) => first_old_anchor = o + 1,
                RawOp::Insert(n) => first_new_anchor = n + 1,
            }
        }

        for &op in &ops[start..end] {
            match op {
                RawOp::Equal(o, n) => {
                    if raw_old_start.is_none() {
                        raw_old_start = Some(o);
                    }
                    if raw_new_start.is_none() {
                        raw_new_start = Some(n);
                    }
                    raw_old_end = o + 1;
                    raw_new_end = n + 1;
                    old_count += 1;
                    new_count += 1;
                    lines.push(DiffLine {
                        kind: LineKind::Context,
                        old_lineno: Some((o + 1) as u32),
                        new_lineno: Some((n + 1) as u32),
                        text: old_lines[o].to_string(),
                    });
                }
                RawOp::Delete(o) => {
                    if raw_old_start.is_none() {
                        raw_old_start = Some(o);
                    }
                    raw_old_end = o + 1;
                    old_count += 1;
                    lines.push(DiffLine {
                        kind: LineKind::Removed,
                        old_lineno: Some((o + 1) as u32),
                        new_lineno: None,
                        text: old_lines[o].to_string(),
                    });
                }
                RawOp::Insert(n) => {
                    if raw_new_start.is_none() {
                        raw_new_start = Some(n);
                    }
                    raw_new_end = n + 1;
                    new_count += 1;
                    lines.push(DiffLine {
                        kind: LineKind::Added,
                        old_lineno: None,
                        new_lineno: Some((n + 1) as u32),
                        text: new_lines[n].to_string(),
                    });
                }
            }
        }

        let ro_start = raw_old_start.unwrap_or(first_old_anchor);
        let ro_end = if raw_old_start.is_some() {
            raw_old_end
        } else {
            ro_start
        };
        let rn_start = raw_new_start.unwrap_or(first_new_anchor);
        let rn_end = if raw_new_start.is_some() {
            raw_new_end
        } else {
            rn_start
        };

        let old_start = if old_count == 0 {
            ro_start as u32
        } else {
            (ro_start + 1) as u32
        };
        let new_start = if new_count == 0 {
            rn_start as u32
        } else {
            (rn_start + 1) as u32
        };

        let hint = find_section_hint(&old_lines, ro_start);
        let header = match hint {
            Some(h) => format!(
                "@@ -{},{} +{},{} @@ {}",
                old_start, old_count, new_start, new_count, h
            ),
            None => format!(
                "@@ -{},{} +{},{} @@",
                old_start, old_count, new_start, new_count
            ),
        };

        hunks.push(DiffHunk {
            index: hunk_idx,
            old_start,
            old_count,
            new_start,
            new_count,
            header,
            lines,
            raw_old_start: ro_start,
            raw_old_end: ro_end,
            raw_new_start: rn_start,
            raw_new_end: rn_end,
        });
    }

    hunks
}

pub fn diff_stats(old_text: &str, new_text: &str) -> DiffStats {
    let hunks = diff_hunks(old_text, new_text, 0);
    let mut stats = DiffStats::default();
    for h in &hunks {
        for line in &h.lines {
            match line.kind {
                LineKind::Added => stats.added += 1,
                LineKind::Removed => stats.removed += 1,
                LineKind::Context => {}
            }
        }
    }
    stats
}

/// Apply a single hunk forward (transforming `old_text` toward `new_text` for only `hunk_index`).
/// Used for staging a single hunk from working tree into index.
pub fn apply_hunk_forward(old_text: &str, new_text: &str, hunk_index: usize) -> Option<String> {
    let hunks = diff_hunks(old_text, new_text, 3);
    let hunk = hunks.get(hunk_index)?;
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);

    let mut out: Vec<&str> = Vec::with_capacity(old_lines.len() + 16);
    let ro_start = hunk.raw_old_start.min(old_lines.len());
    let ro_end = hunk.raw_old_end.min(old_lines.len());
    let rn_start = hunk.raw_new_start.min(new_lines.len());
    let rn_end = hunk.raw_new_end.min(new_lines.len());

    out.extend_from_slice(&old_lines[..ro_start]);
    out.extend_from_slice(&new_lines[rn_start..rn_end]);
    out.extend_from_slice(&old_lines[ro_end..]);

    Some(join_lines(&out))
}

/// Apply a single hunk in reverse (transforming `new_text` back toward `old_text` for only `hunk_index`).
/// Used for unstaging a single hunk from index back toward HEAD, or discarding a single unstaged hunk.
pub fn apply_hunk_reverse(old_text: &str, new_text: &str, hunk_index: usize) -> Option<String> {
    let hunks = diff_hunks(old_text, new_text, 3);
    let hunk = hunks.get(hunk_index)?;
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);

    let mut out: Vec<&str> = Vec::with_capacity(new_lines.len() + 16);
    let ro_start = hunk.raw_old_start.min(old_lines.len());
    let ro_end = hunk.raw_old_end.min(old_lines.len());
    let rn_start = hunk.raw_new_start.min(new_lines.len());
    let rn_end = hunk.raw_new_end.min(new_lines.len());

    out.extend_from_slice(&new_lines[..rn_start]);
    out.extend_from_slice(&old_lines[ro_start..ro_end]);
    out.extend_from_slice(&new_lines[rn_end..]);

    Some(join_lines(&out))
}

fn join_lines(lines: &[&str]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut s = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.push_str(line);
    }
    s.push('\n');
    s
}

/// Build flat rows for the Unified Diff renderer.
pub fn build_unified_rows(hunks: &[DiffHunk]) -> Vec<UnifiedRow> {
    let mut rows = Vec::new();
    for h in hunks {
        rows.push(UnifiedRow::HunkHeader {
            hunk_index: h.index,
            header: h.header.clone(),
        });
        for line in &h.lines {
            rows.push(UnifiedRow::Line(line.clone()));
        }
    }
    rows
}

/// Build paired left/right rows for the Side-by-Side Diff renderer.
/// Consecutive removed/added blocks are aligned side by side for visual clarity.
pub fn build_split_rows(hunks: &[DiffHunk]) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    for h in hunks {
        rows.push(SplitRow::HunkHeader {
            hunk_index: h.index,
            header: h.header.clone(),
        });
        let mut i = 0usize;
        while i < h.lines.len() {
            match h.lines[i].kind {
                LineKind::Context => {
                    let l = &h.lines[i];
                    rows.push(SplitRow::Pair {
                        left: Some(SideCell {
                            lineno: l.old_lineno,
                            kind: LineKind::Context,
                            text: l.text.clone(),
                        }),
                        right: Some(SideCell {
                            lineno: l.new_lineno,
                            kind: LineKind::Context,
                            text: l.text.clone(),
                        }),
                    });
                    i += 1;
                }
                LineKind::Removed | LineKind::Added => {
                    let mut dels: Vec<&DiffLine> = Vec::new();
                    let mut adds: Vec<&DiffLine> = Vec::new();
                    while i < h.lines.len() && h.lines[i].kind != LineKind::Context {
                        if h.lines[i].kind == LineKind::Removed {
                            dels.push(&h.lines[i]);
                        } else {
                            adds.push(&h.lines[i]);
                        }
                        i += 1;
                    }
                    let count = dels.len().max(adds.len());
                    for k in 0..count {
                        let left = dels.get(k).map(|d| SideCell {
                            lineno: d.old_lineno,
                            kind: LineKind::Removed,
                            text: d.text.clone(),
                        });
                        let right = adds.get(k).map(|a| SideCell {
                            lineno: a.new_lineno,
                            kind: LineKind::Added,
                            text: a.text.clone(),
                        });
                        rows.push(SplitRow::Pair { left, right });
                    }
                }
            }
        }
    }
    rows
}
