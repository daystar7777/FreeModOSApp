//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! and declarative schema generator for KeyFlux v1.0.0.
//!
//! Covers all 5 tabs (`Key Explorer`, `RESP Console`, `Pub/Sub & Streams`, `Server :6379`,
//! `Persist & Stats`) with `NID_APP_CTL` (`id=1`), `Role::ScrollArea` containers with
//! `parent_id` links, explicit `CAP_*` bits, and full zero-coordinate command control,
//! strictly bounded (`<= 52` nodes per tab, safely under `MAX_NODES = 120`).

#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{is_sensitive_command_text, KeyFluxState, StatusTone, CMD_PRESETS},
    layout::{
        FocusTarget, Hit, TypeFilter, ViewTab, DB_PILL_COUNT, PRESET_COUNT, TYPE_FILTER_COUNT,
        VISIBLE_CLIENTS, VISIBLE_CONSOLE_LINES, VISIBLE_KEYS, VISIBLE_MONITOR_ROWS,
        VISIBLE_PUBSUB_ROWS, VISIBLE_STREAM_ROWS,
    },
    store::format_bytes_human,
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_INVOKE, CAP_SELECT, CAP_TOGGLE,
    NID_APP_CTL, ST_ENABLED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED, ST_VISIBLE,
};

/// Visible console lines exposed as semantic child labels under `NODE_CON_OUTPUT`.
const SEMANTIC_CONSOLE_ROWS: usize = 8;

// 10..15 : Mode Tabs & Engine Badge
pub const NODE_TAB_KEYS: u32 = 10;
pub const NODE_TAB_CONSOLE: u32 = 11;
pub const NODE_TAB_PUBSUB: u32 = 12;
pub const NODE_TAB_SERVER: u32 = 13;
pub const NODE_TAB_PERSIST: u32 = 14;
pub const NODE_ENGINE_BADGE: u32 = 15;

// 20..26 : Toolbar
pub const NODE_BTN_RUN: u32 = 20;
pub const NODE_BTN_ADD_KEY: u32 = 21;
pub const NODE_BTN_SAVE_SNAP: u32 = 22;
pub const NODE_BTN_REWRITE_AOF: u32 = 23;
pub const NODE_BTN_TOGGLE_SRV: u32 = 24;
pub const NODE_BTN_CLEAR: u32 = 25;
pub const NODE_EXEC_STATUS: u32 = 26;

// 30..46 : Sidebar DB Pills (4), Type Filter Pills (8), Quick Presets (5)
pub const NODE_DB_PILL_BASE: u32 = 30;
pub const NODE_TYPE_PILL_BASE: u32 = 34;
pub const NODE_PRESET_BASE: u32 = 42;

// 50..59 : Tab-specific controls (mutually exclusive per active tab!)
pub const NODE_INPUT_FILTER: u32 = 50;
pub const NODE_BTN_KEYS_UP: u32 = 51;
pub const NODE_BTN_KEYS_DOWN: u32 = 52;
pub const NODE_BTN_EXPIRE_60: u32 = 53;
pub const NODE_BTN_PERSIST_KEY: u32 = 54;
pub const NODE_BTN_DELETE_KEY: u32 = 55;
pub const NODE_DETAIL_SUMMARY: u32 = 56;
pub const NODE_KEYS_SCROLL: u32 = 57;

pub const NODE_INPUT_CMD: u32 = 50;
pub const NODE_BTN_CON_UP: u32 = 51;
pub const NODE_BTN_CON_DOWN: u32 = 52;
pub const NODE_CON_OUTPUT: u32 = 53;

pub const NODE_BTN_PS_PUBLISH: u32 = 50;
pub const NODE_BTN_PS_SUB_TOGGLE: u32 = 51;
pub const NODE_BTN_STRM_ADD: u32 = 52;
pub const NODE_BTN_STRM_READ: u32 = 53;
pub const NODE_BTN_STRM_ACK: u32 = 54;
pub const NODE_STRM_SUMMARY: u32 = 55;
pub const NODE_PS_SUMMARY: u32 = 56;

pub const NODE_BTN_SRV_START_STOP: u32 = 50;
pub const NODE_BTN_SRV_SELFTEST: u32 = 51;
pub const NODE_SRV_METRICS: u32 = 52;
pub const NODE_SRV_CLIENTS_PANEL: u32 = 53;
pub const NODE_SRV_MONITOR_PANEL: u32 = 54;

pub const NODE_BTN_PER_SAVE: u32 = 50;
pub const NODE_BTN_PER_REWRITE: u32 = 51;
pub const NODE_BTN_PER_RESEED: u32 = 52;
pub const NODE_BTN_PER_FLUSH: u32 = 53;
pub const NODE_PER_INFO_SUMMARY: u32 = 54;

// 70..85 : Dynamic rows per active tab
pub const NODE_DYNAMIC_BASE: u32 = 70;

// 90 : Status Bar
pub const NODE_STATUS_BAR: u32 = 90;

