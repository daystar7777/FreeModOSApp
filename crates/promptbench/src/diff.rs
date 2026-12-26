//! PromptBench — Pure-integer word-level LCS diff engine.
//! Highlights Equal, Removed (rose), Added (emerald green), and Changed (amber)
//! tokens between Variant A and Variant B while preserving line breaks.

use alloc::{string::String, vec, vec::Vec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Removed,
    Added,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffToken {
    pub text: String,
    pub kind: DiffKind,
    pub newline_after: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffResult {
    pub tokens_a: Vec<DiffToken>,
    pub tokens_b: Vec<DiffToken>,
    pub equal_count: usize,
    pub added_count: usize,
    pub removed_count: usize,
    pub changed_count: usize,
}

#[derive(Debug, Clone)]
struct RawWord {
    text: String,
    newline_after: bool,
}

/// Split text into word tokens while marking line endings so multiline code/JSON stays readable.
fn tokenize_words(text: &str) -> Vec<RawWord> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    let last_line = lines.len().saturating_sub(1);
    for (li, line) in lines.iter().enumerate() {
        let mut words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() && li < last_line {
            // Preserve blank line break on previous token if any
            if let Some(prev) = out.last_mut() {
                let p: &mut RawWord = prev;
                p.newline_after = true;
            }
            continue;
        }
        let last_w = words.len().saturating_sub(1);
        for (wi, w) in words.drain(..).enumerate() {
            out.push(RawWord {
                text: String::from(w),
                newline_after: wi == last_w && li < last_line,
            });
        }
    }
    out
}

/// Compute a word-level diff between Variant A and Variant B.
/// Adjacent `Removed` + `Added` segments are paired as `Changed` (amber) so
/// substitutions pop clearly alongside pure additions (green) and deletions (rose).
pub fn compute_word_diff(a: &str, b: &str) -> DiffResult {
    const MAX_LCS_WORDS: usize = 160;
    let wa = tokenize_words(a);
    let wb = tokenize_words(b);

    let n = wa.len();
    let m = wb.len();

    // Fast path for huge texts: cap LCS matrix to keep memory & latency tiny on bare metal
    let lcs_n = n.min(MAX_LCS_WORDS);
    let lcs_m = m.min(MAX_LCS_WORDS);

    // Flat heap-allocated DP table: (lcs_n + 1) * (lcs_m + 1) u16
    let cols = lcs_m + 1;
    let mut dp = vec![0u16; (lcs_n + 1) * cols];
    for i in (0..lcs_n).rev() {
        for j in (0..lcs_m).rev() {
            let idx = i * cols + j;
            dp[idx] = if wa[i].text == wb[j].text {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                let d1 = dp[(i + 1) * cols + j];
                let d2 = dp[i * cols + (j + 1)];
                if d1 >= d2 { d1 } else { d2 }
            };
        }
    }

    // Reconstruct raw alignment ops: 0 = Equal, 1 = DelA, 2 = InsB
    #[derive(Clone, Copy)]
    enum Op {
        Eq(usize, usize),
        Del(usize),
        Ins(usize),
    }
    let mut ops: Vec<Op> = Vec::with_capacity(n + m);
    let mut i = 0;
    let mut j = 0;
    while i < lcs_n && j < lcs_m {
        if wa[i].text == wb[j].text {
            ops.push(Op::Eq(i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            ops.push(Op::Del(i));
            i += 1;
        } else {
            ops.push(Op::Ins(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Del(i));
        i += 1;
    }
    while j < m {
        ops.push(Op::Ins(j));
        j += 1;
    }

    // Pair adjacent runs of Del + Ins into Changed (amber), remaining Del -> Removed (rose), Ins -> Added (green)
    let mut tokens_a: Vec<DiffToken> = Vec::with_capacity(n);
    let mut tokens_b: Vec<DiffToken> = Vec::with_capacity(m);
    let mut equal_count = 0usize;
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut changed_count = 0usize;

    let mut k = 0;
    while k < ops.len() {
        match ops[k] {
            Op::Eq(ia, ib) => {
                tokens_a.push(DiffToken {
                    text: wa[ia].text.clone(),
                    kind: DiffKind::Equal,
                    newline_after: wa[ia].newline_after,
                });
                tokens_b.push(DiffToken {
                    text: wb[ib].text.clone(),
                    kind: DiffKind::Equal,
                    newline_after: wb[ib].newline_after,
                });
                equal_count += 1;
                k += 1;
            }
            Op::Del(_) | Op::Ins(_) => {
                let mut dels = Vec::new();
                let mut inss = Vec::new();
                while k < ops.len() {
                    match ops[k] {
                        Op::Del(ia) => {
                            dels.push(ia);
                            k += 1;
                        }
                        Op::Ins(ib) => {
                            inss.push(ib);
                            k += 1;
                        }
                        Op::Eq(_, _) => break,
                    }
                }
                let paired = dels.len().min(inss.len());
                changed_count += paired;
                for (di, &ia) in dels.iter().enumerate() {
                    let kind = if di < paired {
                        DiffKind::Changed
                    } else {
                        removed_count += 1;
                        DiffKind::Removed
                    };
                    tokens_a.push(DiffToken {
                        text: wa[ia].text.clone(),
                        kind,
                        newline_after: wa[ia].newline_after,
                    });
                }
                for (ii, &ib) in inss.iter().enumerate() {
                    let kind = if ii < paired {
                        DiffKind::Changed
                    } else {
                        added_count += 1;
                        DiffKind::Added
                    };
                    tokens_b.push(DiffToken {
                        text: wb[ib].text.clone(),
                        kind,
                        newline_after: wb[ib].newline_after,
                    });
                }
            }
        }
    }

    DiffResult {
        tokens_a,
        tokens_b,
        equal_count,
        added_count,
        removed_count,
        changed_count,
    }
}
