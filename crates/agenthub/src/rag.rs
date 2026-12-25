//! Pure integer (zero-float) local RAG document chunker & BM25-integer retrieval engine.
//! Supports bilingual Korean (`ko`) and English (`en`) queries with `[source:path]` citations.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use studio_io::FsBackend;

use crate::model::{RagChunk, RagDoc, RagHit, PRELOADED_DOCS};

const MAX_CHUNK_CHARS: usize = 360;
const CHUNK_OVERLAP_CHARS: usize = 60;
const MAX_SCAN_FILES: usize = 24;
const MAX_SCAN_FILE_BYTES: usize = 16 * 1024;
const MAX_SCAN_DEPTH: usize = 2;

/// Returns the 3 built-in FreeModOS knowledge documents.
pub fn preloaded_docs() -> Vec<RagDoc> {
    PRELOADED_DOCS
        .iter()
        .map(|&(path, title, content)| RagDoc {
            path: String::from(path),
            title: String::from(title),
            content: String::from(content),
            builtin: true,
            chunk_count: 0,
        })
        .collect()
}

/// Checks whether a filename has a supported text/code extension for local RAG indexing.
pub fn is_indexable_ext(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.ends_with(".rs")
        || lower.ends_with(".json")
}

/// Skip potentially sensitive filenames (keys/secrets/env) during automatic `/home` indexing.
fn is_sensitive_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || lower.contains("secret")
        || lower.contains("passwd")
        || lower.contains("password")
        || lower.contains("credential")
        || lower.contains(".key")
        || lower.contains("token")
        || lower.contains("id_ed25519")
        || lower.contains("id_rsa")
}

/// Scan `/home` recursively (bounded depth & file count) and add `.md`/`.txt`/`.rs`/`.json` docs.
pub fn index_home_directory<F: FsBackend>(fs: &F, docs: &mut Vec<RagDoc>) -> usize {
    // Preserve builtin docs and drop previously scanned disk docs before re-indexing
    docs.retain(|d| d.builtin);
    let mut added = 0usize;
    scan_dir_rec(fs, "/home", 0, docs, &mut added);
    added
}

fn scan_dir_rec<F: FsBackend>(
    fs: &F,
    dir: &str,
    depth: usize,
    docs: &mut Vec<RagDoc>,
    added: &mut usize,
) {
    if depth > MAX_SCAN_DEPTH || *added >= MAX_SCAN_FILES {
        return;
    }
    let Ok(mut entries) = fs.list_dir(dir) else {
        return;
    };
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    for ent in entries {
        if *added >= MAX_SCAN_FILES {
            break;
        }
        if ent.name.is_empty()
            || ent.name.starts_with('.')
            || ent.name == "apps"
            || ent.name == "apps-upstream"
        {
            continue;
        }
        let full = if dir == "/" {
            format!("/{}", ent.name)
        } else {
            format!("{dir}/{}", ent.name)
        };
        if ent.is_dir {
            scan_dir_rec(fs, &full, depth + 1, docs, added);
        } else if is_indexable_ext(&ent.name) && !is_sensitive_filename(&ent.name) {
            if docs.iter().any(|d| d.path == full) {
                continue;
            }
            if let Ok(bytes) = fs.read_file(&full, MAX_SCAN_FILE_BYTES) {
                if bytes.is_empty() {
                    continue;
                }
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    let title = extract_doc_title(&ent.name, text);
                    docs.push(RagDoc {
                        path: full,
                        title,
                        content: String::from(text),
                        builtin: false,
                        chunk_count: 0,
                    });
                    *added += 1;
                }
            }
        }
    }
}

fn extract_doc_title(filename: &str, text: &str) -> String {
    for line in text.lines().take(6) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let t = rest.trim();
            if !t.is_empty() {
                return String::from(t);
            }
        }
    }
    String::from(filename)
}