/// Declarative Semantic Control v3 command catalog for `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<keys|console|pubsub|server|persist>",
        summary: "Switch active studio tab",
    },
    CommandSpec {
        verb: "db",
        args: "<0..3>",
        summary: "Select active Redis database (0..15)",
    },
    CommandSpec {
        verb: "filter.type",
        args: "<all|string|hash|list|set|zset|stream|hll>",
        summary: "Filter Key Explorer by data type",
    },
    CommandSpec {
        verb: "filter.pattern",
        args: "<PAT>",
        summary: "Filter Key Explorer by glob/substring",
    },
    CommandSpec {
        verb: "exec",
        args: "<RESP_COMMAND...>",
        summary: "Run RESP2/RESP3 Redis command from any tab",
    },
    CommandSpec {
        verb: "key.select",
        args: "<idx|name>",
        summary: "Select key by visible index or exact name",
    },
    CommandSpec {
        verb: "key.add",
        args: "[key val]",
        summary: "Create quick sample key or custom string key",
    },
    CommandSpec {
        verb: "key.expire",
        args: "<sec>",
        summary: "Set TTL in seconds on selected key",
    },
    CommandSpec {
        verb: "key.persist",
        args: "[key]",
        summary: "Remove TTL (PERSIST) on selected/named key",
    },
    CommandSpec {
        verb: "key.delete",
        args: "[key]",
        summary: "Delete selected/named key (DEL)",
    },
    CommandSpec {
        verb: "pubsub.publish",
        args: "<chan> <msg>",
        summary: "Publish Pub/Sub message to channel",
    },
    CommandSpec {
        verb: "pubsub.toggle",
        args: "",
        summary: "Toggle local Pub/Sub subscriber",
    },
    CommandSpec {
        verb: "stream.add",
        args: "[field val ...]",
        summary: "Append entry to stream:agent_events",
    },
    CommandSpec {
        verb: "stream.read",
        args: "",
        summary: "Read next entry via XREADGROUP workers",
    },
    CommandSpec {
        verb: "stream.ack",
        args: "[entry_id]",
        summary: "Acknowledge pending stream entry (XACK)",
    },
    CommandSpec {
        verb: "server.start",
        args: "[port]",
        summary: "Start TCP RESP2/RESP3 server (:6379)",
    },
    CommandSpec {
        verb: "server.stop",
        args: "",
        summary: "Stop TCP RESP2/RESP3 server",
    },
    CommandSpec {
        verb: "server.toggle",
        args: "",
        summary: "Toggle TCP :6379 server on/off",
    },
    CommandSpec {
        verb: "server.selftest",
        args: "",
        summary: "Run live loopback TCP self-test",
    },
    CommandSpec {
        verb: "persist.save",
        args: "",
        summary: "Save CRC32C KFSNAP01 snapshot",
    },
    CommandSpec {
        verb: "persist.rewrite",
        args: "",
        summary: "Compact AOF file (BGREWRITEAOF)",
    },
    CommandSpec {
        verb: "persist.reseed",
        args: "",
        summary: "Reseed starter dataset",
    },
    CommandSpec {
        verb: "persist.flush",
        args: "",
        summary: "Flush all keys in active DB",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll key list or console output",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..4>",
        summary: "Run quick sidebar RESP preset",
    },
    CommandSpec {
        verb: "clear",
        args: "[console|filter]",
        summary: "Clear active filter or command editor",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show KeyFlux command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Inspect JSON command & control schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Show live engine, DB, server, and log status",
    },
];

fn push_toggle_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

fn push_pill_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

