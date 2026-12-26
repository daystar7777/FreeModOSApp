//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for KeyFlux v1.0.0.
//! Covers all 5 tabs (`Key Explorer`, `RESP Console`, `Pub/Sub & Streams`, `Server :6379`,
//! `Persist & Stats`) strictly bounded (`<= 56` nodes, safely under `MAX_NODES = 96`).

#![deny(clippy::float_arithmetic)]

use crate::{
    engine::{KeyFluxState, StatusTone, CMD_PRESETS},
    layout::{
        FocusTarget, Hit, TypeFilter, ViewTab, DB_PILL_COUNT, PRESET_COUNT, TYPE_FILTER_COUNT,
        VISIBLE_CLIENTS, VISIBLE_KEYS, VISIBLE_MONITOR_ROWS, VISIBLE_PUBSUB_ROWS,
        VISIBLE_STREAM_ROWS,
    },
    store::format_bytes_human,
};
use alloc::{format, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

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

pub const NODE_BTN_SRV_START_STOP: u32 = 50;
pub const NODE_BTN_SRV_SELFTEST: u32 = 51;
pub const NODE_SRV_METRICS: u32 = 52;

pub const NODE_BTN_PER_SAVE: u32 = 50;
pub const NODE_BTN_PER_REWRITE: u32 = 51;
pub const NODE_BTN_PER_RESEED: u32 = 52;
pub const NODE_BTN_PER_FLUSH: u32 = 53;
pub const NODE_PER_INFO_SUMMARY: u32 = 54;

// 70..85 : Dynamic rows per active tab
pub const NODE_DYNAMIC_BASE: u32 = 70;

// 90 : Status Bar
pub const NODE_STATUS_BAR: u32 = 90;

pub fn build_semantic_tree(state: &KeyFluxState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let lay = &state.layout;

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
        if state.tcp_running { ":6379 ON" } else { ":6379 OFF" },
        state.server.total_commands
    );
    tree.label_val(NODE_ENGINE_BADGE, lay.engine_badge, "KeyFlux Engine", &badge);

    // 2. Toolbar (6 buttons + 1 badge)
    tree.button(NODE_BTN_RUN, lay.btn_run, "Run Cmd", true, false);
    tree.button(NODE_BTN_ADD_KEY, lay.btn_add_key, "Add Key", true, false);
    tree.button(NODE_BTN_SAVE_SNAP, lay.btn_save_snap, "Save Snap", true, false);
    tree.button(NODE_BTN_REWRITE_AOF, lay.btn_rewrite_aof, "Rewrite AOF", true, false);
    tree.button(
        NODE_BTN_TOGGLE_SRV,
        lay.btn_toggle_srv,
        if state.tcp_running { "Stop :6379" } else { "Start :6379" },
        true,
        state.tcp_running,
    );
    tree.button(NODE_BTN_CLEAR, lay.btn_clear, "Clear", true, false);
    tree.label_val(NODE_EXEC_STATUS, lay.exec_badge, "Status Badge", &state.exec_status);

    // 3. Sidebar: DB Pills (4) + Type Filter (8) + Presets (5)
    for i in 0..DB_PILL_COUNT {
        let lbl = format!("DB{} ({})", i, state.server.ks.db_size_peek(i));
        tree.button(
            NODE_DB_PILL_BASE + i as u32,
            lay.db_pills[i],
            &lbl,
            true,
            state.active_db == i,
        );
    }
    for i in 0..TYPE_FILTER_COUNT {
        let tf = TypeFilter::ALL[i];
        tree.button(
            NODE_TYPE_PILL_BASE + i as u32,
            lay.type_pills[i],
            tf.label(),
            true,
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
            tree.button(NODE_BTN_KEYS_UP, lay.exp_up, "Keys Up", state.key_scroll > 0, false);
            tree.button(
                NODE_BTN_KEYS_DOWN,
                lay.exp_down,
                "Keys Down",
                state.key_scroll + VISIBLE_KEYS < state.key_rows.len(),
                false,
            );
            let has_sel = state.selected_key_name().is_some();
            tree.button(NODE_BTN_EXPIRE_60, lay.btn_expire_60, "TTL 60s", has_sel, false);
            tree.button(NODE_BTN_PERSIST_KEY, lay.btn_persist_key, "Persist", has_sel, false);
            tree.button(NODE_BTN_DELETE_KEY, lay.btn_delete_key, "Delete Key", has_sel, false);

            let det_head = state
                .selected_key_detail_lines()
                .into_iter()
                .take(2)
                .collect::<Vec<_>>()
                .join(" | ");
            tree.label_val(
                NODE_DETAIL_SUMMARY,
                lay.exp_detail_card,
                state.selected_key_name().unwrap_or("Key Inspector"),
                &det_head,
            );

            for vis in 0..state.visible_key_count() {
                let abs = state.key_scroll + vis;
                let row = &state.key_rows[abs];
                let lbl = format!("[{}] {}", row.kind.short_badge(), row.key);
                let val = format!("{} | {}", row.ttl_text, row.preview);
                tree.list_item(
                    NODE_DYNAMIC_BASE + vis as u32,
                    lay.exp_rows[vis],
                    &lbl,
                    &val,
                    abs == state.selected_key_idx,
                );
            }
        }
        ViewTab::RespConsole => {
            tree.textbox(
                NODE_INPUT_CMD,
                lay.con_editor_box,
                "RESP Command Editor",
                &state.cmd_input,
                state.focus == FocusTarget::CmdInput,
            );
            tree.button(NODE_BTN_CON_UP, lay.con_up, "Console Up", state.console_scroll > 0, false);
            tree.button(NODE_BTN_CON_DOWN, lay.con_down, "Console Down", true, false);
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
            tree.label_val(NODE_CON_OUTPUT, lay.con_out_card, "Console Output", &tail);
        }
        ViewTab::PubSubStreams => {
            tree.button(NODE_BTN_PS_PUBLISH, lay.btn_ps_publish, "Publish Event", true, false);
            tree.button(
                NODE_BTN_PS_SUB_TOGGLE,
                lay.btn_ps_sub_toggle,
                if state.local_sub_active { "Unsubscribe" } else { "Subscribe" },
                true,
                state.local_sub_active,
            );
            tree.button(NODE_BTN_STRM_ADD, lay.btn_strm_add, "XADD Event", true, false);
            tree.button(NODE_BTN_STRM_READ, lay.btn_strm_read, "XREADGROUP", true, false);
            tree.button(NODE_BTN_STRM_ACK, lay.btn_strm_ack, "XACK Next", true, false);
            let (elen, pel, _) = state.stream_panel_summary();
            let s_val = format!("stream:agent_events | {elen} entries | {pel} pending (group: workers)");
            tree.label_val(NODE_STRM_SUMMARY, lay.strm_card, "Streams & Consumer Groups", &s_val);

            for (i, ev) in state
                .server
                .pubsub_log
                .iter()
                .rev()
                .take(VISIBLE_PUBSUB_ROWS)
                .enumerate()
            {
                let line = format!("[{}] {} (rx={})", ev.channel, ev.payload, ev.receivers);
                tree.label(NODE_DYNAMIC_BASE + i as u32, lay.ps_rows[i], &line);
            }
            let (_, _, srows) = state.stream_panel_summary();
            for (i, line) in srows.iter().take(VISIBLE_STREAM_ROWS).enumerate() {
                tree.label(NODE_DYNAMIC_BASE + 8 + i as u32, lay.strm_rows[i], line);
            }
        }
        ViewTab::Server6379 => {
            tree.button(
                NODE_BTN_SRV_START_STOP,
                lay.btn_srv_start_stop,
                if state.tcp_running { "Stop TCP :6379" } else { "Start TCP :6379" },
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
            tree.label_val(NODE_SRV_METRICS, lay.srv_ctrl_card, "RESP Server :6379", &metrics);

            for (i, c) in state.server.clients.iter().take(VISIBLE_CLIENTS).enumerate() {
                let lbl = format!(
                    "#{} {} db={} resp{} cmds={}",
                    c.id,
                    c.peer,
                    c.db,
                    if c.resp3 { 3 } else { 2 },
                    c.cmds_run
                );
                tree.label(NODE_DYNAMIC_BASE + i as u32, lay.srv_client_rows[i], &lbl);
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
                tree.label(NODE_DYNAMIC_BASE + 6 + i as u32, lay.srv_monitor_rows[i], &lbl);
            }
        }
        ViewTab::PersistStats => {
            tree.button(NODE_BTN_PER_SAVE, lay.btn_per_save, "SAVE Snapshot", true, false);
            tree.button(NODE_BTN_PER_REWRITE, lay.btn_per_rewrite, "BGREWRITEAOF", true, false);
            tree.button(NODE_BTN_PER_RESEED, lay.btn_per_reseed, "Reseed Starter", true, false);
            tree.button(NODE_BTN_PER_FLUSH, lay.btn_per_flush, "Flush Active DB", true, false);
            let info = format!(
                "keys={} | mem={} | AOF={} (rewrites={}) | CRC32C=0x{:08x} | scripts={}",
                state.server.ks.total_keys(),
                format_bytes_human(state.server.ks.approx_memory_bytes()),
                format_bytes_human(state.server.aof_buf.len()),
                state.server.aof_rewrites,
                state.server.last_snap_crc,
                state.server.scripts.len(),
            );
            tree.label_val(NODE_PER_INFO_SUMMARY, lay.per_info_card, "Persistence & INFO", &info);
        }
    }

    // 5. Status Bar
    tree.label_val(NODE_STATUS_BAR, lay.status_bar, "Status", &state.status_msg);
    tree
}

pub fn handle_semantic_act(
    state: &mut KeyFluxState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Focus => match node_id {
            NODE_INPUT_FILTER if state.tab == ViewTab::KeyExplorer => {
                state.focus = FocusTarget::FilterInput;
                SemanticOutcome::Ok
            }
            NODE_INPUT_CMD if state.tab == ViewTab::RespConsole => {
                state.focus = FocusTarget::CmdInput;
                SemanticOutcome::Ok
            }
            NODE_TAB_KEYS..=NODE_TAB_PERSIST | NODE_BTN_RUN..=NODE_BTN_CLEAR => SemanticOutcome::Ok,
            _ => SemanticOutcome::NotFound,
        },
        SemanticAction::SetValue(text) => {
            if state.tab == ViewTab::KeyExplorer && node_id == NODE_INPUT_FILTER {
                state.focus = FocusTarget::FilterInput;
                state.set_filter_pattern(text);
                state.set_status(StatusTone::Info, format!("Filter set to '{}'", state.filter_pattern));
                return SemanticOutcome::Ok;
            }
            if state.tab == ViewTab::RespConsole && node_id == NODE_INPUT_CMD {
                state.focus = FocusTarget::CmdInput;
                state.set_cmd_input(text);
                state.set_status(
                    StatusTone::Info,
                    format!("Command updated ({} bytes).", state.cmd_input.len()),
                );
                return SemanticOutcome::Ok;
            }
            SemanticOutcome::Unsupported
        }
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => match node_id {
            NODE_TAB_KEYS..=NODE_TAB_PERSIST => {
                let idx = (node_id - NODE_TAB_KEYS) as usize;
                state.set_tab(ViewTab::ALL[idx]);
                SemanticOutcome::Ok
            }
            NODE_BTN_RUN => {
                state.handle_hit(Hit::BtnRunCmd);
                SemanticOutcome::Ok
            }
            NODE_BTN_ADD_KEY => {
                state.handle_hit(Hit::BtnAddKey);
                SemanticOutcome::Ok
            }
            NODE_BTN_SAVE_SNAP => {
                state.handle_hit(Hit::BtnSaveSnap);
                SemanticOutcome::Ok
            }
            NODE_BTN_REWRITE_AOF => {
                state.handle_hit(Hit::BtnRewriteAof);
                SemanticOutcome::Ok
            }
            NODE_BTN_TOGGLE_SRV => {
                state.handle_hit(Hit::BtnToggleServer);
                SemanticOutcome::Ok
            }
            NODE_BTN_CLEAR => {
                state.handle_hit(Hit::BtnClear);
                SemanticOutcome::Ok
            }
            id if (NODE_DB_PILL_BASE..NODE_DB_PILL_BASE + DB_PILL_COUNT as u32).contains(&id) => {
                state.select_db((id - NODE_DB_PILL_BASE) as usize);
                SemanticOutcome::Ok
            }
            id if (NODE_TYPE_PILL_BASE..NODE_TYPE_PILL_BASE + TYPE_FILTER_COUNT as u32)
                .contains(&id) =>
            {
                let i = (id - NODE_TYPE_PILL_BASE) as usize;
                state.set_type_filter(TypeFilter::ALL[i]);
                SemanticOutcome::Ok
            }
            id if (NODE_PRESET_BASE..NODE_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
                let i = (id - NODE_PRESET_BASE) as usize;
                state.apply_preset(i);
                SemanticOutcome::Ok
            }
            _ => match state.tab {
                ViewTab::KeyExplorer => match node_id {
                    NODE_INPUT_FILTER => {
                        state.focus = FocusTarget::FilterInput;
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_KEYS_UP => {
                        state.handle_hit(Hit::BtnKeysUp);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_KEYS_DOWN => {
                        state.handle_hit(Hit::BtnKeysDown);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_EXPIRE_60 => {
                        state.handle_hit(Hit::BtnExpire60);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PERSIST_KEY => {
                        state.handle_hit(Hit::BtnPersistKey);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_DELETE_KEY => {
                        state.handle_hit(Hit::BtnDeleteKey);
                        SemanticOutcome::Ok
                    }
                    id if (NODE_DYNAMIC_BASE..NODE_DYNAMIC_BASE + VISIBLE_KEYS as u32)
                        .contains(&id) =>
                    {
                        state.handle_hit(Hit::KeyRow((id - NODE_DYNAMIC_BASE) as usize));
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::RespConsole => match node_id {
                    NODE_INPUT_CMD => {
                        state.focus = FocusTarget::CmdInput;
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_CON_UP => {
                        state.handle_hit(Hit::BtnConsoleUp);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_CON_DOWN => {
                        state.handle_hit(Hit::BtnConsoleDown);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::PubSubStreams => match node_id {
                    NODE_BTN_PS_PUBLISH => {
                        state.handle_hit(Hit::BtnPublishSample);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PS_SUB_TOGGLE => {
                        state.handle_hit(Hit::BtnSubToggle);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_ADD => {
                        state.handle_hit(Hit::BtnStreamAdd);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_READ => {
                        state.handle_hit(Hit::BtnStreamReadGroup);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_STRM_ACK => {
                        state.handle_hit(Hit::BtnStreamAck);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::Server6379 => match node_id {
                    NODE_BTN_SRV_START_STOP => {
                        state.handle_hit(Hit::BtnServerStartStop);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_SRV_SELFTEST => {
                        state.handle_hit(Hit::BtnServerSelfTest);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
                ViewTab::PersistStats => match node_id {
                    NODE_BTN_PER_SAVE => {
                        state.handle_hit(Hit::BtnPersistSave);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_REWRITE => {
                        state.handle_hit(Hit::BtnPersistRewrite);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_RESEED => {
                        state.handle_hit(Hit::BtnReseedSample);
                        SemanticOutcome::Ok
                    }
                    NODE_BTN_PER_FLUSH => {
                        state.handle_hit(Hit::BtnFlushDb);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::NotFound,
                },
            },
        },
    }
}
