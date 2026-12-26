//! Headless agent-drivable CLI for `agentherd.elf` (Herdr + OmO + fmonto Time-Machine).
//! Enables Claude Code, Codex, Gemini, shell scripts, and host MCP to inspect and drive
//! lanes, DAG tasks, `fmos-bus` messages, checkpoints, branch forks, and `.fmsave` bridges.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use fmonto::env::Env;

use crate::model::{AgentRole, LaneState, ModelProfile, APP_VERSION, DEFAULT_BUNDLE_PATH, DEFAULT_DB_PATH};
use crate::os_bridge::OsBridge;
use crate::store::HerdController;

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

pub fn exec_cli<E, F>(
    args: &[String],
    mut make_env: F,
    bridge: &mut dyn OsBridge,
) -> (i32, String)
where
    E: Env + Clone,
    F: FnMut(&str) -> E,
{
    let mut db = String::from(DEFAULT_DB_PATH);
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--db" && i + 1 < args.len() {
            db = args[i + 1].clone();
            i += 2;
        } else {
            pos.push(args[i].clone());
            i += 1;
        }
    }

    let cmd = pos.first().map(String::as_str).unwrap_or("help");
    if cmd == "version" || cmd == "--version" {
        return (0, format!("agentherd {APP_VERSION} (fmonto v1.0 + fmos-bus)\n"));
    }
    if cmd == "help" || cmd == "--help" {
        return (
            0,
            String::from(
                "agentherd 1.0.0 — FreeModOS Multi-Agent Harness Cockpit (GUI + CLI)\n\
                 Commands:\n\
                   status                                  Summary of lanes, DAG, budget & checkpoints\n\
                   lane ls | spawn <name> <role> <profile> | approve <id> | ack <id> | prompt <id> <text>\n\
                   dag ls | add <title> | step | ultrawork [steps]\n\
                   bus probe | send <to> <topic> <body> | log\n\
                   checkpoint ls | save <name> [note] | restore <name> | fork <branch> | verify\n\
                   export [path] | import [path] | host-snapshot <name> | version\n",
            ),
        );
    }

    let env = make_env(&db);
    let mut ctrl = HerdController::new(env, &db, false);
    let mut dirty = false;

    let res: Result<String, String> = (|| match cmd {
        "status" => {
            let s = &ctrl.swarm;
            Ok(format!(
                "OK branch={} cp={} lanes={} (work={} blocked={} done={} idle={}) dag={}/{} tokens={}/{} ({}) cps={}\n",
                s.active_branch,
                s.active_checkpoint,
                s.lanes.len(),
                s.count_state(LaneState::Working),
                s.count_state(LaneState::Blocked),
                s.count_state(LaneState::Done),
                s.count_state(LaneState::Idle),
                s.done_task_count(),
                s.tasks.len(),
                s.total_tokens(),
                s.token_budget,
                s.format_cost_usd(),
                s.checkpoints.len(),
            ))
        }
        "lane" => {
            let sub = pos.get(1).map(String::as_str).unwrap_or("ls");
            match sub {
                "ls" => {
                    let mut out = format!("OK lanes={}\n", ctrl.swarm.lanes.len());
                    for l in &ctrl.swarm.lanes {
                        out.push_str(&format!(
                            "  {} [{}] {} role={} profile={} wt={} tok={}\n",
                            l.id,
                            l.state.tag(),
                            l.name,
                            l.role.name(),
                            l.profile.profile_id(),
                            l.worktree,
                            l.total_tokens(),
                        ));
                    }
                    Ok(out)
                }
                "spawn" => {
                    let name = pos.get(2).map(String::as_str);
                    let role = pos.get(3).map(|s| AgentRole::parse(s)).unwrap_or(AgentRole::Coder);
                    let prof = pos.get(4).map(|s| ModelProfile::parse(s)).unwrap_or(ModelProfile::CodexFast);
                    let id = ctrl.spawn_lane(name, role, prof)?;
                    dirty = true;
                    Ok(format!("OK spawned lane={id}\n"))
                }
                "approve" => {
                    let target = pos.get(2).ok_or("usage: lane approve <id|name>")?;
                    let idx = ctrl
                        .swarm
                        .lanes
                        .iter()
                        .position(|l| l.id == *target || l.name.eq_ignore_ascii_case(target))
                        .ok_or("lane not found")?;
                    ctrl.selected_lane = idx;
                    ctrl.approve_selected_hitl(bridge);
                    dirty = true;
                    Ok(format!("OK {}\n", ctrl.status))
                }
                "ack" => {
                    let target = pos.get(2).ok_or("usage: lane ack <id|name>")?;
                    let idx = ctrl
                        .swarm
                        .lanes
                        .iter()
                        .position(|l| l.id == *target || l.name.eq_ignore_ascii_case(target))
                        .ok_or("lane not found")?;
                    ctrl.selected_lane = idx;
                    ctrl.ack_selected_done();
                    dirty = true;
                    Ok(format!("OK {}\n", ctrl.status))
                }
                "prompt" => {
                    if pos.len() < 4 {
                        return Err(String::from("usage: lane prompt <id|name> <text>"));
                    }
                    let target = &pos[2];
                    let idx = ctrl
                        .swarm
                        .lanes
                        .iter()
                        .position(|l| l.id == *target || l.name.eq_ignore_ascii_case(target))
                        .ok_or("lane not found")?;
                    ctrl.selected_lane = idx;
                    let text = pos[3..].join(" ");
                    ctrl.send_prompt_to_selected(bridge, Some(&text));
                    dirty = true;
                    Ok(format!("OK {}\n", ctrl.status))
                }
                other => Err(format!("unknown lane subcommand: {other}")),
            }
        }
        "dag" => {
            let sub = pos.get(1).map(String::as_str).unwrap_or("ls");
            match sub {
                "ls" => {
                    let mut out = format!("OK dag={}/{}\n", ctrl.swarm.done_task_count(), ctrl.swarm.tasks.len());
                    for t in &ctrl.swarm.tasks {
                        out.push_str(&format!(
                            "  {} [{}] S{} lane={} deps=[{}] {}\n",
                            t.id,
                            t.status.tag(),
                            t.stage,
                            t.lane_id,
                            t.depends_on.join(","),
                            t.title,
                        ));
                    }
                    Ok(out)
                }
                "add" => {
                    let title = pos.get(2).map(|_| pos[2..].join(" "));
                    ctrl.add_dag_task(title.as_deref());
                    dirty = true;
                    Ok(format!("OK {}\n", ctrl.status))
                }
                "step" | "ultrawork" => {
                    let steps: usize = pos.get(2).and_then(|s| s.parse().ok()).unwrap_or(1).clamp(1, 8);
                    let mut out = String::new();
                    for _ in 0..steps {
                        ctrl.run_ultrawork_step();
                        out.push_str(&format!("  -> {}\n", ctrl.status));
                    }
                    dirty = true;
                    Ok(format!("OK ultrawork steps={steps}\n{out}"))
                }
                other => Err(format!("unknown dag subcommand: {other}")),
            }
        }
        "bus" => {
            let sub = pos.get(1).map(String::as_str).unwrap_or("probe");
            match sub {
                "probe" => {
                    ctrl.probe_fmos_bus(bridge);
                    Ok(format!("OK {}\n", ctrl.status))
                }
                "send" => {
                    if pos.len() < 5 {
                        return Err(String::from("usage: bus send <to> <topic> <body>"));
                    }
                    let body = pos[4..].join(" ");
                    let r = bridge.bus_send(&pos[2], &pos[3], &body);
                    ctrl.swarm.push_bus_message(
                        ctrl.swarm.bus_identity.clone(),
                        pos[2].clone(),
                        pos[3].clone(),
                        body,
                        r.exit_code == 0,
                    );
                    dirty = true;
                    Ok(format!("OK bus send to={} topic={} live={}\n", pos[2], pos[3], r.exit_code == 0))
                }
                "log" => {
                    let mut out = format!("OK messages={}\n", ctrl.swarm.messages.len());
                    for m in &ctrl.swarm.messages {
                        out.push_str(&format!("  #{} {} -> {} [{}] {}\n", m.seq, m.from, m.to, m.topic, m.body));
                    }
                    Ok(out)
                }
                other => Err(format!("unknown bus subcommand: {other}")),
            }
        }
        "checkpoint" | "cp" => {
            let sub = pos.get(1).map(String::as_str).unwrap_or("ls");
            match sub {
                "ls" => {
                    let mut out = format!("OK checkpoints={}\n", ctrl.swarm.checkpoints.len());
                    for cp in &ctrl.swarm.checkpoints {
                        out.push_str(&format!(
                            "  {} name={} branch={} parent={} dag={}/{} tok={}\n",
                            cp.id, cp.name, cp.branch, cp.parent_id, cp.done_tasks, cp.total_tasks, cp.total_tokens
                        ));
                    }
                    Ok(out)
                }
                "save" => {
                    let name = pos.get(2).map(String::as_str).unwrap_or("manual");
                    let note = if pos.len() > 3 { pos[3..].join(" ") } else { String::from("CLI checkpoint") };
                    let id = ctrl.save_checkpoint(name, &note)?;
                    Ok(format!("OK saved {id}\n"))
                }
                "restore" => {
                    let target = pos.get(2).ok_or("usage: checkpoint restore <id|name>")?;
                    ctrl.restore_checkpoint_by_id(target)?;
                    Ok(format!("OK {}\n", ctrl.status))
                }
                "fork" => {
                    let branch = pos.get(2).map(String::as_str);
                    let id = ctrl.fork_from_selected(branch)?;
                    Ok(format!("OK forked {id} branch={}\n", ctrl.swarm.active_branch))
                }
                "verify" => {
                    if ctrl.verify_store() {
                        Ok(format!("OK {}\n", ctrl.status))
                    } else {
                        Err(ctrl.status.clone())
                    }
                }
                other => Err(format!("unknown checkpoint subcommand: {other}")),
            }
        }
        "export" => {
            let p = pos.get(1).map(String::as_str).unwrap_or(DEFAULT_BUNDLE_PATH);
            let n = ctrl.export_bundle(bridge, Some(p))?;
            Ok(format!("OK exported {n} B -> {p}\n"))
        }
        "import" => {
            let p = pos.get(1).map(String::as_str).unwrap_or(DEFAULT_BUNDLE_PATH);
            ctrl.import_bundle(bridge, Some(p))?;
            Ok(format!("OK imported {p}\n"))
        }
        "host-snapshot" => {
            let name = pos.get(1).map(String::as_str);
            ctrl.request_host_fmsave(bridge, name);
            dirty = true;
            Ok(format!("OK {}\n", ctrl.status))
        }
        other => Err(format!("unknown command: {other}")),
    })();

    if dirty && res.is_ok() {
        let _ = ctrl.save_checkpoint("cli-autosave", "Auto-committed after CLI mutation");
    }
    ctrl.close_store();
    match res {
        Ok(s) => (0, s),
        Err(e) => (1, format!("ERR {e}\n")),
    }
}