pub fn build_semantic_tree(state: &KeyFluxState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, non-overlapping titlebar rect)
    let ctl_summary = format!(
        "tab={} db={} keys={} srv={} cmds={}",
        state.tab.slug(),
        state.active_db,
        state.server.ks.db_size_peek(state.active_db),
        if state.tcp_running { "ON" } else { "OFF" },
        state.server.total_commands
    );
    tree.app_control(lay.app_ctl_rect, "KeyFlux Control", &ctl_summary);

    // 1. Mode Tabs (5) + Engine Badge (1)
    for (i, tab) in ViewTab::ALL.iter().enumerate() {
        tree.tab(
            NODE_TAB_KEYS + i as u32,
            lay.tabs[i],
            tab.label(),
            state.tab == *tab,
            false,
        );
    }
    let badge = format!(
        "DB{} | {} keys | {} | {} cmds",
        state.active_db,
        state.server.ks.db_size_peek(state.active_db),
        if state.tcp_running {
            ":6379 ON"
        } else {
            ":6379 OFF"
        },
        state.server.total_commands
    );
    tree.label_val(NODE_ENGINE_BADGE, lay.engine_badge, "KeyFlux Engine", &badge);

    // 2. Toolbar (6 buttons + 1 badge)
    tree.button(NODE_BTN_RUN, lay.btn_run, "Run Cmd", true, false);
    tree.button(NODE_BTN_ADD_KEY, lay.btn_add_key, "Add Key", true, false);
    tree.button(NODE_BTN_SAVE_SNAP, lay.btn_save_snap, "Save Snap", true, false);
    tree.button(
        NODE_BTN_REWRITE_AOF,
        lay.btn_rewrite_aof,
        "Rewrite AOF",
        true,
        false,
    );
    push_toggle_button(
        &mut tree,
        NODE_BTN_TOGGLE_SRV,
        lay.btn_toggle_srv,
        if state.tcp_running {
            "Stop :6379"
        } else {
            "Start :6379"
        },
        true,
        state.tcp_running,
    );
    tree.button(NODE_BTN_CLEAR, lay.btn_clear, "Clear", true, false);
    tree.label_val(
        NODE_EXEC_STATUS,
        lay.exec_badge,
        "Status Badge",
        &state.exec_status,
    );

    // 3. Sidebar: DB Pills (4) + Type Filter (8) + Presets (5)
    for i in 0..DB_PILL_COUNT {
        let lbl = format!("DB{} ({})", i, state.server.ks.db_size_peek(i));
        push_pill_button(
            &mut tree,
            NODE_DB_PILL_BASE + i as u32,
            lay.db_pills[i],
            &lbl,
            state.active_db == i,
        );
    }
    for i in 0..TYPE_FILTER_COUNT {
        let tf = TypeFilter::ALL[i];
        push_pill_button(
            &mut tree,
            NODE_TYPE_PILL_BASE + i as u32,
            lay.type_pills[i],
            tf.label(),
            state.type_filter == tf,
        );
    }
    for i in 0..PRESET_COUNT {
        tree.button(
            NODE_PRESET_BASE + i as u32,
            lay.preset_btns[i],
            CMD_PRESETS[i].0,
            true,
            false,
        );
    }

    // 4. Active Tab Main Pane
    match state.tab {
        ViewTab::KeyExplorer => {
            tree.textbox(
                NODE_INPUT_FILTER,
                lay.exp_filter_input,
                "Key Pattern Filter",
                &state.filter_pattern,
                state.focus == FocusTarget::FilterInput,
            );
            tree.button(
                NODE_BTN_KEYS_UP,
                lay.exp_up,
                "Keys Up",
                state.key_scroll > 0,
                false,
            );
            tree.button(
                NODE_BTN_KEYS_DOWN,
                lay.exp_down,
                "Keys Down",
                state.key_scroll + VISIBLE_KEYS < state.key_rows.len(),
                false,
            );
            let has_sel = state.selected_key_name().is_some();
            tree.button(
                NODE_BTN_EXPIRE_60,
                lay.btn_expire_60,
                "TTL 60s",
                has_sel,
                false,
            );
            tree.button(
                NODE_BTN_PERSIST_KEY,
                lay.btn_persist_key,
                "Persist",
                has_sel,
                false,
            );
            tree.button(
                NODE_BTN_DELETE_KEY,
                lay.btn_delete_key,
                "Delete Key",
                has_sel,
                false,
            );

            let det_head = state
                .selected_key_detail_lines()
                .into_iter()
                .take(2)
                .collect::<Vec<_>>()
                .join(" | ");
            let det_label = state
                .selected_key_name()
                .filter(|s| !s.is_empty())
                .unwrap_or("Key Inspector");
            tree.label_val(NODE_DETAIL_SUMMARY, lay.exp_detail_card, det_label, &det_head);

            let vis_cnt = state.visible_key_count();
            let scroll_val = if state.key_rows.is_empty() {
                String::from("0 keys")
            } else {
                format!(
                    "{}-{} of {} keys (sel={})",
                    state.key_scroll + 1,
                    state.key_scroll + vis_cnt,
                    state.key_rows.len(),
                    state.selected_key_idx
                )
            };
            tree.scrollarea(NODE_KEYS_SCROLL, lay.exp_list_card, "Key List", &scroll_val);

            for vis in 0..vis_cnt {
                let abs = state.key_scroll + vis;
                let row = &state.key_rows[abs];
                let lbl = format!("[{}] {}", row.kind.short_badge(), row.key);
                let val = format!("{} | {}", row.ttl_text, row.preview);
                tree.list_item_in(
                    NODE_DYNAMIC_BASE + vis as u32,
                    NODE_KEYS_SCROLL,
                    lay.exp_rows[vis],
                    &lbl,
                    &val,
                    abs == state.selected_key_idx,
                );
            }
        }
        ViewTab::RespConsole => {
            let cmd_val = if is_sensitive_command_text(&state.cmd_input) {
                "[REDACTED]"
            } else {
                state.cmd_input.as_str()
            };
            tree.textbox(
                NODE_INPUT_CMD,
                lay.con_editor_box,
                "RESP Command Editor",
                cmd_val,
                state.focus == FocusTarget::CmdInput,
            );
            tree.button(
                NODE_BTN_CON_UP,
                lay.con_up,
                "Console Up",
                state.console_scroll > 0,
                false,
            );
            tree.button(
                NODE_BTN_CON_DOWN,
                lay.con_down,
                "Console Down",
                state.console_scroll + VISIBLE_CONSOLE_LINES < state.console_lines.len(),
                false,
            );
            let tail = state
                .console_lines
                .iter()
                .rev()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" | ");
            tree.scrollarea(NODE_CON_OUTPUT, lay.con_out_card, "Console Output", &tail);

            let start = state.console_scroll.min(state.console_lines.len());
            for (vis, line) in state.console_lines[start..]
                .iter()
                .take(SEMANTIC_CONSOLE_ROWS)
                .enumerate()
            {
                let text = if line.trim().is_empty() { " " } else { line.as_str() };
                tree.push_child(
                    NODE_DYNAMIC_BASE + vis as u32,
                    NODE_CON_OUTPUT,
                    Role::Label,
                    ST_VISIBLE,
                    lay.con_out_rows[vis],
                    text,
                    "",
                );
            }
        }
        ViewTab::PubSubStreams => {
            tree.button(
                NODE_BTN_PS_PUBLISH,
                lay.btn_ps_publish,
                "Publish Event",
                true,
                false,
            );
            push_toggle_button(
                &mut tree,
                NODE_BTN_PS_SUB_TOGGLE,
                lay.btn_ps_sub_toggle,
                if state.local_sub_active {
                    "Unsubscribe"
                } else {
                    "Subscribe"
                },
                true,
                state.local_sub_active,
            );
            tree.button(
                NODE_BTN_STRM_ADD,
                lay.btn_strm_add,
                "XADD Event",
                true,
                false,
            );
            tree.button(
                NODE_BTN_STRM_READ,
                lay.btn_strm_read,
                "XREADGROUP",
                true,
                false,
            );
            tree.button(
                NODE_BTN_STRM_ACK,
                lay.btn_strm_ack,
                "XACK Next",
                true,
                false,
            );
            let ps_val = format!(
                "chan={} | sub={} | events={}",
                state.pubsub_channel,
                if state.local_sub_active { "ON" } else { "OFF" },
                state.server.pubsub_log.len()
            );
            tree.panel(NODE_PS_SUMMARY, lay.ps_card, "Pub/Sub Channels", &ps_val);

            let (elen, pel, srows) = state.stream_panel_summary();
            let s_val = format!("stream:agent_events | {elen} entries | {pel} pending (group: workers)");
            tree.panel(
                NODE_STRM_SUMMARY,
                lay.strm_card,
                "Streams & Consumer Groups",
                &s_val,
            );

            for (i, ev) in state
                .server
                .pubsub_log
                .iter()
                .rev()
                .take(VISIBLE_PUBSUB_ROWS)
                .enumerate()
            {
                let line = format!("[{}] {} (rx={})", ev.channel, ev.payload, ev.receivers);
                tree.push_child(
                    NODE_DYNAMIC_BASE + i as u32,
                    NODE_PS_SUMMARY,
                    Role::Label,
                    ST_VISIBLE,
                    lay.ps_rows[i],
                    &line,
                    "",
                );
            }
            for (i, line) in srows.iter().take(VISIBLE_STREAM_ROWS).enumerate() {
                tree.push_child(
                    NODE_DYNAMIC_BASE + 8 + i as u32,
                    NODE_STRM_SUMMARY,
                    Role::Label,
                    ST_VISIBLE,
                    lay.strm_rows[i],
                    line,
                    "",
                );
            }
        }
        ViewTab::Server6379 => {
            push_toggle_button(
                &mut tree,
                NODE_BTN_SRV_START_STOP,
                lay.btn_srv_start_stop,
                if state.tcp_running {
                    "Stop TCP :6379"
                } else {
                    "Start TCP :6379"
                },
                true,
                state.tcp_running,
            );
            tree.button(
                NODE_BTN_SRV_SELFTEST,
                lay.btn_srv_selftest,
                "Run Live TCP Self-Test",
                true,
                false,
            );
            let metrics = format!(
                "{} | tcp={} | cmds={} | hit={}% | rx={} tx={}",
                if state.tcp_running { "ONLINE" } else { "STOPPED" },
                state.tcp_clients_count,
                state.server.total_commands,
                state.server.hit_rate_pct(),
                format_bytes_human(state.tcp_bytes_rx as usize),
                format_bytes_human(state.tcp_bytes_tx as usize),
            );
            tree.panel(
                NODE_SRV_METRICS,
                lay.srv_ctrl_card,
                "RESP Server :6379",
                &metrics,
            );
            let cli_val = format!("{} client(s)", state.server.clients.len());
            tree.panel(
                NODE_SRV_CLIENTS_PANEL,
                lay.srv_clients_card,
                "Connected Clients",
                &cli_val,
            );
            let mon_val = format!("{} entries", state.server.wire_log.len());
            tree.panel(
                NODE_SRV_MONITOR_PANEL,
                lay.srv_monitor_card,
                "Wire Monitor Log",
                &mon_val,
            );

            for (i, c) in state.server.clients.iter().take(VISIBLE_CLIENTS).enumerate() {
                let lbl = format!(
                    "#{} {} db={} resp{} cmds={}",
                    c.id,
                    c.peer,
                    c.db,
                    if c.resp3 { 3 } else { 2 },
                    c.cmds_run
                );
                tree.push_child(
                    NODE_DYNAMIC_BASE + i as u32,
                    NODE_SRV_CLIENTS_PANEL,
                    Role::Label,
                    ST_VISIBLE,
                    lay.srv_client_rows[i],
                    &lbl,
                    "",
                );
            }
            for (i, m) in state
                .server
                .wire_log
                .iter()
                .rev()
                .take(VISIBLE_MONITOR_ROWS)
                .enumerate()
            {
                let lbl = format!("[#{} db{}] {}", m.client_id, m.db, m.cmd_summary);
                tree.push_child(
                    NODE_DYNAMIC_BASE + 6 + i as u32,
                    NODE_SRV_MONITOR_PANEL,
                    Role::Label,
                    ST_VISIBLE,
                    lay.srv_monitor_rows[i],
                    &lbl,
                    "",
                );
            }
        }
        ViewTab::PersistStats => {
            tree.button(
                NODE_BTN_PER_SAVE,
                lay.btn_per_save,
                "SAVE Snapshot",
                true,
                false,
            );
            tree.button(
                NODE_BTN_PER_REWRITE,
                lay.btn_per_rewrite,
                "BGREWRITEAOF",
                true,
                false,
            );
            tree.button(
                NODE_BTN_PER_RESEED,
                lay.btn_per_reseed,
                "Reseed Starter",
                true,
                false,
            );
            tree.button(
                NODE_BTN_PER_FLUSH,
                lay.btn_per_flush,
                "Flush Active DB",
                true,
                false,
            );
            let info = format!(
                "keys={} | mem={} | AOF={} (rewrites={}) | CRC32C=0x{:08x} | scripts={}",
                state.server.ks.total_keys(),
                format_bytes_human(state.server.ks.approx_memory_bytes()),
                format_bytes_human(state.server.aof_buf.len()),
                state.server.aof_rewrites,
                state.server.last_snap_crc,
                state.server.scripts.len(),
            );
            tree.panel(
                NODE_PER_INFO_SUMMARY,
                lay.per_info_card,
                "Persistence & INFO",
                &info,
            );
        }
    }

    // 5. Status Bar
    tree.label_val(NODE_STATUS_BAR, lay.status_bar, "Status", &state.status_msg);
    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` if the incoming command/value payload carries a Redis
/// password (`AUTH`, `CONFIG SET requirepass`, `HELLO ... AUTH`, etc.) so the automatic agent
/// log entry is redacted cleanly on the wire and in memory.
pub fn build_semantic_tree_for_dispatch(
    state: &KeyFluxState,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if !is_sensitive_command_text(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            states,
            n.rect,
            &n.label,
            &n.value,
        );
    }
    masked
}

/// Compact valid JSON schema (`<= 8 KiB`) describing KeyFlux commands & live controls.
pub fn schema_json(state: &KeyFluxState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("keyflux", "1.0.0", COMMANDS, &tree)
}

fn parse_db_arg(args: &str) -> Option<usize> {
    let raw = parse_kv_arg(args, "db")
        .or_else(|| parse_kv_arg(args, "index"))
        .unwrap_or_else(|| args.trim());
    let cleaned = raw
        .strip_prefix("db")
        .or_else(|| raw.strip_prefix("DB"))
        .unwrap_or(raw)
        .trim();
    let idx = cleaned.parse::<usize>().ok()?;
    if idx < 16 {
        Some(idx)
    } else {
        None
    }
}

fn handle_app_command(state: &mut KeyFluxState, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = state.now_ms();

    if verb_eq(verb, "tab") {
        let val = parse_kv_arg(args, "name")
            .or_else(|| parse_kv_arg(args, "tab"))
            .unwrap_or(args);
        if let Some(t) = ViewTab::from_slug(val) {
            state.set_tab_with_actor(t, LogActor::Agent);
            state.set_status(StatusTone::Info, format!("Switched to tab: {}", t.label()));
            return SemanticOutcome::Ok;
        }
        state.set_status(
            StatusTone::Warn,
            "Usage: tab <keys|console|pubsub|server|persist>",
        );
        state
            .sem_log
            .log_error(ts, NID_APP_CTL, "cmd.tab", val, "unknown tab");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "db") {
        if let Some(db_idx) = parse_db_arg(args) {
            state.select_db_with_actor(db_idx, LogActor::Agent);
            return SemanticOutcome::Ok;
        }
        state.set_status(StatusTone::Warn, "Usage: db <0..3> (0..15)");
        state
            .sem_log
            .log_error(ts, NID_APP_CTL, "cmd.db", args, "invalid db index");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "filter.type") {
        let val = parse_kv_arg(args, "type").unwrap_or(args);
        if let Some(tf) = TypeFilter::from_slug(val) {
            state.set_type_filter_with_actor(tf, LogActor::Agent);
            state.set_status(
                StatusTone::Info,
                format!(
                    "Type filter set to {} ({} key(s))",
                    tf.label(),
                    state.key_rows.len()
                ),
            );
            return SemanticOutcome::Ok;
        }
        state.set_status(
            StatusTone::Warn,
            "Usage: filter.type <all|string|hash|list|set|zset|stream|hll>",
        );
        state
            .sem_log
            .log_error(ts, NID_APP_CTL, "cmd.filter.type", val, "unknown type filter");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "filter.pattern") {
        let pat = parse_kv_arg(args, "pattern")
            .or_else(|| parse_kv_arg(args, "pat"))
            .unwrap_or(args);
        state.set_filter_pattern_with_actor(pat, LogActor::Agent);
        state.set_status(
            StatusTone::Info,
            format!(
                "Filter set to '{}' ({} key(s))",
                state.filter_pattern,
                state.key_rows.len()
            ),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "exec") {
        if args.trim().is_empty() {
            state.set_status(StatusTone::Warn, "Usage: exec <RESP_COMMAND...>");
            state
                .sem_log
                .log_error(ts, NID_APP_CTL, "cmd.exec", "", "missing RESP command");
            return SemanticOutcome::Unsupported;
        }
        return match state.exec_resp_command(args, LogActor::Agent) {
            Ok(_) => SemanticOutcome::Ok,
            Err(_) => SemanticOutcome::Unsupported,
        };
    }

    if verb_eq(verb, "key.select") {
        let q = parse_kv_arg(args, "key")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args);
        return if state.select_key_by_name_or_idx(q, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "key.add") {
        return if state.add_key_custom_or_quick(args, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "key.expire") {
        let trimmed = args.trim();
        let (key_opt, sec_str) = if trimmed.is_empty() {
            (None, "60")
        } else if let Some(sec) = parse_kv_arg(trimmed, "sec") {
            (parse_kv_arg(trimmed, "key"), sec)
        } else {
            let (first, rest) = parse_command_line(trimmed);
            if rest.is_empty() {
                (None, first)
            } else {
                (Some(first), rest)
            }
        };
        let Ok(secs) = sec_str.trim().parse::<u64>() else {
            state.set_status(StatusTone::Warn, "Usage: key.expire <sec>");
            state.sem_log.log_error(
                ts,
                NID_APP_CTL,
                "cmd.key.expire",
                sec_str,
                "invalid TTL seconds",
            );
            return SemanticOutcome::Unsupported;
        };
        return if state.expire_key_secs(key_opt, secs, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "key.persist") {
        let key_opt = parse_kv_arg(args, "key").or_else(|| {
            let t = args.trim();
            if t.is_empty() { None } else { Some(t) }
        });
        return if state.persist_key_opt(key_opt, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "key.delete") {
        let key_opt = parse_kv_arg(args, "key").or_else(|| {
            let t = args.trim();
            if t.is_empty() { None } else { Some(t) }
        });
        return if state.delete_key_opt(key_opt, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "pubsub.publish") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            state.publish_sample_event_with_actor(LogActor::Agent);
            return SemanticOutcome::Ok;
        }
        let (chan, msg) = if let (Some(c), Some(m)) =
            (parse_kv_arg(trimmed, "chan"), parse_kv_arg(trimmed, "msg"))
        {
            (c, m)
        } else {
            parse_command_line(trimmed)
        };
        if chan.is_empty() || msg.is_empty() {
            state.set_status(StatusTone::Warn, "Usage: pubsub.publish <chan> <msg>");
            state.sem_log.log_error(
                ts,
                NID_APP_CTL,
                "cmd.pubsub.publish",
                chan,
                "missing channel or message",
            );
            return SemanticOutcome::Unsupported;
        }
        state.publish_to_channel(chan, msg, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pubsub.toggle") {
        state.toggle_local_subscriber_with_actor(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stream.add") {
        return if state.stream_add_with_args(args, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "stream.read") {
        state.stream_read_group_next_with_actor(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stream.ack") {
        let id_opt = if args.trim().is_empty() {
            None
        } else {
            Some(args.trim())
        };
        return if state.stream_ack_opt(id_opt, LogActor::Agent) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "server.start") {
        let port = if args.trim().is_empty() {
            None
        } else {
            let p_str = parse_kv_arg(args, "port").unwrap_or(args.trim());
            match p_str.parse::<u16>() {
                Ok(p) if p > 0 => Some(p),
                _ => {
                    state.set_status(StatusTone::Warn, "Usage: server.start [port]");
                    state.sem_log.log_error(
                        ts,
                        NID_APP_CTL,
                        "cmd.server.start",
                        p_str,
                        "invalid port",
                    );
                    return SemanticOutcome::Unsupported;
                }
            }
        };
        state.start_tcp_server(port, LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "server.stop") {
        state.stop_tcp_server(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "server.toggle") {
        state.toggle_tcp_server_with_actor(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "server.selftest") {
        state.request_tcp_selftest(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "persist.save") {
        state.request_save_snapshot(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "persist.rewrite") {
        state.request_rewrite_aof(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "persist.reseed") {
        state.reseed_starter_data_with_actor(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "persist.flush") {
        state.flush_active_db_with_actor(LogActor::Agent);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let (first, rest) = parse_command_line(args);
        let ok = if first.eq_ignore_ascii_case("console") && !rest.is_empty() {
            state.scroll_console(rest, LogActor::Agent)
        } else if first.eq_ignore_ascii_case("keys") && !rest.is_empty() {
            state.scroll_keys(rest, LogActor::Agent)
        } else if state.tab == ViewTab::RespConsole {
            state.scroll_console(args, LogActor::Agent)
        } else {
            state.scroll_keys(args, LogActor::Agent)
        };
        return if ok {
            SemanticOutcome::Ok
        } else {
            state.set_status(StatusTone::Warn, "Usage: scroll <up|down|top|bottom>");
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "preset") {
        let idx_str = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "id"))
            .unwrap_or(args.trim());
        if let Ok(idx) = idx_str.parse::<usize>() {
            if idx < PRESET_COUNT {
                state.apply_preset_with_actor(idx, LogActor::Agent);
                return SemanticOutcome::Ok;
            }
        }
        state.set_status(StatusTone::Warn, "Usage: preset <0..4>");
        state.sem_log.log_error(
            ts,
            NID_APP_CTL,
            "cmd.preset",
            idx_str,
            "preset index out of range (0..4)",
        );
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "clear") {
        if args.trim().eq_ignore_ascii_case("console") {
            state.console_lines.clear();
            state.console_scroll = 0;
            state.set_status(StatusTone::Info, "Cleared console output.");
            state
                .sem_log
                .log_state(ts, "clear", "console_lines", "cleared");
        } else if args.trim().eq_ignore_ascii_case("filter") {
            state.filter_pattern = String::from("*");
            state.type_filter = TypeFilter::All;
            state.refresh_keys();
            state.set_status(StatusTone::Info, "Cleared key filters.");
            state
                .sem_log
                .log_state(ts, "clear", "filters", "reset to * / ALL");
        } else {
            state.clear_active_view(LogActor::Agent);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.exec_status = format!("HELP ({} cmds)", COMMANDS.len());
        state.set_status(StatusTone::Info, format!("Commands: {}", verbs.join(", ")));
        state
            .sem_log
            .log_state(ts, "cmd.help", "keyflux", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.exec_status = format!("SCHEMA {}B", json.len());
        state.set_status(
            StatusTone::Info,
            format!(
                "KeyFlux v1.0.0 schema: {} commands ({} bytes JSON)",
                COMMANDS.len(),
                json.len()
            ),
        );
        state.sem_log.log_state(
            ts,
            "cmd.schema",
            "keyflux",
            &format!("{} cmds {}B", COMMANDS.len(), json.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let log_tail = state.sem_log.summary_text();
        let status_line = format!(
            "tab={} db={} keys={}/{} srv={} clients={} cmds={} hit={}% aof={} | log: {}",
            state.tab.slug(),
            state.active_db,
            state.server.ks.db_size_peek(state.active_db),
            state.server.ks.total_keys(),
            if state.tcp_running { "ON" } else { "OFF" },
            state.tcp_clients_count,
            state.server.total_commands,
            state.server.hit_rate_pct(),
            format_bytes_human(state.server.aof_buf.len()),
            log_tail
        );
        state.exec_status = format!(
            "DB{} {}k {}",
            state.active_db,
            state.server.ks.db_size_peek(state.active_db),
            if state.tcp_running { "ON" } else { "OFF" }
        );
        state.set_status(StatusTone::Info, status_line);
        state
            .sem_log
            .log_state(ts, "cmd.status", "keyflux", "reported status");
        return SemanticOutcome::Ok;
    }

    let safe_verb = if is_sensitive_command_text(raw) {
        "[REDACTED]"
    } else {
        verb
    };
    state.set_status(
        StatusTone::Warn,
        format!("Unknown command '{safe_verb}' (try 'help')"),
    );
    state
        .sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", safe_verb, "unknown verb");
    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut KeyFluxState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Command(cmd) => {
            if node_id == NID_APP_CTL {
                handle_app_command(state, cmd)
            } else {
                SemanticOutcome::Unsupported
            }
        }
        SemanticAction::Focus => match node_id {
            NID_APP_CTL => SemanticOutcome::Ok,
            NODE_INPUT_FILTER if state.tab == ViewTab::KeyExplorer => {
                state.focus = FocusTarget::FilterInput;
                SemanticOutcome::Ok
            }
            NODE_KEYS_SCROLL if state.tab == ViewTab::KeyExplorer => {
                state.focus = FocusTarget::KeyList;
                SemanticOutcome::Ok
            }
            NODE_INPUT_CMD if state.tab == ViewTab::RespConsole => {
                state.focus = FocusTarget::CmdInput;
                SemanticOutcome::Ok
            }
            NODE_CON_OUTPUT if state.tab == ViewTab::RespConsole => SemanticOutcome::Ok,
            NODE_TAB_KEYS..=NODE_TAB_PERSIST
            | NODE_BTN_RUN..=NODE_BTN_CLEAR
            | NODE_DB_PILL_BASE..=46 => SemanticOutcome::Ok,
            _ => SemanticOutcome::NotFound,
        },
        SemanticAction::SetValue(text) => {
            if node_id == NID_APP_CTL {
                return handle_app_command(state, text);
            }
            if state.tab == ViewTab::KeyExplorer && node_id == NODE_INPUT_FILTER {
                state.focus = FocusTarget::FilterInput;
                state.set_filter_pattern_with_actor(text, LogActor::Agent);
                state.set_status(
                    StatusTone::Info,
                    format!("Filter set to '{}'", state.filter_pattern),
                );
                return SemanticOutcome::Ok;
            }
            if state.tab == ViewTab::RespConsole && node_id == NODE_INPUT_CMD {
                state.focus = FocusTarget::CmdInput;
                state.set_cmd_input(text);
                let msg = if is_sensitive_command_text(text) {
                    String::from("Command updated ([REDACTED]).")
                } else {
                    format!("Command updated ({} bytes).", state.cmd_input.len())
                };
                state.set_status(StatusTone::Info, msg);
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::Unsupported
        }
        SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => match node_id {
            NID_APP_CTL => {
                let ok = if state.tab == ViewTab::RespConsole {
                    state.scroll_console(dir, LogActor::Agent)
                } else {
                    state.scroll_keys(dir, LogActor::Agent)
                };
                if ok {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            NODE_KEYS_SCROLL if state.tab == ViewTab::KeyExplorer => {
                if state.scroll_keys(dir, LogActor::Agent) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            id if state.tab == ViewTab::KeyExplorer
                && (NODE_DYNAMIC_BASE..NODE_DYNAMIC_BASE + VISIBLE_KEYS as u32).contains(&id) =>
            {
                if state.scroll_keys(dir, LogActor::Agent) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            NODE_CON_OUTPUT if state.tab == ViewTab::RespConsole => {
                if state.scroll_console(dir, LogActor::Agent) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            id if state.tab == ViewTab::RespConsole
                && (NODE_DYNAMIC_BASE..NODE_DYNAMIC_BASE + SEMANTIC_CONSOLE_ROWS as u32)
                    .contains(&id) =>
            {
                if state.scroll_console(dir, LogActor::Agent) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => match node_id {
            NID_APP_CTL => handle_app_command(state, "status"),
            NODE_TAB_KEYS..=NODE_TAB_PERSIST => {
                let idx = (node_id - NODE_TAB_KEYS) as usize;
                state.set_tab_with_actor(ViewTab::ALL[idx], LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_RUN => {
                state.handle_hit_with_actor(Hit::BtnRunCmd, LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_ADD_KEY => {
                state.handle_hit_with_actor(Hit::BtnAddKey, LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_SAVE_SNAP => {
                state.handle_hit_with_actor(Hit::BtnSaveSnap, LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_REWRITE_AOF => {
                state.handle_hit_with_actor(Hit::BtnRewriteAof, LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_TOGGLE_SRV => {
                state.handle_hit_with_actor(Hit::BtnToggleServer, LogActor::Agent);
                SemanticOutcome::Ok
            }
            NODE_BTN_CLEAR => {
                state.handle_hit_with_actor(Hit::BtnClear, LogActor::Agent);
                SemanticOutcome::Ok
            }
            id if (NODE_DB_PILL_BASE..NODE_DB_PILL_BASE + DB_PILL_COUNT as u32).contains(&id) => {
                state.select_db_with_actor((id - NODE_DB_PILL_BASE) as usize, LogActor::Agent);
                SemanticOutcome::Ok
            }
            id if (NODE_TYPE_PILL_BASE..NODE_TYPE_PILL_BASE + TYPE_FILTER_COUNT as u32)
                .contains(&id) =>
            {
                let i = (id - NODE_TYPE_PILL_BASE) as usize;
                state.set_type_filter_with_actor(TypeFilter::ALL[i], LogActor::Agent);
                SemanticOutcome::Ok
            }
            id if (NODE_PRESET_BASE..NODE_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
                let i = (id - NODE_PRESET_BASE) as usize;
                state.apply_preset_with_actor(i, LogActor::Agent);
                SemanticOutcome::Ok
            }
            _ => match state.tab {
                ViewTab::KeyExplorer => match node_id {
                    NODE_INPUT_FILTER => {
                        state.focus = FocusTarget::FilterInput;
                        SemanticOutcome::Ok
                    }
                    NODE_KEYS_SCROLL => {
                        state.focus = FocusTarget::KeyList;
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_KEYS_UP => {
                        state.handle_hit_with_actor(Hit::BtnKeysUp, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_KEYS_DOWN => {
                        state.handle_hit_with_actor(Hit::BtnKeysDown, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_EXPIRE_60 => {
                        state.handle_hit_with_actor(Hit::BtnExpire60, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PERSIST_KEY => {
                        state.handle_hit_with_actor(Hit::BtnPersistKey, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_DELETE_KEY => {
                        state.handle_hit_with_actor(Hit::BtnDeleteKey, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    id if (NODE_DYNAMIC_BASE..NODE_DYNAMIC_BASE + VISIBLE_KEYS as u32)
                        .contains(&id) =>
                    {
                        state.handle_hit_with_actor(
                            Hit::KeyRow((id - NODE_DYNAMIC_BASE) as usize),
                            LogActor::Agent,
                        );
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::RespConsole => match node_id {
                    NODE_INPUT_CMD => {
                        state.focus = FocusTarget::CmdInput;
                        SemanticOutcome::Ok
                    }
                    NODE_CON_OUTPUT => SemanticOutcome::Ok,
                    NODE_BTN_CON_UP => {
                        state.handle_hit_with_actor(Hit::BtnConsoleUp, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_CON_DOWN => {
                        state.handle_hit_with_actor(Hit::BtnConsoleDown, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::PubSubStreams => match node_id {
                    NODE_BTN_PS_PUBLISH => {
                        state.handle_hit_with_actor(Hit::BtnPublishSample, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PS_SUB_TOGGLE => {
                        state.handle_hit_with_actor(Hit::BtnSubToggle, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_ADD => {
                        state.handle_hit_with_actor(Hit::BtnStreamAdd, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_READ => {
                        state.handle_hit_with_actor(Hit::BtnStreamReadGroup, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_ACK => {
                        state.handle_hit_with_actor(Hit::BtnStreamAck, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::Server6379 => match node_id {
                    NODE_BTN_SRV_START_STOP => {
                        state.handle_hit_with_actor(Hit::BtnServerStartStop, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_SRV_SELFTEST => {
                        state.handle_hit_with_actor(Hit::BtnServerSelfTest, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::PersistStats => match node_id {
                    NODE_BTN_PER_SAVE => {
                        state.handle_hit_with_actor(Hit::BtnPersistSave, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_REWRITE => {
                        state.handle_hit_with_actor(Hit::BtnPersistRewrite, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_RESEED => {
                        state.handle_hit_with_actor(Hit::BtnReseedSample, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_FLUSH => {
                        state.handle_hit_with_actor(Hit::BtnFlushDb, LogActor::Agent);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
            },
        },
    }
}
