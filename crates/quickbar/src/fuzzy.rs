//! Raycast-style fuzzy subsequence matcher and multi-field ranker (no_std, zero-float).

use alloc::vec::Vec;

/// Result of matching a query against a candidate text string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// Higher score means a better match.
    pub score: i32,
    /// Character indices (0-based in `target.chars()`) that matched the query.
    pub matched_chars: Vec<usize>,
}

#[inline]
fn fold_char(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c
    }
}

#[inline]
fn is_separator(c: char) -> bool {
    matches!(c, ' ' | '/' | '\\' | '-' | '_' | '.' | ':' | '(' | '[')
}

/// Perform case-insensitive subsequence fuzzy matching on `target` for `query`.
///
/// Prefers:
/// - Exact equality & prefix matches
/// - Contiguous substring runs
/// - Matches at word boundaries or camelCase transitions
/// - Shorter targets and earlier start positions
pub fn fuzzy_match(query: &str, target: &str) -> Option<FuzzyMatch> {
    let q: Vec<char> = query
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold_char)
        .collect();
    if q.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            matched_chars: Vec::new(),
        });
    }

    let raw_t: Vec<char> = target.chars().collect();
    if raw_t.len() < q.len() {
        return None;
    }
    let fold_t: Vec<char> = raw_t.iter().copied().map(fold_char).collect();

    // Fast path: check exact substring match first so contiguous runs always win over
    // scattered earlier single characters (e.g. "term" in "Terminal" vs scattered t..e..r..m).
    let mut best_positions: Option<Vec<usize>> = None;
    let mut best_score: i32 = i32::MIN;

    // Strategy A: exact contiguous substring search (try all occurrences, pick highest boundary score)
    if q.len() <= fold_t.len() {
        let limit = fold_t.len() - q.len();
        for start in 0..=limit {
            if fold_t[start..start + q.len()] == q[..] {
                let positions: Vec<usize> = (start..start + q.len()).collect();
                let mut sc = score_positions(&raw_t, &positions);
                sc += 65; // strong contiguous substring bonus
                if start == 0 {
                    sc += 50; // prefix bonus
                    if q.len() == fold_t.len() {
                        sc += 80; // exact full-string match
                    }
                }
                if sc > best_score {
                    best_score = sc;
                    best_positions = Some(positions);
                }
            }
        }
    }

    // Strategy B & C: greedy subsequence scans from every matching start position
    // mode 0 = prefer consecutive/boundary, mode 1 = prefer word boundary first (great for acronyms like "fmos" -> "Free Mod OS")
    for mode in 0..2 {
        for start in 0..fold_t.len() {
            if fold_t[start] != q[0] {
                continue;
            }
            if fold_t.len() - start < q.len() {
                break;
            }
            let mut pos = Vec::with_capacity(q.len());
            pos.push(start);
            let mut ti = start + 1;
            let mut qi = 1;
            while qi < q.len() && ti < fold_t.len() {
                let mut chosen = None;
                let mut fallback = None;
                for look in ti..fold_t.len() {
                    if fold_t[look] == q[qi] {
                        if fallback.is_none() {
                            fallback = Some(look);
                        }
                        let is_consec = look == *pos.last().unwrap_or(&0) + 1;
                        let is_bound = is_boundary(&raw_t, look);
                        let good = if mode == 0 {
                            is_consec || is_bound
                        } else {
                            is_bound
                        };
                        if good {
                            chosen = Some(look);
                            break;
                        }
                        if look > ti + 12 {
                            break;
                        }
                    }
                }
                if let Some(idx) = chosen.or(fallback) {
                    pos.push(idx);
                    ti = idx + 1;
                    qi += 1;
                } else {
                    break;
                }
            }
            if pos.len() == q.len() {
                let sc = score_positions(&raw_t, &pos);
                if sc > best_score {
                    best_score = sc;
                    best_positions = Some(pos);
                }
            }
        }
    }

    best_positions.map(|matched_chars| FuzzyMatch {
        score: best_score,
        matched_chars,
    })
}

fn is_boundary(raw_t: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = raw_t[idx - 1];
    let cur = raw_t[idx];
    is_separator(prev) || (prev.is_ascii_lowercase() && cur.is_ascii_uppercase())
}

fn score_positions(raw_t: &[char], pos: &[usize]) -> i32 {
    if pos.is_empty() {
        return 0;
    }
    let mut score: i32 = 100;
    let mut streak: i32 = 0;

    for (i, &idx) in pos.iter().enumerate() {
        if is_boundary(raw_t, idx) {
            score += 24;
        }
        if idx == 0 {
            score += 18;
        }
        if i > 0 {
            let gap = idx.saturating_sub(pos[i - 1] + 1);
            if gap == 0 {
                streak += 1;
                score += 18 + (streak.min(6) * 4);
            } else {
                streak = 0;
                score -= (gap.min(18) as i32) * 2;
            }
        }
    }

    // Earlier start position and tighter target length win ties
    score -= (pos[0].min(32) as i32) * 2;
    score -= (raw_t.len().min(64) as i32) / 2;
    score
}

/// Multi-field fuzzy scoring: title (highest weight, preserves matched character highlights),
/// alias/trigger (high weight), subtitle (medium), and keywords (supporting).
pub fn score_multi_field(
    query: &str,
    title: &str,
    alias: &str,
    subtitle: &str,
    keywords: &str,
) -> Option<FuzzyMatch> {
    let q_trim = query.trim();
    if q_trim.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            matched_chars: Vec::new(),
        });
    }

    let mut best_score: Option<i32> = None;
    let mut title_indices: Vec<usize> = Vec::new();

    if let Some(m) = fuzzy_match(q_trim, title) {
        let boosted = m.score + 60;
        best_score = Some(boosted);
        title_indices = m.matched_chars;
    }

    if !alias.is_empty() {
        if let Some(m) = fuzzy_match(q_trim, alias) {
            let boosted = m.score + 55;
            if best_score.map_or(true, |b| boosted > b) {
                best_score = Some(boosted);
            }
        }
    }

    if !subtitle.is_empty() {
        if let Some(m) = fuzzy_match(q_trim, subtitle) {
            let boosted = m.score + 15;
            if best_score.map_or(true, |b| boosted > b) {
                best_score = Some(boosted);
            }
        }
    }

    if !keywords.is_empty() {
        if let Some(m) = fuzzy_match(q_trim, keywords) {
            let boosted = m.score;
            if best_score.map_or(true, |b| boosted > b) {
                best_score = Some(boosted);
            }
        }
    }

    // Multi-token AND fallback: every whitespace-separated query token matches somewhere in combined text
    if best_score.is_none() && q_trim.contains(' ') {
        let mut combined_score: i32 = 0;
        let mut all_hit = true;
        for tok in q_trim.split_whitespace() {
            let mut tok_best: Option<i32> = None;
            for (field, bonus) in [(title, 35), (alias, 30), (subtitle, 10), (keywords, 0)] {
                if !field.is_empty() {
                    if let Some(m) = fuzzy_match(tok, field) {
                        let sc = m.score + bonus;
                        if tok_best.map_or(true, |b| sc > b) {
                            tok_best = Some(sc);
                        }
                    }
                }
            }
            if let Some(sc) = tok_best {
                combined_score += sc / 2;
            } else {
                all_hit = false;
                break;
            }
        }
        if all_hit {
            best_score = Some(combined_score);
        }
    }

    best_score.map(|score| FuzzyMatch {
        score,
        matched_chars: title_indices,
    })
}
