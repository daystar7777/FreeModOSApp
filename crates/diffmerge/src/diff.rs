//! Pure `no_std + alloc` Myers O(ND) / LCS diff, intra-line character diff spans,
//! hunk grouping, bidirectional hunk merging, and GNU unified patch generator.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Maximum Myers edit distance before falling back to a safe single-hunk block diff.
const MAX_MYERS_D: usize = 256;
/// Maximum DP table cells for intra-line character LCS before falling back to prefix/suffix span.
const MAX_CHAR_LCS_CELLS: usize = 16_384;
/// Standard unified diff context lines around each changed hunk.
pub const UNIFIED_CONTEXT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Equal,
    Delete,
    Insert,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharSpan {
    /// Byte start offset (guaranteed UTF-8 char boundary).
    pub start: usize,
    /// Byte end offset (guaranteed UTF-8 char boundary).
    pub end: usize,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideRow {
    pub kind: RowKind,
    pub hunk_id: Option<usize>,
    /// 1-based line number on left side, if present.
    pub left_line_no: Option<usize>,
    /// 1-based line number on right side, if present.
    pub right_line_no: Option<usize>,
    pub left_text: String,
    pub right_text: String,
    pub left_spans: Vec<CharSpan>,
    pub right_spans: Vec<CharSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnifiedRowKind {
    FileHeader,
    HunkHeader,
    Context,
    Delete,
    Insert,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedRow {
    pub kind: UnifiedRowKind,
    pub hunk_id: Option<usize>,
    pub left_line_no: Option<usize>,
    pub right_line_no: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub id: usize,
    /// 0-based start index in `left_lines`.
    pub left_start: usize,
    /// Number of lines in `left_lines` belonging to this hunk.
    pub left_count: usize,
    /// 0-based start index in `right_lines`.
    pub right_start: usize,
    /// Number of lines in `right_lines` belonging to this hunk.
    pub right_count: usize,
    /// 0-based first row index in `DiffResult::side_rows`.
    pub first_side_row: usize,
    /// Number of rows in `DiffResult::side_rows` belonging to this hunk.
    pub side_row_count: usize,
    /// 0-based first row index in `DiffResult::unified_rows`.
    pub first_unified_row: usize,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub label: String,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub equal: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffResult {
    pub side_rows: Vec<SideRow>,
    pub unified_rows: Vec<UnifiedRow>,
    pub hunks: Vec<Hunk>,
    pub stats: DiffStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditOp {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

/// Split UTF-8 text into lines, stripping optional `\r` from CRLF and treating a single
/// trailing `\n` as a line terminator rather than an extra empty line.
pub fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let stripped = text.strip_suffix('\n').unwrap_or(text);
    stripped
        .split('\n')
        .map(|l| String::from(l.strip_suffix('\r').unwrap_or(l)))
        .collect()
}

/// Join lines back into UTF-8 text with `\n` line endings.
pub fn join_lines(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Normalize horizontal ASCII whitespace for `Ignore Whitespace` comparison:
/// trims leading/trailing spaces/tabs/CR and collapses internal whitespace runs to a single space.
pub fn normalize_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch == ' ' || ch == '\t' || ch == '\r' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

#[inline]
fn lines_match(a: &str, b: &str, ignore_whitespace: bool) -> bool {
    if !ignore_whitespace {
        a == b
    } else if a == b {
        true
    } else {
        normalize_whitespace(a) == normalize_whitespace(b)
    }
}

/// Myers O(ND) exact shortest edit script on slices `a` and `b`.
fn myers_diff_slice(
    a: &[String],
    b: &[String],
    base_a: usize,
    base_b: usize,
    ignore_whitespace: bool,
) -> Vec<EditOp> {
    let n = a.len();
    let m = b.len();
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 {
        return (0..m).map(|j| EditOp::Insert(base_b + j)).collect();
    }
    if m == 0 {
        return (0..n).map(|i| EditOp::Delete(base_a + i)).collect();
    }

    let max_d = (n + m).min(MAX_MYERS_D);
    let offset = max_d as isize;
    let mut v = vec![0usize; 2 * max_d + 1];
    let mut snapshots: Vec<Vec<usize>> = Vec::with_capacity(max_d.min(64) + 1);
    let mut found_d: Option<usize> = None;

    'search: for d in 0..=max_d {
        let d_i = d as isize;
        let mut k = -d_i;
        while k <= d_i {
            let mut x = if d == 0 {
                0
            } else if k == -d_i
                || (k != d_i && v[(k - 1 + offset) as usize] < v[(k + 1 + offset) as usize])
            {
                // Downward move (insert from b)
                v[(k + 1 + offset) as usize]
            } else {
                // Rightward move (delete from a)
                v[(k - 1 + offset) as usize].saturating_add(1)
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && lines_match(&a[x], &b[y], ignore_whitespace) {
                x += 1;
                y += 1;
            }
            v[(k + offset) as usize] = x;
            if x >= n && y >= m {
                // Snapshot this d and stop searching
                let start = (offset - d_i) as usize;
                let end = (offset + d_i) as usize;
                snapshots.push(v[start..=end].to_vec());
                found_d = Some(d);
                break 'search;
            }
            k += 2;
        }
        let start = (offset - d_i) as usize;
        let end = (offset + d_i) as usize;
        snapshots.push(v[start..=end].to_vec());
    }

    let Some(final_d) = found_d else {
        // Safe deterministic fallback if distance exceeded MAX_MYERS_D
        let mut ops = Vec::with_capacity(n + m);
        for i in 0..n {
            ops.push(EditOp::Delete(base_a + i));
        }
        for j in 0..m {
            ops.push(EditOp::Insert(base_b + j));
        }
        return ops;
    };

    // Backtrack from (n, m) through snapshots[d - 1]
    let mut rev_ops: Vec<EditOp> = Vec::with_capacity(n + m);
    let mut x = n;
    let mut y = m;

    for d in (1..=final_d).rev() {
        let prev = &snapshots[d - 1];
        let prev_d_i = (d - 1) as isize;
        let d_i = d as isize;
        let k = x as isize - y as isize;

        let get_prev = |diag: isize| -> usize {
            let idx = (diag + prev_d_i) as usize;
            prev.get(idx).copied().unwrap_or(0)
        };

        let choose_down = if k == -d_i {
            true
        } else if k == d_i {
            false
        } else {
            get_prev(k - 1) < get_prev(k + 1)
        };

        let prev_k = if choose_down { k + 1 } else { k - 1 };
        let prev_x = get_prev(prev_k);
        let prev_y = (prev_x as isize - prev_k) as usize;

        let (mid_x, mid_y) = if choose_down {
            (prev_x, prev_y + 1)
        } else {
            (prev_x + 1, prev_y)
        };

        // Diagonal snake from (mid_x, mid_y) to (x, y)
        while x > mid_x && y > mid_y {
            x -= 1;
            y -= 1;
            rev_ops.push(EditOp::Equal(base_a + x, base_b + y));
        }

        if choose_down {
            if y > prev_y {
                y -= 1;
                rev_ops.push(EditOp::Insert(base_b + y));
            }
        } else if x > prev_x {
            x -= 1;
            rev_ops.push(EditOp::Delete(base_a + x));
        }
    }

    // Initial diagonal snake at d == 0
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        rev_ops.push(EditOp::Equal(base_a + x, base_b + y));
    }

    rev_ops.reverse();
    rev_ops
}

fn compute_edit_ops(left: &[String], right: &[String], ignore_whitespace: bool) -> Vec<EditOp> {
    let min_len = left.len().min(right.len());
    let mut prefix = 0usize;
    while prefix < min_len && lines_match(&left[prefix], &right[prefix], ignore_whitespace) {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix < (min_len - prefix)
        && lines_match(
            &left[left.len() - 1 - suffix],
            &right[right.len() - 1 - suffix],
            ignore_whitespace,
        )
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(left.len().max(right.len()) + 8);
    for i in 0..prefix {
        ops.push(EditOp::Equal(i, i));
    }

    let mid_l = &left[prefix..left.len() - suffix];
    let mid_r = &right[prefix..right.len() - suffix];
    ops.extend(myers_diff_slice(mid_l, mid_r, prefix, prefix, ignore_whitespace));

    let l_suf_start = left.len() - suffix;
    let r_suf_start = right.len() - suffix;
    for k in 0..suffix {
        ops.push(EditOp::Equal(l_suf_start + k, r_suf_start + k));
    }

    ops
}

/// Compute exact intra-line character diff spans for a modified pair `(left, right)`.
/// Guarantees spans cleanly partition `0..s.len()` on valid UTF-8 character boundaries.
pub fn compute_intraline_spans(left: &str, right: &str) -> (Vec<CharSpan>, Vec<CharSpan>) {
    let lc: Vec<(usize, usize, char)> = left
        .char_indices()
        .map(|(i, c)| (i, i + c.len_utf8(), c))
        .collect();
    let rc: Vec<(usize, usize, char)> = right
        .char_indices()
        .map(|(i, c)| (i, i + c.len_utf8(), c))
        .collect();

    if lc.is_empty() && rc.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if lc.is_empty() {
        return (
            Vec::new(),
            vec![CharSpan {
                start: 0,
                end: right.len(),
                changed: true,
            }],
        );
    }
    if rc.is_empty() {
        return (
            vec![CharSpan {
                start: 0,
                end: left.len(),
                changed: true,
            }],
            Vec::new(),
        );
    }

    let mut l_changed = vec![true; lc.len()];
    let mut r_changed = vec![true; rc.len()];

    let min_c = lc.len().min(rc.len());
    let mut pref = 0usize;
    while pref < min_c && lc[pref].2 == rc[pref].2 {
        l_changed[pref] = false;
        r_changed[pref] = false;
        pref += 1;
    }

    let mut suf = 0usize;
    while suf < (min_c - pref) && lc[lc.len() - 1 - suf].2 == rc[rc.len() - 1 - suf].2 {
        l_changed[lc.len() - 1 - suf] = false;
        r_changed[rc.len() - 1 - suf] = false;
        suf += 1;
    }

    let ml = lc.len() - pref - suf;
    let mr = rc.len() - pref - suf;

    if ml > 0 && mr > 0 && ml.saturating_mul(mr) <= MAX_CHAR_LCS_CELLS {
        let cols = mr + 1;
        let mut dp = vec![0u16; (ml + 1) * cols];
        for i in (0..ml).rev() {
            let ch_l = lc[pref + i].2;
            let row = i * cols;
            let next_row = (i + 1) * cols;
            for j in (0..mr).rev() {
                if ch_l == rc[pref + j].2 {
                    dp[row + j] = dp[next_row + j + 1].saturating_add(1);
                } else {
                    let down = dp[next_row + j];
                    let right_v = dp[row + j + 1];
                    dp[row + j] = if down >= right_v { down } else { right_v };
                }
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < ml && j < mr {
            if lc[pref + i].2 == rc[pref + j].2 {
                l_changed[pref + i] = false;
                r_changed[pref + j] = false;
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    (
        coalesce_char_spans(&lc, &l_changed),
        coalesce_char_spans(&rc, &r_changed),
    )
}

fn coalesce_char_spans(chars: &[(usize, usize, char)], changed: &[bool]) -> Vec<CharSpan> {
    let mut spans: Vec<CharSpan> = Vec::new();
    for (idx, &(start, end, _)) in chars.iter().enumerate() {
        let chg = changed.get(idx).copied().unwrap_or(false);
        if let Some(last) = spans.last_mut() {
            if last.changed == chg {
                last.end = end;
                continue;
            }
        }
        spans.push(CharSpan {
            start,
            end,
            changed: chg,
        });
    }
    spans
}

fn format_line_range(start_0: usize, count: usize) -> String {
    if count == 0 {
        format!("{}", start_0)
    } else if count == 1 {
        format!("{}", start_0 + 1)
    } else {
        format!("{}-{}", start_0 + 1, start_0 + count)
    }
}

/// Compute full side-by-side rows, unified rows, hunks, and stats for two line vectors.
pub fn compute_diff(
    left: &[String],
    right: &[String],
    left_name: &str,
    right_name: &str,
    ignore_whitespace: bool,
) -> DiffResult {
    let ops = compute_edit_ops(left, right, ignore_whitespace);
    let mut side_rows: Vec<SideRow> = Vec::with_capacity(ops.len());
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut stats = DiffStats::default();

    let mut cur_l = 0usize;
    let mut cur_r = 0usize;
    let mut idx = 0usize;

    while idx < ops.len() {
        match ops[idx] {
            EditOp::Equal(li, ri) => {
                let l_txt = left.get(li).cloned().unwrap_or_default();
                let r_txt = right.get(ri).cloned().unwrap_or_default();
                side_rows.push(SideRow {
                    kind: RowKind::Equal,
                    hunk_id: None,
                    left_line_no: Some(li + 1),
                    right_line_no: Some(ri + 1),
                    left_text: l_txt,
                    right_text: r_txt,
                    left_spans: Vec::new(),
                    right_spans: Vec::new(),
                });
                stats.equal += 1;
                cur_l = li + 1;
                cur_r = ri + 1;
                idx += 1;
            }
            EditOp::Delete(_) | EditOp::Insert(_) => {
                let hunk_id = hunks.len();
                let hunk_l_start = cur_l;
                let hunk_r_start = cur_r;
                let first_side_row = side_rows.len();

                let mut dels: Vec<usize> = Vec::new();
                let mut inss: Vec<usize> = Vec::new();

                while idx < ops.len() {
                    match ops[idx] {
                        EditOp::Delete(li) => {
                            dels.push(li);
                            cur_l = li + 1;
                            idx += 1;
                        }
                        EditOp::Insert(ri) => {
                            inss.push(ri);
                            cur_r = ri + 1;
                            idx += 1;
                        }
                        EditOp::Equal(_, _) => break,
                    }
                }

                let paired = dels.len().min(inss.len());
                let mut h_changed = 0usize;
                let mut h_removed = 0usize;
                let mut h_added = 0usize;

                for p in 0..paired {
                    let li = dels[p];
                    let ri = inss[p];
                    let l_txt = left.get(li).cloned().unwrap_or_default();
                    let r_txt = right.get(ri).cloned().unwrap_or_default();
                    let (l_sp, r_sp) = compute_intraline_spans(&l_txt, &r_txt);
                    side_rows.push(SideRow {
                        kind: RowKind::Modified,
                        hunk_id: Some(hunk_id),
                        left_line_no: Some(li + 1),
                        right_line_no: Some(ri + 1),
                        left_text: l_txt,
                        right_text: r_txt,
                        left_spans: l_sp,
                        right_spans: r_sp,
                    });
                    stats.changed += 1;
                    h_changed += 1;
                }

                for &li in dels.iter().skip(paired) {
                    let l_txt = left.get(li).cloned().unwrap_or_default();
                    side_rows.push(SideRow {
                        kind: RowKind::Delete,
                        hunk_id: Some(hunk_id),
                        left_line_no: Some(li + 1),
                        right_line_no: None,
                        left_text: l_txt,
                        right_text: String::new(),
                        left_spans: Vec::new(),
                        right_spans: Vec::new(),
                    });
                    stats.removed += 1;
                    h_removed += 1;
                }

                for &ri in inss.iter().skip(paired) {
                    let r_txt = right.get(ri).cloned().unwrap_or_default();
                    side_rows.push(SideRow {
                        kind: RowKind::Insert,
                        hunk_id: Some(hunk_id),
                        left_line_no: None,
                        right_line_no: Some(ri + 1),
                        left_text: String::new(),
                        right_text: r_txt,
                        left_spans: Vec::new(),
                        right_spans: Vec::new(),
                    });
                    stats.added += 1;
                    h_added += 1;
                }

                let side_row_count = side_rows.len() - first_side_row;
                let l_rng = format_line_range(hunk_l_start, dels.len());
                let r_rng = format_line_range(hunk_r_start, inss.len());
                let label = format!("#{} L{} -> R{}", hunk_id + 1, l_rng, r_rng);
                let summary = format!(
                    "+{} -{} ~{} (L{}..R{})",
                    h_added, h_removed, h_changed, l_rng, r_rng
                );

                hunks.push(Hunk {
                    id: hunk_id,
                    left_start: hunk_l_start,
                    left_count: dels.len(),
                    right_start: hunk_r_start,
                    right_count: inss.len(),
                    first_side_row,
                    side_row_count,
                    first_unified_row: 0,
                    added: h_added,
                    removed: h_removed,
                    changed: h_changed,
                    label,
                    summary,
                });
            }
        }
    }

    let unified_rows = build_unified_rows(left, right, left_name, right_name, &mut hunks);

    DiffResult {
        side_rows,
        unified_rows,
        hunks,
        stats,
    }
}

fn build_unified_rows(
    left: &[String],
    right: &[String],
    left_name: &str,
    right_name: &str,
    hunks: &mut [Hunk],
) -> Vec<UnifiedRow> {
    let mut rows: Vec<UnifiedRow> = Vec::new();
    rows.push(UnifiedRow {
        kind: UnifiedRowKind::FileHeader,
        hunk_id: None,
        left_line_no: None,
        right_line_no: None,
        text: format!("--- a/{}", left_name),
    });
    rows.push(UnifiedRow {
        kind: UnifiedRowKind::FileHeader,
        hunk_id: None,
        left_line_no: None,
        right_line_no: None,
        text: format!("+++ b/{}", right_name),
    });

    if hunks.is_empty() {
        return rows;
    }

    // Group hunks whose surrounding UNIFIED_CONTEXT windows touch or overlap
    let mut g_start = 0usize;
    while g_start < hunks.len() {
        let mut g_end = g_start;
        while g_end + 1 < hunks.len() {
            let cur_l_end = hunks[g_end].left_start + hunks[g_end].left_count;
            let next_l_start = hunks[g_end + 1].left_start;
            let cur_r_end = hunks[g_end].right_start + hunks[g_end].right_count;
            let next_r_start = hunks[g_end + 1].right_start;
            if next_l_start.saturating_sub(cur_l_end) <= UNIFIED_CONTEXT * 2
                && next_r_start.saturating_sub(cur_r_end) <= UNIFIED_CONTEXT * 2
            {
                g_end += 1;
            } else {
                break;
            }
        }

        let ctx_l_start = hunks[g_start].left_start.saturating_sub(UNIFIED_CONTEXT);
        let ctx_r_start = hunks[g_start].right_start.saturating_sub(UNIFIED_CONTEXT);
        let ctx_l_end = (hunks[g_end].left_start + hunks[g_end].left_count + UNIFIED_CONTEXT)
            .min(left.len());
        let ctx_r_end = (hunks[g_end].right_start + hunks[g_end].right_count + UNIFIED_CONTEXT)
            .min(right.len());

        let old_count = ctx_l_end.saturating_sub(ctx_l_start);
        let new_count = ctx_r_end.saturating_sub(ctx_r_start);
        let old_start_1 = if old_count == 0 {
            ctx_l_start
        } else {
            ctx_l_start + 1
        };
        let new_start_1 = if new_count == 0 {
            ctx_r_start
        } else {
            ctx_r_start + 1
        };

        let header_row_idx = rows.len();
        rows.push(UnifiedRow {
            kind: UnifiedRowKind::HunkHeader,
            hunk_id: Some(hunks[g_start].id),
            left_line_no: None,
            right_line_no: None,
            text: format!(
                "@@ -{},{} +{},{} @@",
                old_start_1, old_count, new_start_1, new_count
            ),
        });

        let mut cl = ctx_l_start;
        let mut cr = ctx_r_start;

        for h in hunks[g_start..=g_end].iter_mut() {
            // Leading context before this hunk
            while cl < h.left_start && cr < h.right_start {
                let text = left.get(cl).cloned().unwrap_or_default();
                rows.push(UnifiedRow {
                    kind: UnifiedRowKind::Context,
                    hunk_id: None,
                    left_line_no: Some(cl + 1),
                    right_line_no: Some(cr + 1),
                    text: format!(" {}", text),
                });
                cl += 1;
                cr += 1;
            }

            // Record first unified row for this hunk (header for first hunk in group, else first diff line)
            h.first_unified_row = if h.id == g_start {
                header_row_idx
            } else {
                rows.len()
            };

            // Deleted lines
            for li in h.left_start..h.left_start + h.left_count {
                let text = left.get(li).cloned().unwrap_or_default();
                rows.push(UnifiedRow {
                    kind: UnifiedRowKind::Delete,
                    hunk_id: Some(h.id),
                    left_line_no: Some(li + 1),
                    right_line_no: None,
                    text: format!("-{}", text),
                });
            }
            cl = h.left_start + h.left_count;

            // Inserted lines
            for ri in h.right_start..h.right_start + h.right_count {
                let text = right.get(ri).cloned().unwrap_or_default();
                rows.push(UnifiedRow {
                    kind: UnifiedRowKind::Insert,
                    hunk_id: Some(h.id),
                    left_line_no: None,
                    right_line_no: Some(ri + 1),
                    text: format!("+{}", text),
                });
            }
            cr = h.right_start + h.right_count;
        }

        // Trailing context after last hunk in group
        while cl < ctx_l_end && cr < ctx_r_end {
            let text = left.get(cl).cloned().unwrap_or_default();
            rows.push(UnifiedRow {
                kind: UnifiedRowKind::Context,
                hunk_id: None,
                left_line_no: Some(cl + 1),
                right_line_no: Some(cr + 1),
                text: format!(" {}", text),
            });
            cl += 1;
            cr += 1;
        }

        g_start = g_end + 1;
    }

    rows
}

/// Render standard unified patch text (`--- a/...`, `+++ b/...`, `@@ ... @@`).
/// Returns empty string when there are no differences.
pub fn format_unified_patch(diff: &DiffResult) -> String {
    if diff.hunks.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for row in &diff.unified_rows {
        out.push_str(&row.text);
        out.push('\n');
    }
    out
}

/// Apply a single hunk from Left -> Right (mutating `right` in place).
/// Returns `true` if the hunk range was valid and applied.
pub fn apply_hunk_left_to_right(left: &[String], right: &mut Vec<String>, hunk: &Hunk) -> bool {
    let l_end = hunk.left_start.saturating_add(hunk.left_count);
    let r_end = hunk.right_start.saturating_add(hunk.right_count);
    if l_end > left.len() || r_end > right.len() {
        return false;
    }
    let replacement: Vec<String> = left[hunk.left_start..l_end].to_vec();
    right.splice(hunk.right_start..r_end, replacement);
    true
}

/// Apply a single hunk from Right -> Left (mutating `left` in place).
/// Returns `true` if the hunk range was valid and applied.
pub fn apply_hunk_right_to_left(left: &mut Vec<String>, right: &[String], hunk: &Hunk) -> bool {
    let l_end = hunk.left_start.saturating_add(hunk.left_count);
    let r_end = hunk.right_start.saturating_add(hunk.right_count);
    if l_end > left.len() || r_end > right.len() {
        return false;
    }
    let replacement: Vec<String> = right[hunk.right_start..r_end].to_vec();
    left.splice(hunk.left_start..l_end, replacement);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn myers_diff_handles_large_unrelated_inputs_safely_via_fallback() {
        let left: Vec<String> = (0..300).map(|i| format!("left_line_{}", i)).collect();
        let right: Vec<String> = (0..300).map(|i| format!("right_line_{}", i)).collect();
        let res = compute_diff(&left, &right, "big_a.txt", "big_b.txt", false);
        assert_eq!(res.hunks.len(), 1);
        assert_eq!(res.stats.changed, 300);
        assert_eq!(res.stats.equal, 0);
    }

    #[test]
    fn unified_hunk_headers_match_exact_old_and_new_line_counts() {
        let mut left: Vec<String> = (1..=30).map(|i| format!("line {}", i)).collect();
        let mut right = left.clone();
        // Create two well-separated hunks (> 2 * UNIFIED_CONTEXT apart)
        right[2] = String::from("line 3 modified");
        right.insert(3, String::from("inserted line 3b"));
        left[22] = String::from("line 23 deleted only on right");
        right.remove(23); // shifts because of insert above

        let res = compute_diff(&left, &right, "a.txt", "b.txt", false);
        assert!(res.hunks.len() >= 2);
        let patch = format_unified_patch(&res);
        assert!(patch.starts_with("--- a/a.txt\n+++ b/b.txt\n"));

        // Verify every @@ -os,oc +ns,nc @@ header matches actual emitted -, +, and space rows
        let mut i = 0usize;
        let rows = &res.unified_rows;
        let mut header_count = 0usize;
        while i < rows.len() {
            if rows[i].kind == UnifiedRowKind::HunkHeader {
                header_count += 1;
                let hdr = &rows[i].text;
                let inner = hdr.trim_start_matches("@@ ").trim_end_matches(" @@");
                let parts: Vec<&str> = inner.split(' ').collect();
                assert_eq!(parts.len(), 2);
                let old_cnt: usize = parts[0].split(',').nth(1).unwrap().parse().unwrap();
                let new_cnt: usize = parts[1].split(',').nth(1).unwrap().parse().unwrap();

                let mut seen_old = 0usize;
                let mut seen_new = 0usize;
                i += 1;
                while i < rows.len() && rows[i].kind != UnifiedRowKind::HunkHeader {
                    match rows[i].kind {
                        UnifiedRowKind::Context => {
                            seen_old += 1;
                            seen_new += 1;
                        }
                        UnifiedRowKind::Delete => seen_old += 1,
                        UnifiedRowKind::Insert => seen_new += 1,
                        _ => {}
                    }
                    i += 1;
                }
                assert_eq!(seen_old, old_cnt, "old count mismatch for header {}", hdr);
                assert_eq!(seen_new, new_cnt, "new count mismatch for header {}", hdr);
            } else {
                i += 1;
            }
        }
        assert_eq!(header_count, 2, "expected 2 separated unified @@ blocks");
    }

    #[test]
    fn split_and_join_roundtrip_crlf_and_empty() {
        assert!(split_lines("").is_empty());
        assert_eq!(join_lines(&[]), "");
        let lines = split_lines("alpha\r\nbeta\r\ngamma\r\n");
        assert_eq!(lines, vec!["alpha", "beta", "gamma"]);
        assert_eq!(join_lines(&lines), "alpha\nbeta\ngamma\n");
    }
}
