//! Shared headless CLI, AI agent working memory workflows, and Proof formatter for `fmonto.elf`.
//! Compiles identically on `no_std` FreeModOS and host `std` tests with zero floating-point math.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use fmonto::env::{Config, Env};
use fmonto_onto::io::{export_jsonl, export_nquads, import_jsonl};
use fmonto_onto::reason::Proof;
use fmonto_onto::schema::Dir;
use fmonto_onto::{
    Fact, GraphId, MatchMode, OntoOp, OntoStore, ReachStart, ScanQuery, TermId, TermVal,
    C_ACYCLIC, C_CLASS, C_TRANSITIVE, DT_STRING, GRAPH_SCHEMA, P_DATATYPE, P_INVERSE_OF, P_LABEL,
    P_SUB_CLASS, P_TYPE,
};

pub const APP_VERSION: &str = "1.0.0";
pub const DEFAULT_DB_PATH: &str = "/home/.appdata/fmonto/ONTO";
pub const DEFAULT_EXPORT_PATH: &str = "/home/.appdata/fmonto/export.jsonl";

pub fn split_args(raw: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut esc) = (Vec::new(), String::new(), None::<char>, false);
    for ch in raw.chars() {
        if esc {
            cur.push(ch);
            esc = false;
            continue;
        }
        if ch == '\\' {
            esc = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            c if c.is_ascii_whitespace() => {
                if !cur.is_empty() {
                    out.push(core::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn parse_term_arg(s: &str) -> TermVal {
    if let Some(v) = s.strip_prefix("str:") {
        TermVal::Str(String::from(v))
    } else if let Some(v) = s.strip_prefix("int:") {
        TermVal::Int(v.parse().unwrap_or(0))
    } else if let Some(v) = s.strip_prefix("bool:") {
        TermVal::Bool(v == "true" || v == "1")
    } else if let Some(v) = s.strip_prefix("ts:") {
        TermVal::Timestamp(v.parse().unwrap_or(0))
    } else {
        TermVal::Entity(String::from(s))
    }
}

pub fn format_term<E: Env>(onto: &mut OntoStore<E>, id: TermId) -> String {
    match onto.get_term(id).ok().flatten() {
        Some(m) => match m.val {
            TermVal::Entity(s) => s,
            TermVal::Str(s) => format!("\"{s}\""),
            TermVal::Int(n) => format!("{n}"),
            TermVal::Bool(b) => format!("{b}"),
            TermVal::Timestamp(ms) => format!("ts:{ms}"),
            TermVal::Bytes(b) => format!("bytes({})", b.len()),
        },
        None => format!("#{id}"),
    }
}

pub fn format_proof<E: Env>(onto: &mut OntoStore<E>, proof: &Proof, depth: usize) -> String {
    let pad = "  ".repeat(depth);
    match proof {
        Proof::Stored(f) => format!(
            "{pad}[stored g={} {} {} {}]\n",
            format_term(onto, f.key.g),
            format_term(onto, f.key.s),
            format_term(onto, f.key.p),
            format_term(onto, f.key.o),
        ),
        Proof::PropRule { chain, base } => {
            let mut s = format!("{pad}[PropRule {:?}]\n", chain);
            s.push_str(&format_proof(onto, base, depth + 1));
            s
        }
        Proof::Transitive { prop, dir, steps } => {
            let mut s = format!(
                "{pad}[Transitive {} {dir:?} ({} steps)]\n",
                format_term(onto, *prop),
                steps.len()
            );
            for st in steps {
                s.push_str(&format_proof(onto, st, depth + 1));
            }
            s
        }
        Proof::ClassRule { chain, base } => {
            let mut s = format!("{pad}[ClassRule {:?}]\n", chain);
            s.push_str(&format_proof(onto, base, depth + 1));
            s
        }
        Proof::DomainInfer { prop, fact } => {
            let mut s = format!("{pad}[DomainInfer {}]\n", format_term(onto, *prop));
            s.push_str(&format_proof(onto, fact, depth + 1));
            s
        }
        Proof::RangeInfer { prop, fact } => {
            let mut s = format!("{pad}[RangeInfer {}]\n", format_term(onto, *prop));
            s.push_str(&format_proof(onto, fact, depth + 1));
            s
        }
    }
}

/// Seeds the built-in AI Agent Working Memory & Knowledge Graph ontology schema.
pub fn init_agent_schema<E: Env>(onto: &mut OntoStore<E>) -> Result<u64, String> {
    let c_item = onto
        .intern_term(TermVal::Entity("mem:Item".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let c_dec = onto
        .intern_term(TermVal::Entity("mem:Decision".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let c_note = onto
        .intern_term(TermVal::Entity("mem:Note".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let p_sup = onto
        .intern_term(TermVal::Entity("mem:supersedes".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let p_sup_by = onto
        .intern_term(TermVal::Entity("mem:supersededBy".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let p_sum = onto
        .intern_term(TermVal::Entity("mem:summary".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let p_dep = onto
        .intern_term(TermVal::Entity("kg:dependsOn".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let p_req_by = onto
        .intern_term(TermVal::Entity("kg:requiredBy".into()), 0, 0)
        .map_err(|e| format!("{e:?}"))?;
    let rep = onto
        .commit(
            &[
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_item, P_TYPE, C_CLASS)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_dec, P_SUB_CLASS, c_item)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, c_note, P_SUB_CLASS, c_item)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup, P_TYPE, C_TRANSITIVE)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup, P_TYPE, C_ACYCLIC)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sup_by, P_INVERSE_OF, p_sup)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_sum, P_DATATYPE, DT_STRING)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_dep, P_TYPE, C_TRANSITIVE)),
                OntoOp::Assert(Fact::live(GRAPH_SCHEMA, p_req_by, P_INVERSE_OF, p_dep)),
            ],
            b"fmonto:schema",
        )
        .map_err(|e| format!("{e:?}"))?;
    Ok(rep.commit_no)
}

/// Executes one CLI command against `make_env(db_path)` and returns `(exit_code, stdout_text)`.
pub fn exec_cli<E, F, R>(
    args: &[String],
    mut make_env: F,
    mut read_file_str: R,
) -> (i32, String)
where
    E: Env + Clone,
    F: FnMut(&str) -> E,
    R: FnMut(&str) -> Result<String, String>,
{
    let mut db = String::from(DEFAULT_DB_PATH);
    let mut pos: Vec<String> = Vec::new();
    let mut raw_only = false;
    let mut rev_dir = false;
    let mut depth = 4u32;
    let mut mode = MatchMode::Contains;
    let mut fmt_nq = false;
    let mut supersedes: Option<String> = None;
    let (mut fs_opt, mut fp_opt, mut fo_opt) = (None::<String>, None::<String>, None::<String>);

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db = args[i + 1].clone();
                i += 2;
            }
            "--mode" if i + 1 < args.len() => {
                mode = match args[i + 1].as_str() {
                    "exact" => MatchMode::Exact,
                    "prefix" => MatchMode::Prefix,
                    _ => MatchMode::Contains,
                };
                i += 2;
            }
            "--depth" if i + 1 < args.len() => {
                depth = args[i + 1].parse().unwrap_or(4);
                i += 2;
            }
            "--format" if i + 1 < args.len() => {
                fmt_nq = args[i + 1] == "nquads";
                i += 2;
            }
            "--supersedes" if i + 1 < args.len() => {
                supersedes = Some(args[i + 1].clone());
                i += 2;
            }
            "--s" if i + 1 < args.len() => {
                fs_opt = Some(args[i + 1].clone());
                i += 2;
            }
            "--p" if i + 1 < args.len() => {
                fp_opt = Some(args[i + 1].clone());
                i += 2;
            }
            "--o" if i + 1 < args.len() => {
                fo_opt = Some(args[i + 1].clone());
                i += 2;
            }
            "--raw" => {
                raw_only = true;
                i += 1;
            }
            "--rev" => {
                rev_dir = true;
                i += 1;
            }
            other => {
                pos.push(String::from(other));
                i += 1;
            }
        }
    }

    let cmd = pos.first().map(String::as_str).unwrap_or("help");
    if cmd == "version" || cmd == "--version" {
        return (
            0,
            format!("fmonto {APP_VERSION} (format v{})\n", fmonto::format::VERSION),
        );
    }
    if cmd == "help" || cmd == "--help" {
        return (
            0,
            String::from(
                "fmonto 1.0.0 — FreeModOS Ontology & AI Agent Memory\n\
                 Commands: init | assert <g> <s> <p> <o> | retract | invalidate | purge | search <q>\n\
                           scan [--s S] [--p P] [--o O] [--raw] | reach <start> <prop> [--depth N] [--rev]\n\
                           explain <s> <p> <o> | agent-remember <sess> <id> <summary> [--supersedes OLD]\n\
                           agent-recall <query> | import <jsonl> | export [--format jsonl|nquads] | stats | verify | version\n",
            ),
        );
    }

    let cfg = Config {
        log_bytes: 256 * 1024,
        ..Config::default()
    };
    let env = make_env(&db);

    if cmd == "init" {
        let mut onto = match OntoStore::create(env.clone(), cfg) {
            Ok(o) => o,
            Err(fmonto_onto::OntoError::Store(fmonto::Error::Refused(_))) => {
                match OntoStore::open(env, cfg) {
                    Ok(o) => o,
                    Err(e) => return (1, format!("ERR init-open: {e:?}\n")),
                }
            }
            Err(e) => return (1, format!("ERR init-create: {e:?}\n")),
        };
        let cno = match init_agent_schema(&mut onto) {
            Ok(c) => c,
            Err(e) => return (1, format!("ERR schema: {e}\n")),
        };
        let _ = onto.store_mut().close();
        return (0, format!("OK init db={db} version=1.0 commit={cno}\n"));
    }

    let mut onto = match OntoStore::open(env, cfg) {
        Ok(o) => o,
        Err(e) => return (1, format!("ERR open {db}: {e:?}\n")),
    };

    let res: Result<String, String> = (|| match cmd {
        "assert" | "retract" | "invalidate" | "purge" => {
            if pos.len() < 5 {
                return Err(format!("usage: {cmd} <g> <s> <p> <o>"));
            }
            let g: GraphId = onto
                .intern_term(parse_term_arg(&pos[1]), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let s = onto
                .intern_term(parse_term_arg(&pos[2]), g, 0)
                .map_err(|e| format!("{e:?}"))?;
            let p = onto
                .intern_term(parse_term_arg(&pos[3]), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let o = onto
                .intern_term(parse_term_arg(&pos[4]), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let f = Fact::live(g, s, p, o);
            let op = match cmd {
                "assert" => OntoOp::Assert(f),
                "retract" => OntoOp::Retract(f.key),
                "invalidate" => OntoOp::Invalidate(f.key),
                _ => OntoOp::Purge(f.key),
            };
            let rep = onto
                .commit(&[op], cmd.as_bytes())
                .map_err(|e| format!("{e:?}"))?;
            if cmd == "purge" {
                let _ = onto.store_mut().flush_background();
            }
            Ok(format!(
                "OK {cmd} commit={} warnings={}\n",
                rep.commit_no,
                rep.warnings.len()
            ))
        }
        "agent-remember" => {
            if pos.len() < 4 {
                return Err(String::from(
                    "usage: agent-remember <session> <id> <summary> [--supersedes OLD]",
                ));
            }
            let g = onto
                .intern_term(TermVal::Entity(format!("agent:{}", pos[1])), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let item = onto
                .intern_term(TermVal::Entity(pos[2].clone()), g, 0)
                .map_err(|e| format!("{e:?}"))?;
            let sum = onto
                .intern_term(TermVal::Str(pos[3].clone()), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let c_dec = onto
                .intern_term(TermVal::Entity("mem:Decision".into()), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let p_sum = onto
                .intern_term(TermVal::Entity("mem:summary".into()), 0, 0)
                .map_err(|e| format!("{e:?}"))?;
            let mut ops = vec![
                OntoOp::Assert(Fact::live(g, item, P_TYPE, c_dec)),
                OntoOp::Assert(Fact::live(g, item, P_LABEL, sum)),
                OntoOp::Assert(Fact::live(g, item, p_sum, sum)),
            ];
            if let Some(old_s) = supersedes {
                let old_id = onto
                    .intern_term(TermVal::Entity(old_s), 0, 0)
                    .map_err(|e| format!("{e:?}"))?;
                let p_sup = onto
                    .intern_term(TermVal::Entity("mem:supersedes".into()), 0, 0)
                    .map_err(|e| format!("{e:?}"))?;
                ops.push(OntoOp::Assert(Fact::live(g, item, p_sup, old_id)));
            }
            let rep = onto
                .commit(&ops, b"agent:remember")
                .map_err(|e| format!("{e:?}"))?;
            Ok(format!("OK remembered id={} commit={}\n", pos[2], rep.commit_no))
        }
        "agent-recall" => {
            let q = pos.get(1).map(String::as_str).unwrap_or("");
            let c_item = onto
                .lookup_term(&TermVal::Entity("mem:Item".into()))
                .map_err(|e| format!("{e:?}"))?;
            let hits = onto
                .search(q, MatchMode::Contains, true, c_item, 32)
                .map_err(|e| format!("{e:?}"))?;
            let p_sup_by = onto
                .lookup_term(&TermVal::Entity("mem:supersededBy".into()))
                .map_err(|e| format!("{e:?}"))?;
            let mut out = format!("OK recall count={} commit={}\n", hits.rows.len(), hits.commit);
            for m in hits.rows {
                let lbl = format_term(&mut onto, m.id);
                let mut sup_s = String::new();
                if let Some(ps) = p_sup_by {
                    let sc = onto
                        .scan(&ScanQuery {
                            s: Some(m.id),
                            p: Some(ps),
                            include_inferred: true,
                            ..ScanQuery::default()
                        })
                        .map_err(|e| format!("{e:?}"))?;
                    if !sc.rows.is_empty() {
                        let names: Vec<String> =
                            sc.rows.iter().map(|r| format_term(&mut onto, r.o)).collect();
                        sup_s = format!(" [supersededBy: {}]", names.join(","));
                    }
                }
                out.push_str(&format!("  - {lbl}{sup_s}\n"));
            }
            Ok(out)
        }
        "search" => {
            let q = pos.get(1).map(String::as_str).unwrap_or("");
            let hits = onto
                .search(q, mode, true, None, 64)
                .map_err(|e| format!("{e:?}"))?;
            let mut out = format!("OK search count={} commit={}\n", hits.rows.len(), hits.commit);
            for m in hits.rows {
                out.push_str(&format!("  #{} {}\n", m.id, format_term(&mut onto, m.id)));
            }
            Ok(out)
        }
        "scan" => {
            let s = match fs_opt {
                Some(ref x) => onto
                    .lookup_term(&parse_term_arg(x))
                    .map_err(|e| format!("{e:?}"))?,
                None => None,
            };
            let p = match fp_opt {
                Some(ref x) => onto
                    .lookup_term(&parse_term_arg(x))
                    .map_err(|e| format!("{e:?}"))?,
                None => None,
            };
            let o = match fo_opt {
                Some(ref x) => onto
                    .lookup_term(&parse_term_arg(x))
                    .map_err(|e| format!("{e:?}"))?,
                None => None,
            };
            let res = onto
                .scan(&ScanQuery {
                    s,
                    p,
                    o,
                    include_inferred: !raw_only,
                    with_proof: false,
                    limit: 128,
                    ..ScanQuery::default()
                })
                .map_err(|e| format!("{e:?}"))?;
            let mut out = format!("OK scan rows={} commit={}\n", res.rows.len(), res.commit);
            for r in res.rows {
                out.push_str(&format!(
                    "  {} {} {} ({:?})\n",
                    format_term(&mut onto, r.s),
                    format_term(&mut onto, r.p),
                    format_term(&mut onto, r.o),
                    r.origin
                ));
            }
            Ok(out)
        }
        "reach" => {
            if pos.len() < 3 {
                return Err(String::from(
                    "usage: reach <start> <prop> [--depth N] [--rev]",
                ));
            }
            let sid = onto
                .lookup_term(&parse_term_arg(&pos[1]))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("start not found")?;
            let pid = onto
                .lookup_term(&parse_term_arg(&pos[2]))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("prop not found")?;
            let dir = if rev_dir { Dir::Rev } else { Dir::Fwd };
            let res = onto
                .reach(
                    ReachStart::Nodes(vec![sid]),
                    &[pid],
                    dir,
                    depth,
                    None,
                    true,
                    false,
                    128,
                )
                .map_err(|e| format!("{e:?}"))?;
            let mut out = format!("OK reach rows={} commit={}\n", res.rows.len(), res.commit);
            for r in res.rows {
                out.push_str(&format!(
                    "  d={} {} (via {})\n",
                    r.depth,
                    format_term(&mut onto, r.node),
                    format_term(&mut onto, r.via)
                ));
            }
            Ok(out)
        }
        "explain" => {
            if pos.len() < 4 {
                return Err(String::from("usage: explain <s> <p> <o>"));
            }
            let sid = onto
                .lookup_term(&parse_term_arg(&pos[1]))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("s not found")?;
            let pid = onto
                .lookup_term(&parse_term_arg(&pos[2]))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("p not found")?;
            let oid = onto
                .lookup_term(&parse_term_arg(&pos[3]))
                .map_err(|e| format!("{e:?}"))?
                .ok_or("o not found")?;
            let res = onto
                .explain(sid, pid, oid, None)
                .map_err(|e| format!("{e:?}"))?;
            let mut out = format!("OK explain proofs={} commit={}\n", res.rows.len(), res.commit);
            for pr in &res.rows {
                out.push_str(&format_proof(&mut onto, pr, 1));
            }
            Ok(out)
        }
        "import" => {
            let path = pos.get(1).ok_or("usage: import <jsonl_path>")?;
            let txt = read_file_str(path)?;
            let cno = import_jsonl(&mut onto, &txt).map_err(|e| format!("{e:?}"))?;
            Ok(format!("OK import commit={cno}\n"))
        }
        "export" => {
            let mut buf = String::new();
            if fmt_nq {
                export_nquads(&mut onto, &mut buf).map_err(|e| format!("{e:?}"))?;
            } else {
                export_jsonl(&mut onto, &mut buf).map_err(|e| format!("{e:?}"))?;
            }
            Ok(buf)
        }
        "stats" => {
            let st = onto.store().stats();
            Ok(format!(
                "OK version={} commit={} blocks={} slabs={} budget={} cipher={} key_no={} reused={}\n",
                st.format_version,
                st.last_commit,
                st.image_blocks,
                st.cache_slabs_allocated,
                st.cache_budget_bytes,
                st.cipher_id,
                st.key_no,
                st.incremental_reused_blocks
            ))
        }
        "verify" => {
            let rep = onto.store_mut().verify_all_blocks();
            if rep.intact {
                Ok(format!("OK verify intact=true blocks={}\n", rep.blocks_checked))
            } else {
                Err(format!("verify FAILED: {}", rep.why))
            }
        }
        other => Err(format!("unknown command: {other}")),
    })();

    let _ = onto.store_mut().close();
    match res {
        Ok(s) => (0, s),
        Err(e) => (1, format!("ERR {e}\n")),
    }
}