/// Chunk all `RagDoc`s into bounded overlapping segments and update `doc.chunk_count`.
pub fn build_chunks(docs: &mut [RagDoc]) -> Vec<RagChunk> {
    let mut chunks = Vec::new();
    for (doc_idx, doc) in docs.iter_mut().enumerate() {
        let before = chunks.len();
        let paragraphs: Vec<&str> = doc
            .content
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();

        let mut buf = String::new();
        let mut local_id = 0usize;

        for para in paragraphs {
            let p_chars = para.chars().count();
            if !buf.is_empty() && buf.chars().count() + p_chars + 1 > MAX_CHUNK_CHARS {
                chunks.push(RagChunk {
                    doc_idx,
                    doc_path: doc.path.clone(),
                    doc_title: doc.title.clone(),
                    chunk_id: local_id,
                    text: buf.clone(),
                });
                local_id += 1;
                buf = tail_chars(&buf, CHUNK_OVERLAP_CHARS);
                if !buf.is_empty() {
                    buf.push(' ');
                }
            }

            if p_chars > MAX_CHUNK_CHARS {
                // Split long paragraph by character windows
                let chars: Vec<char> = para.chars().collect();
                let mut start = 0usize;
                while start < chars.len() {
                    let end = (start + MAX_CHUNK_CHARS).min(chars.len());
                    let piece: String = chars[start..end].iter().collect();
                    let text = if buf.is_empty() {
                        piece
                    } else {
                        let combined = format!("{buf}{piece}");
                        buf.clear();
                        combined
                    };
                    chunks.push(RagChunk {
                        doc_idx,
                        doc_path: doc.path.clone(),
                        doc_title: doc.title.clone(),
                        chunk_id: local_id,
                        text,
                    });
                    local_id += 1;
                    if end >= chars.len() {
                        break;
                    }
                    start = end.saturating_sub(CHUNK_OVERLAP_CHARS);
                }
            } else {
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(para);
            }
        }

        if !buf.trim().is_empty() {
            chunks.push(RagChunk {
                doc_idx,
                doc_path: doc.path.clone(),
                doc_title: doc.title.clone(),
                chunk_id: local_id,
                text: buf,
            });
        }

        doc.chunk_count = chunks.len() - before;
    }
    chunks
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return String::from(s);
    }
    s.chars().skip(total - max_chars).collect()
}

fn is_hangul(ch: char) -> bool {
    let c = ch as u32;
    (0xAC00..=0xD7A3).contains(&c) || (0x3131..=0x318E).contains(&c)
}

/// Tokenize text into lowercase ASCII terms + Korean words and Hangul 2-char bigrams.
pub fn tokenize_bilingual(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut cur_hangul = false;

    let flush = |cur: &mut String, is_ko: bool, tokens: &mut Vec<String>| {
        if cur.is_empty() {
            return;
        }
        if is_ko {
            let chars: Vec<char> = cur.chars().collect();
            if chars.len() >= 2 {
                tokens.push(cur.clone());
                for w in chars.windows(2) {
                    let mut bg = String::with_capacity(6);
                    bg.push(w[0]);
                    bg.push(w[1]);
                    tokens.push(bg);
                }
            } else if chars.len() == 1 {
                tokens.push(cur.clone());
            }
        } else if cur.len() >= 2 {
            tokens.push(cur.clone());
        }
        cur.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            if cur_hangul {
                flush(&mut cur, true, &mut tokens);
                cur_hangul = false;
            }
            cur.push(ch.to_ascii_lowercase());
        } else if is_hangul(ch) {
            if !cur_hangul && !cur.is_empty() {
                flush(&mut cur, false, &mut tokens);
            }
            cur_hangul = true;
            cur.push(ch);
        } else {
            flush(&mut cur, cur_hangul, &mut tokens);
            cur_hangul = false;
        }
    }
    flush(&mut cur, cur_hangul, &mut tokens);
    tokens
}

/// Pure integer approximation of `log2(x) * 1000` for `x >= 1` (zero-float).
fn ilog2_x1000(x: u64) -> u64 {
    if x <= 1 {
        return 0;
    }
    let msb = 63 - x.leading_zeros() as u64;
    let base = 1u64 << msb;
    let frac = ((x - base).saturating_mul(1000)) / base;
    msb * 1000 + frac
}

/// Integer BM25 search across all chunks. Returns top `top_k` hits sorted by descending score.
pub fn search_bm25(chunks: &[RagChunk], query: &str, top_k: usize) -> Vec<RagHit> {
    if chunks.is_empty() || top_k == 0 {
        return Vec::new();
    }
    let raw_q = tokenize_bilingual(query);
    if raw_q.is_empty() {
        return Vec::new();
    }
    // Deduplicate query terms
    let mut q_terms: Vec<String> = Vec::new();
    for t in raw_q {
        if !q_terms.contains(&t) {
            q_terms.push(t);
        }
    }

    // Tokenize chunks once
    let mut doc_tokens: Vec<Vec<String>> = Vec::with_capacity(chunks.len());
    let mut total_len: u64 = 0;
    for ch in chunks {
        let mut combined = String::with_capacity(ch.doc_title.len() + ch.text.len() + 2);
        combined.push_str(&ch.doc_title);
        combined.push(' ');
        combined.push_str(&ch.text);
        let toks = tokenize_bilingual(&combined);
        total_len += toks.len() as u64;
        doc_tokens.push(toks);
    }

    let n_docs = chunks.len() as u64;
    let avgdl = (total_len / n_docs.max(1)).max(1);

    // Document frequency for each query term
    let mut dfs: Vec<u64> = Vec::with_capacity(q_terms.len());
    for qt in &q_terms {
        let mut df = 0u64;
        for toks in &doc_tokens {
            if toks.iter().any(|t| t == qt) {
                df += 1;
            }
        }
        dfs.push(df);
    }

    // BM25 integer constants: k1 = 1.5 (150/100), b = 0.75 (75/100)
    const K1_X100: u64 = 150;
    const B_X100: u64 = 75;
    let q_lower = query.trim().to_ascii_lowercase();

    let mut scored: Vec<(usize, u32)> = Vec::new();
    for (idx, toks) in doc_tokens.iter().enumerate() {
        let dl = (toks.len() as u64).max(1);
        let mut score_x1000: u64 = 0;

        for (ti, qt) in q_terms.iter().enumerate() {
            let mut tf = 0u64;
            for t in toks {
                if t == qt {
                    tf += 1;
                }
            }
            if tf == 0 {
                continue;
            }
            let df = dfs[ti];
            // IDF_x1000 = ilog2_x1000(((N - df + 1) * 100) / (df + 1) + 100)
            let ratio = ((n_docs.saturating_sub(df) + 1).saturating_mul(100)) / (df + 1) + 100;
            let idf_x1000 = ilog2_x1000(ratio).max(200);

            // norm_denom_x100 = tf * 100 + k1 * (100 - b + b * dl / avgdl)
            let dl_part = (100 - B_X100) + (B_X100.saturating_mul(dl)) / avgdl;
            let denom = tf.saturating_mul(100) + (K1_X100.saturating_mul(dl_part)) / 100;
            let num = tf.saturating_mul(K1_X100 + 100);
            let tf_weight_x100 = (num.saturating_mul(100)) / denom.max(1);

            score_x1000 += (idf_x1000.saturating_mul(tf_weight_x100)) / 100;
        }

        if score_x1000 > 0 {
            let ch = &chunks[idx];
            // Exact phrase / path bonus
            if !q_lower.is_empty() && q_lower.len() >= 3 {
                if ch.text.to_ascii_lowercase().contains(&q_lower)
                    || ch.doc_title.to_ascii_lowercase().contains(&q_lower)
                    || ch.doc_path.to_ascii_lowercase().contains(&q_lower)
                {
                    score_x1000 += 800;
                }
            }
            let score = (score_x1000 / 10).min(u32::MAX as u64) as u32;
            scored.push((idx, score));
        }
    }

    scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut hits = Vec::new();
    for (idx, score) in scored.into_iter().take(top_k) {
        let ch = &chunks[idx];
        let snippet = compact_snippet(&ch.text, 160);
        let citation = format!("[source:{}]", ch.doc_path);
        hits.push(RagHit {
            doc_idx: ch.doc_idx,
            doc_path: ch.doc_path.clone(),
            doc_title: ch.doc_title.clone(),
            chunk_id: ch.chunk_id,
            score,
            snippet,
            citation,
        });
    }
    hits
}

pub fn compact_snippet(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    let mut count = 0usize;
    for ch in text.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c => c,
        };
        if mapped == ' ' {
            if prev_space || out.is_empty() {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        if count >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(mapped);
        count += 1;
    }
    out
}

/// Format top-3 RAG hits into a structured context block for prompt injection.
pub fn format_rag_context_block(hits: &[RagHit]) -> String {
    if hits.is_empty() {
        return String::new();
    }
    let mut out = String::from("Attached Local Knowledge Context (cite using [source:path]):\n");
    for (i, h) in hits.iter().take(3).enumerate() {
        out.push_str(&format!(
            "{}. {} (score={}) — {}: {}\n",
            i + 1,
            h.citation,
            h.score,
            h.doc_title,
            h.snippet
        ));
    }
    out
}
