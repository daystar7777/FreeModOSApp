//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for LocalDrop.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Every interactive control and key diagnostic readout is exposed via stable IDs
//! with exact layout rectangles matching `ui.rs`, strict password/PIN redaction,
//! and zero-coordinate semantic action handling.

use alloc::{format, string::String};
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, LogActor, Role, SemanticAction, SemanticLogger,
    SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SECRET, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    format_bytes, now_ms, parent_dir, sha256_hex, short_hash, AppState, DeviceType, HistoryFilter,
    InputField, Layout, Protocol, QueueItemStatus, StatusTone, Tab, BROWSER_ROWS, HISTORY_ROWS,
    INBOX_ROWS, OFFER_ROWS, PEER_ROWS, QUEUE_ROWS,
};

/// Stable semantic node IDs grouped by logical region.
/// - `10..=29`: Persistent sidebar navigation tabs, actions, and device/target panels
/// - `30..=59`: Active view toolbar, action buttons, checkboxes, filters, row actions
/// - `60..=79`: Active view textboxes and secret PIN password inputs
/// - `80..=119`: Active view visible list items
/// - `120..=139`: Status bar, headings, metrics, and read-only diagnostic panels
pub mod ids {
    // Persistent sidebar (10..=29)
    pub const TAB_SEND: u32 = 10;
    pub const TAB_PEERS: u32 = 11;
    pub const TAB_RECEIVE: u32 = 12;
    pub const TAB_HISTORY: u32 = 13;
    pub const TAB_SETTINGS: u32 = 14;
    pub const SIDEBAR_PING: u32 = 20;
    pub const SIDEBAR_COPY_FP: u32 = 21;
    pub const SIDEBAR_TARGET_PANEL: u32 = 22;
    pub const SIDEBAR_IDENTITY_PANEL: u32 = 23;

    // Send view actions (30..=51)
    pub const SEND_HASH_ALL: u32 = 30;
    pub const SEND_PUSH_NOW: u32 = 31;
    pub const BROWSER_UP: u32 = 32;
    pub const BROWSER_REFRESH: u32 = 33;
    pub const BROWSER_NEW_SAMPLE: u32 = 34;
    pub const BROWSER_PREV: u32 = 35;
    pub const BROWSER_NEXT: u32 = 36;
    pub const QUEUE_SAVE_MANIFEST: u32 = 37;
    pub const QUEUE_CLEAR: u32 = 38;
    pub const QUEUE_PREV: u32 = 39;
    pub const QUEUE_NEXT: u32 = 40;
    pub const COPY_MANIFEST_JSON: u32 = 41;
    pub const SEND_PROTO_HTTPS: u32 = 42;
    pub const SEND_ANNOUNCE: u32 = 43;
    pub const QUICK_PEER_BASE: u32 = 44; // 44..=47
    pub const QUEUE_REMOVE_BASE: u32 = 48; // 48..=51

    // Peers view actions (30..=40)
    pub const PEERS_PROBE_SELECTED: u32 = 30;
    pub const PEERS_ADD_NEW: u32 = 31;
    pub const PEER_PROTO_HTTPS: u32 = 32;
    pub const PEER_TYPE_CYCLE: u32 = 33;
    pub const PEER_SAVE: u32 = 34;
    pub const PEER_PING: u32 = 35;
    pub const PEER_REGISTER: u32 = 36;
    pub const PEER_USE_IN_SEND: u32 = 37;
    pub const PEER_DELETE: u32 = 38;
    pub const PEERS_PREV: u32 = 39;
    pub const PEERS_NEXT: u32 = 40;

    // Receive view actions (30..=37)
    pub const RECEIVE_FETCH_OFFER: u32 = 30;
    pub const RECEIVE_DOWNLOAD_ALL: u32 = 31;
    pub const RECEIVE_STAGE_DEMO: u32 = 32;
    pub const INBOX_VERIFY_ALL: u32 = 33;
    pub const INBOX_REFRESH: u32 = 34;
    pub const OFFER_PULL_BASE: u32 = 35; // 35..=37

    // History view actions (30..=38)
    pub const HISTORY_EXPORT: u32 = 30;
    pub const HISTORY_CLEAR: u32 = 31;
    pub const HISTORY_FILTER_ALL: u32 = 32;
    pub const HISTORY_FILTER_SENT: u32 = 33;
    pub const HISTORY_FILTER_RECEIVED: u32 = 34;
    pub const HISTORY_FILTER_PROBES: u32 = 35;
    pub const HISTORY_PREV: u32 = 36;
    pub const HISTORY_NEXT: u32 = 37;
    pub const HISTORY_COPY_SHA: u32 = 38;

    // Settings view actions (30..=35)
    pub const CFG_SAVE: u32 = 30;
    pub const CFG_CHECK_LAN: u32 = 31;
    pub const CFG_PROTO_HTTPS: u32 = 32;
    pub const CFG_TYPE_CYCLE: u32 = 33;
    pub const CFG_REGEN_FP: u32 = 34;
    pub const CFG_COPY_FP: u32 = 35;

    // Inputs across views (60..=72, unique per field!)
    pub const INPUT_SEND_HOST: u32 = 60;
    pub const INPUT_SEND_PORT: u32 = 61;
    pub const INPUT_SEND_PIN: u32 = 62; // Password (secret)
    pub const INPUT_PEER_ALIAS: u32 = 63;
    pub const INPUT_PEER_HOST: u32 = 64;
    pub const INPUT_PEER_PORT: u32 = 65;
    pub const INPUT_PEER_MODEL: u32 = 66;
    pub const INPUT_PULL_ENDPOINT: u32 = 67;
    pub const INPUT_PULL_PIN: u32 = 68; // Password (secret)
    pub const INPUT_CFG_ALIAS: u32 = 69;
    pub const INPUT_CFG_MODEL: u32 = 70;
    pub const INPUT_CFG_PORT: u32 = 71;
    pub const INPUT_CFG_PIN: u32 = 72; // Password (secret)

    // ScrollArea list parents per tab (75..=76)
    pub const BROWSER_SCROLL: u32 = 75;
    pub const QUEUE_SCROLL: u32 = 76;
    pub const PEERS_SCROLL: u32 = 75;
    pub const OFFERS_SCROLL: u32 = 75;
    pub const INBOX_SCROLL: u32 = 76;
    pub const HISTORY_SCROLL: u32 = 75;

    // Visible list items (80..=119)
    pub const BROWSER_ROW_BASE: u32 = 80; // 80..=88
    pub const QUEUE_ROW_BASE: u32 = 90; // 90..=93
    pub const PEER_ROW_BASE: u32 = 80; // 80..=85
    pub const OFFER_ROW_BASE: u32 = 80; // 80..=82
    pub const INBOX_ROW_BASE: u32 = 90; // 90..=93
    pub const HISTORY_ROW_BASE: u32 = 80; // 80..=85

    // Readouts & diagnostics (120..=129)
    pub const STATUS_BAR: u32 = 120;
    pub const VIEW_HEADING: u32 = 121;
    pub const READOUT_1: u32 = 122;
    pub const READOUT_2: u32 = 123;
    pub const READOUT_3: u32 = 124;
    pub const READOUT_4: u32 = 125;
}

/// Optional bare-metal OS/filesystem/network side effect triggered by a semantic action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformOp {
    None,
    RefreshBrowser,
    RefreshInbox,
    HashQueuedIndex(usize),
    HashAllQueued,
    SendQueueNow,
    CreateSampleNote,
    ExportManifestJson,
    CopyManifestJson,
    CopyFingerprint,
    ProbeActivePeer,
    RegisterActivePeer,
    SavePeers,
    SaveConfig,
    RegenFingerprint,
    CheckLanAdapter,
    FetchRemoteOffer,
    PullAllOffers,
    PullOfferIndex(usize),
    VerifyAllInbox,
    CopyInboxPath(usize),
    ExportHistoryLog,
    SaveHistory,
    CopyHistorySha,
}

fn tab_id(tab: Tab) -> u32 {
    match tab {
        Tab::Send => ids::TAB_SEND,
        Tab::Peers => ids::TAB_PEERS,
        Tab::Receive => ids::TAB_RECEIVE,
        Tab::History => ids::TAB_HISTORY,
        Tab::Settings => ids::TAB_SETTINGS,
    }
}

fn tab_from_id(id: u32) -> Option<Tab> {
    match id {
        ids::TAB_SEND => Some(Tab::Send),
        ids::TAB_PEERS => Some(Tab::Peers),
        ids::TAB_RECEIVE => Some(Tab::Receive),
        ids::TAB_HISTORY => Some(Tab::History),
        ids::TAB_SETTINGS => Some(Tab::Settings),
        _ => None,
    }
}

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<send|peers|receive|history|settings>",
        summary: "Switch active LocalDrop view tab",
    },
    CommandSpec {
        verb: "send.target",
        args: "[host=<IP>] [port=<N>] [proto=<http|https>]",
        summary: "Configure Send target peer endpoint",
    },
    CommandSpec {
        verb: "send.pin",
        args: "<PIN|clear>",
        summary: "Set or clear Send PIN (redacted)",
    },
    CommandSpec {
        verb: "send.hash",
        args: "",
        summary: "Compute SHA-256 digests for queued files",
    },
    CommandSpec {
        verb: "send.push",
        args: "",
        summary: "Prepare and upload queued files to peer",
    },
    CommandSpec {
        verb: "send.announce",
        args: "",
        summary: "Announce device via POST /register",
    },
    CommandSpec {
        verb: "send.manifest",
        args: "<save|copy>",
        summary: "Save or copy LocalSend v2 manifest JSON",
    },
    CommandSpec {
        verb: "browser.up",
        args: "",
        summary: "Navigate file browser to parent dir",
    },
    CommandSpec {
        verb: "browser.refresh",
        args: "",
        summary: "Refresh active file browser directory",
    },
    CommandSpec {
        verb: "browser.sample",
        args: "",
        summary: "Create and queue quick sample note",
    },
    CommandSpec {
        verb: "browser.toggle",
        args: "<idx>",
        summary: "Open dir or toggle file in transfer queue",
    },
    CommandSpec {
        verb: "queue.remove",
        args: "<idx>",
        summary: "Remove queued file by index",
    },
    CommandSpec {
        verb: "queue.clear",
        args: "",
        summary: "Clear all files from transfer queue",
    },
    CommandSpec {
        verb: "peer.select",
        args: "<idx|alias>",
        summary: "Select LAN peer by index or alias",
    },
    CommandSpec {
        verb: "peer.add",
        args: "[alias=<A> host=<H> port=<P> proto=<P>]",
        summary: "Add new LAN peer draft or saved entry",
    },
    CommandSpec {
        verb: "peer.edit",
        args: "[alias=<A>] [host=<H>] [port=<P>] [proto=<P>] [type=<T>] [model=<M>]",
        summary: "Edit selected LAN peer fields and save",
    },
    CommandSpec {
        verb: "peer.delete",
        args: "",
        summary: "Delete currently selected LAN peer",
    },
    CommandSpec {
        verb: "peer.probe",
        args: "",
        summary: "Probe active LAN peer via GET /info",
    },
    CommandSpec {
        verb: "peer.register",
        args: "",
        summary: "Register presence with active peer",
    },
    CommandSpec {
        verb: "peer.use",
        args: "",
        summary: "Use selected peer as Send target",
    },
    CommandSpec {
        verb: "receive.endpoint",
        args: "<URL>",
        summary: "Set remote share endpoint URL",
    },
    CommandSpec {
        verb: "receive.pin",
        args: "<PIN|clear>",
        summary: "Set or clear Receive PIN (redacted)",
    },
    CommandSpec {
        verb: "receive.fetch",
        args: "",
        summary: "Fetch remote LocalSend v2 offer",
    },
    CommandSpec {
        verb: "receive.demo",
        args: "",
        summary: "Stage offline demo offer for pull test",
    },
    CommandSpec {
        verb: "receive.pull",
        args: "<all|idx>",
        summary: "Download and verify offered file(s)",
    },
    CommandSpec {
        verb: "inbox.verify",
        args: "",
        summary: "Verify SHA-256 of all inbox files",
    },
    CommandSpec {
        verb: "inbox.refresh",
        args: "",
        summary: "Refresh local inbox listing",
    },
    CommandSpec {
        verb: "history.filter",
        args: "<all|sent|received|probes>",
        summary: "Filter transfer audit history",
    },
    CommandSpec {
        verb: "history.export",
        args: "",
        summary: "Export transfer audit log to disk",
    },
    CommandSpec {
        verb: "history.clear",
        args: "",
        summary: "Clear transfer audit history",
    },
    CommandSpec {
        verb: "cfg.set",
        args: "[alias=<A>] [model=<M>] [port=<P>] [proto=<P>] [type=<T>] [pin=<PIN>]",
        summary: "Update identity & save config (PIN redacted)",
    },
    CommandSpec {
        verb: "cfg.regen_fp",
        args: "",
        summary: "Regenerate SHA-256 device fingerprint",
    },
    CommandSpec {
        verb: "cfg.copy_fp",
        args: "",
        summary: "Copy device SHA-256 fingerprint",
    },
    CommandSpec {
        verb: "lan.check",
        args: "",
        summary: "Check LAN adapter & DHCP lease",
    },
    CommandSpec {
        verb: "scroll",
        args: "<browser|queue|peers|inbox|history> <up|down|top|bottom>",
        summary: "Scroll active list container",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available LocalDrop commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh peer, queue, inbox & LAN status",
    },
];

/// Returns `true` if a command string sets or contains a PIN or other secret credential.
pub fn is_sensitive_command_text(raw: &str) -> bool {
    if contains_secret_pattern(raw) {
        return true;
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "pin")
        || verb_eq(verb, "send.pin")
        || verb_eq(verb, "receive.pin")
        || verb_eq(verb, "pull.pin")
        || verb_eq(verb, "cfg.pin")
        || verb_eq(verb, "set_pin")
    {
        return true;
    }
    if parse_kv_arg(args, "pin").is_some() {
        return true;
    }
    let low = raw.to_ascii_lowercase();
    low.contains("pin=")
}

/// Build a semantic tree snapshot for `dispatch_semantic_act_logged` / `dispatch_action_logged`,
/// marking `node_id` with `ST_SECRET` whenever `raw_arg` contains a PIN or secret so the
/// automatic semantic log redacts it cleanly to `"[REDACTED]"`.
pub fn build_semantic_tree_for_dispatch(
    state: &AppState,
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
        masked.push_child(n.id, n.parent_id, n.role, states, n.rect, &n.label, &n.value);
    }
    masked
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LocalDrop.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("localdrop", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

/// Build the complete, deterministic OS-native Semantic Control v3 tree for the active window state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // ---- Root Command/Action Controller (`NID_APP_CTL = 1`, zero secrets!) ----
    let (proto, host, port) = state.active_send_target();
    let ctl_summary = format!(
        "{} | {} queued ({}) | {}://{}:{} | {} peers",
        state.tab.label(),
        state.queue.len(),
        format_bytes(state.queue_total_bytes()),
        proto.as_str(),
        host,
        port,
        state.peers.len()
    );
    tree.app_control(Layout::app_control_rect(), "LocalDrop Control", &ctl_summary);

    // ---- Persistent Sidebar Navigation & Device Summary ----
    for tab in Tab::ALL {
        tree.tab(
            tab_id(tab),
            Layout::nav_tab_rect(tab),
            tab.label(),
            state.tab == tab,
            false,
        );
    }

    let target_val = if let Some(p) = state.active_peer() {
        format!(
            "{} {} [{}]",
            p.alias,
            p.endpoint_url(),
            p.status.label()
        )
    } else {
        let (proto, host, port) = state.active_send_target();
        format!("{}://{}:{} [Custom]", proto.as_str(), host, port)
    };
    tree.panel(
        ids::SIDEBAR_TARGET_PANEL,
        Rect::from_xywh(10, 326, 172, 64),
        "Active Target Peer",
        &target_val,
    );
    tree.button(
        ids::SIDEBAR_PING,
        Layout::sidebar_ping_btn(),
        "Ping Peer (/info)",
        true,
        false,
    );

    let id_val = format!(
        "{} :{} {} fp={}",
        state.identity.alias,
        state.identity.port,
        state.identity.protocol.label(),
        short_hash(&state.identity.fingerprint)
    );
    tree.panel(
        ids::SIDEBAR_IDENTITY_PANEL,
        Rect::from_xywh(10, 434, 172, 58),
        "This Device",
        &id_val,
    );
    tree.button(
        ids::SIDEBAR_COPY_FP,
        Layout::sidebar_copy_fp_btn(),
        "Copy Fingerprint",
        true,
        false,
    );

    // ---- Active Tab Content ----
    match state.tab {
        Tab::Send => build_send_nodes(&mut tree, state),
        Tab::Peers => build_peers_nodes(&mut tree, state),
        Tab::Receive => build_receive_nodes(&mut tree, state),
        Tab::History => build_history_nodes(&mut tree, state),
        Tab::Settings => build_settings_nodes(&mut tree, state),
    }

    // ---- Persistent Status Bar Readout ----
    tree.label_val(
        ids::STATUS_BAR,
        Layout::statusbar_rect(),
        "Status",
        &state.status_text,
    );

    tree
}

fn build_send_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.heading(
        ids::VIEW_HEADING,
        Rect::from_xywh(200, 38, 412, 36),
        "Send Files over LAN",
    );
    tree.button(
        ids::SEND_HASH_ALL,
        Layout::send_hash_all_btn(),
        "Hash All",
        true,
        false,
    );
    tree.button(
        ids::SEND_PUSH_NOW,
        Layout::send_push_btn(),
        "Send Now",
        true,
        false,
    );

    // Browser panel header + actions
    tree.label_val(
        ids::READOUT_1,
        Rect::from_xywh(206, 89, 160, 22),
        "Current Directory",
        &state.current_dir,
    );
    tree.button(
        ids::BROWSER_UP,
        Layout::browser_up_btn(),
        "Parent Directory (Up)",
        state.current_dir != "/home",
        false,
    );
    tree.button(
        ids::BROWSER_REFRESH,
        Layout::browser_refresh_btn(),
        "Refresh Directory",
        true,
        false,
    );
    tree.button(
        ids::BROWSER_NEW_SAMPLE,
        Layout::browser_new_sample_btn(),
        "New Sample Note (+Note)",
        true,
        false,
    );
    tree.button(
        ids::BROWSER_PREV,
        Layout::browser_prev_btn(),
        "Browser Previous Page",
        state.browser_scroll > 0,
        false,
    );
    tree.button(
        ids::BROWSER_NEXT,
        Layout::browser_next_btn(),
        "Browser Next Page",
        state.browser_scroll + BROWSER_ROWS < state.browser_entries.len(),
        false,
    );

    // Browser ScrollArea parent + visible entries
    let b_scroll_val = format!("{}/{}", state.browser_scroll, state.browser_entries.len());
    tree.scrollarea(
        ids::BROWSER_SCROLL,
        Layout::browser_card(),
        "File Browser",
        &b_scroll_val,
    );
    for i in 0..BROWSER_ROWS {
        let idx = state.browser_scroll + i;
        let Some(entry) = state.browser_entries.get(idx) else {
            break;
        };
        let queued = !entry.is_dir && state.is_path_queued(&entry.full_path);
        let label = if entry.is_dir {
            format!("Dir: {}", entry.name)
        } else {
            format!("File: {}", entry.name)
        };
        let val = if entry.is_dir {
            String::from("DIR")
        } else if queued {
            format!("{} [queued]", format_bytes(entry.size))
        } else {
            format_bytes(entry.size)
        };
        tree.list_item_in(
            ids::BROWSER_ROW_BASE + i as u32,
            ids::BROWSER_SCROLL,
            Layout::browser_row_rect(i),
            &label,
            &val,
            queued || idx == state.selected_browser,
        );
    }

    // Queue panel header + actions
    let qsum = format!(
        "{} files ({}), {}/{} SHA-256 verified",
        state.queue.len(),
        format_bytes(state.queue_total_bytes()),
        state.queue_hashed_count(),
        state.queue.len()
    );
    tree.label_val(
        ids::READOUT_2,
        Rect::from_xywh(512, 89, 188, 22),
        "Queue Summary",
        &qsum,
    );
    tree.button(
        ids::QUEUE_SAVE_MANIFEST,
        Layout::queue_save_btn(),
        "Save Manifest",
        true,
        false,
    );
    tree.button(
        ids::QUEUE_CLEAR,
        Layout::queue_clear_btn(),
        "Clear Queue",
        true,
        false,
    );
    tree.button(
        ids::QUEUE_PREV,
        Layout::queue_prev_btn(),
        "Queue Scroll Up",
        state.queue_scroll > 0,
        false,
    );
    tree.button(
        ids::QUEUE_NEXT,
        Layout::queue_next_btn(),
        "Queue Scroll Down",
        state.queue_scroll + QUEUE_ROWS < state.queue.len(),
        false,
    );

    // Queue ScrollArea parent + visible queued files + remove buttons
    let q_scroll_val = format!("{}/{}", state.queue_scroll, state.queue.len());
    tree.scrollarea(
        ids::QUEUE_SCROLL,
        Layout::queue_card(),
        "Transfer Queue",
        &q_scroll_val,
    );
    for i in 0..QUEUE_ROWS {
        let idx = state.queue_scroll + i;
        let Some(item) = state.queue.get(idx) else {
            break;
        };
        let r = Layout::queue_row_rect(i);
        let item_rect = Rect::new(r.left, r.top, r.right - 26, r.bottom);
        let q_label = format!("Queued ({}): {}", item.id, item.name);
        let sha_tag = if item.sha256.is_empty() {
            String::from("unhashed")
        } else {
            short_hash(&item.sha256)
        };
        let q_val = format!(
            "{} [{}] sha256={}",
            format_bytes(item.size),
            item.status.label(),
            sha_tag
        );
        tree.list_item_in(
            ids::QUEUE_ROW_BASE + i as u32,
            ids::QUEUE_SCROLL,
            item_rect,
            &q_label,
            &q_val,
            item.status == QueueItemStatus::Sent,
        );
        let rm_label = format!("Remove {} ({})", item.name, item.id);
        tree.button(
            ids::QUEUE_REMOVE_BASE + i as u32,
            Layout::queue_remove_btn(i),
            &rm_label,
            true,
            false,
        );
    }

    // Manifest preview readout + copy button
    let manifest_val = if let Some(first) = state.queue.first() {
        format!(
            "POST /v2/prepare-upload ({} files, {}) f1={} sha={}",
            state.queue.len(),
            format_bytes(state.queue_total_bytes()),
            first.name,
            if first.sha256.is_empty() {
                String::from("pending")
            } else {
                short_hash(&first.sha256)
            }
        )
    } else {
        String::from("POST /v2/prepare-upload (0 files queued)")
    };
    tree.panel(
        ids::READOUT_3,
        Rect::from_xywh(512, 362, 292, 58),
        "LocalSend v2 Manifest Preview",
        &manifest_val,
    );
    tree.button(
        ids::COPY_MANIFEST_JSON,
        Layout::copy_manifest_btn(),
        "Copy Manifest JSON",
        true,
        false,
    );

    // Quick target peer chips
    for (i, peer) in state.peers.iter().take(4).enumerate() {
        let label = format!("Quick Peer {}: {}", i + 1, peer.alias);
        tree.button(
            ids::QUICK_PEER_BASE + i as u32,
            Layout::quick_peer_chip(i),
            &label,
            true,
            i == state.selected_peer,
        );
    }

    // Target inputs & controls
    tree.textbox(
        ids::INPUT_SEND_HOST,
        Layout::send_host_input(),
        "Peer Host / IP",
        &state.send_host,
        state.focused_input == Some(InputField::SendHost),
    );
    tree.push(
        ids::INPUT_SEND_PORT,
        Role::Textbox,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SET_VALUE
            | CAP_ADJUST
            | if state.focused_input == Some(InputField::SendPort) {
                ST_FOCUSED
            } else {
                0
            },
        Layout::send_port_input(),
        "Peer Port",
        &state.send_port,
    );
    tree.checkbox(
        ids::SEND_PROTO_HTTPS,
        Layout::send_proto_btn(),
        "Send Protocol HTTPS",
        state.send_proto == Protocol::Https,
        true,
    );
    tree.password(
        ids::INPUT_SEND_PIN,
        Layout::send_pin_input(),
        "Send PIN (Optional)",
        state.focused_input == Some(InputField::SendPin),
    );
    tree.button(
        ids::SEND_ANNOUNCE,
        Layout::send_announce_btn(),
        "Register /v2",
        true,
        false,
    );
}

fn build_peers_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.heading(
        ids::VIEW_HEADING,
        Rect::from_xywh(200, 38, 400, 36),
        "LAN Peer Directory",
    );
    tree.button(
        ids::PEERS_PROBE_SELECTED,
        Layout::peers_probe_btn(),
        "Probe /info",
        true,
        false,
    );
    tree.button(
        ids::PEERS_ADD_NEW,
        Layout::peers_add_btn(),
        "Add Peer",
        true,
        false,
    );
    tree.button(
        ids::PEERS_PREV,
        Layout::peers_prev_btn(),
        "Peers Previous Page",
        state.peer_scroll > 0,
        false,
    );
    tree.button(
        ids::PEERS_NEXT,
        Layout::peers_next_btn(),
        "Peers Next Page",
        state.peer_scroll + PEER_ROWS < state.peers.len(),
        false,
    );

    let p_scroll_val = format!("{}/{}", state.peer_scroll, state.peers.len());
    tree.scrollarea(
        ids::PEERS_SCROLL,
        Layout::peers_list_card(),
        "LAN Peers List",
        &p_scroll_val,
    );
    for i in 0..PEER_ROWS {
        let idx = state.peer_scroll + i;
        let Some(peer) = state.peers.get(idx) else {
            break;
        };
        let label = format!("Peer {}: {}", idx + 1, peer.alias);
        let val = format!(
            "{} {} [{}]",
            peer.endpoint_url(),
            peer.device_type.as_str(),
            peer.status.label()
        );
        tree.list_item_in(
            ids::PEER_ROW_BASE + i as u32,
            ids::PEERS_SCROLL,
            Layout::peer_row_rect(i),
            &label,
            &val,
            idx == state.selected_peer,
        );
    }

    let detail_val = if let Some(p) = state.active_peer() {
        format!(
            "{} ({}) fp={} — {}",
            p.alias,
            p.status.label(),
            short_hash(&p.fingerprint),
            p.last_note
        )
    } else {
        String::from("No peer selected")
    };
    tree.panel(
        ids::READOUT_1,
        Rect::from_xywh(212, 326, 586, 22),
        "Selected Peer Details",
        &detail_val,
    );

    tree.textbox(
        ids::INPUT_PEER_ALIAS,
        Layout::peer_alias_input(),
        "Peer Alias",
        &state.edit_peer_alias,
        state.focused_input == Some(InputField::PeerAlias),
    );
    tree.textbox(
        ids::INPUT_PEER_HOST,
        Layout::peer_host_input(),
        "Peer Host / IPv4",
        &state.edit_peer_host,
        state.focused_input == Some(InputField::PeerHost),
    );
    tree.push(
        ids::INPUT_PEER_PORT,
        Role::Textbox,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SET_VALUE
            | CAP_ADJUST
            | if state.focused_input == Some(InputField::PeerPort) {
                ST_FOCUSED
            } else {
                0
            },
        Layout::peer_port_input(),
        "Peer Port",
        &state.edit_peer_port,
    );
    tree.checkbox(
        ids::PEER_PROTO_HTTPS,
        Layout::peer_proto_btn(),
        "Peer Protocol HTTPS",
        state.edit_peer_proto == Protocol::Https,
        true,
    );
    let type_lbl = format!("Peer Device Type: {}", state.edit_peer_type.as_str());
    tree.button(
        ids::PEER_TYPE_CYCLE,
        Layout::peer_type_btn(),
        &type_lbl,
        true,
        false,
    );
    tree.textbox(
        ids::INPUT_PEER_MODEL,
        Layout::peer_model_input(),
        "Peer Model / Description",
        &state.edit_peer_model,
        state.focused_input == Some(InputField::PeerModel),
    );

    tree.button(
        ids::PEER_SAVE,
        Layout::peer_save_btn(),
        "Save Peer",
        true,
        false,
    );
    tree.button(
        ids::PEER_PING,
        Layout::peer_ping_btn(),
        "Ping /info",
        true,
        false,
    );
    tree.button(
        ids::PEER_REGISTER,
        Layout::peer_register_btn(),
        "Register Peer",
        true,
        false,
    );
    tree.button(
        ids::PEER_USE_IN_SEND,
        Layout::peer_use_btn(),
        "Use in Send",
        true,
        false,
    );
    tree.button(
        ids::PEER_DELETE,
        Layout::peer_delete_btn(),
        "Delete Peer",
        true,
        false,
    );
}

fn build_receive_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.heading(
        ids::VIEW_HEADING,
        Rect::from_xywh(200, 38, 396, 36),
        "Receive & Pull Files",
    );
    tree.button(
        ids::RECEIVE_FETCH_OFFER,
        Layout::receive_fetch_btn(),
        "Fetch Offer",
        true,
        false,
    );
    tree.button(
        ids::RECEIVE_DOWNLOAD_ALL,
        Layout::receive_download_all_btn(),
        "Download All",
        true,
        false,
    );

    tree.textbox(
        ids::INPUT_PULL_ENDPOINT,
        Layout::pull_endpoint_input(),
        "Share Endpoint URL",
        &state.pull_endpoint,
        state.focused_input == Some(InputField::PullEndpoint),
    );
    tree.password(
        ids::INPUT_PULL_PIN,
        Layout::pull_pin_input(),
        "Download PIN (Optional)",
        state.focused_input == Some(InputField::PullPin),
    );
    tree.button(
        ids::RECEIVE_STAGE_DEMO,
        Layout::receive_stage_demo_btn(),
        "Stage Demo Offer",
        true,
        false,
    );

    let session_val = format!(
        "{} session={} ({} files)",
        state.pull_peer_alias,
        if state.pull_session_id.is_empty() {
            "--"
        } else {
            &state.pull_session_id
        },
        state.remote_offers.len()
    );
    tree.label_val(
        ids::READOUT_1,
        Rect::from_xywh(212, 172, 586, 22),
        "Remote Offer Session",
        &session_val,
    );

    let offers_val = format!("0/{}", state.remote_offers.len());
    tree.scrollarea(
        ids::OFFERS_SCROLL,
        Layout::receive_offers_card(),
        "Remote Offers List",
        &offers_val,
    );
    for i in 0..OFFER_ROWS.min(state.remote_offers.len()) {
        let offer = &state.remote_offers[i];
        let r = Layout::offer_row_rect(i);
        let item_rect = Rect::new(r.left, r.top, r.right - 76, r.bottom);
        let label = format!("Offer {}: {}", i + 1, offer.file_name);
        let val = format!(
            "{} sha256={} [{}]",
            format_bytes(offer.size),
            if offer.sha256.is_empty() {
                String::from("none")
            } else {
                short_hash(&offer.sha256)
            },
            if offer.verified {
                "VERIFIED"
            } else if offer.downloaded {
                "SAVED"
            } else {
                "READY"
            }
        );
        tree.list_item_in(
            ids::OFFER_ROW_BASE + i as u32,
            ids::OFFERS_SCROLL,
            item_rect,
            &label,
            &val,
            offer.verified,
        );
        let pull_lbl = if offer.downloaded {
            format!("Re-Pull Offer {}: {}", i + 1, offer.file_name)
        } else {
            format!("Pull Offer {}: {}", i + 1, offer.file_name)
        };
        tree.button(
            ids::OFFER_PULL_BASE + i as u32,
            Layout::offer_pull_btn(i),
            &pull_lbl,
            true,
            offer.downloaded,
        );
    }

    let inbox_summary = format!(
        "{} file(s) in /home/.appdata/localdrop/inbox/",
        state.inbox_entries.len()
    );
    tree.label_val(
        ids::READOUT_2,
        Rect::from_xywh(212, 333, 416, 24),
        "Local Inbox Summary",
        &inbox_summary,
    );
    tree.button(
        ids::INBOX_VERIFY_ALL,
        Layout::inbox_verify_btn(),
        "Verify SHA",
        true,
        false,
    );
    tree.button(
        ids::INBOX_REFRESH,
        Layout::inbox_refresh_btn(),
        "Refresh Inbox",
        true,
        false,
    );

    let inbox_scroll_val = format!("{}/{}", state.inbox_scroll, state.inbox_entries.len());
    tree.scrollarea(
        ids::INBOX_SCROLL,
        Layout::inbox_card(),
        "Inbox Files List",
        &inbox_scroll_val,
    );
    for i in 0..INBOX_ROWS {
        let idx = state.inbox_scroll + i;
        let Some(entry) = state.inbox_entries.get(idx) else {
            break;
        };
        let label = format!("Inbox: {}", entry.name);
        let val = format!(
            "{} [{}] sha256={}",
            format_bytes(entry.size),
            if entry.verified { "VERIFIED" } else { "SAVED" },
            if entry.sha256.is_empty() {
                String::from("unverified")
            } else {
                short_hash(&entry.sha256)
            }
        );
        tree.list_item_in(
            ids::INBOX_ROW_BASE + i as u32,
            ids::INBOX_SCROLL,
            Layout::inbox_row_rect(i),
            &label,
            &val,
            entry.verified,
        );
    }
}

fn build_history_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.heading(
        ids::VIEW_HEADING,
        Rect::from_xywh(200, 38, 412, 36),
        "Transfer History & Audit Log",
    );
    tree.button(
        ids::HISTORY_EXPORT,
        Layout::history_export_btn(),
        "Export Log",
        true,
        false,
    );
    tree.button(
        ids::HISTORY_CLEAR,
        Layout::history_clear_btn(),
        "Clear Log",
        true,
        false,
    );

    let (total, bytes, rate) = state.history_metrics();
    tree.label_val(
        ids::READOUT_1,
        Layout::history_metric_card(0),
        "Total Events",
        &format!("{}", total),
    );
    tree.label_val(
        ids::READOUT_2,
        Layout::history_metric_card(1),
        "Verified Data",
        &format_bytes(bytes),
    );
    tree.label_val(
        ids::READOUT_3,
        Layout::history_metric_card(2),
        "Pass Rate",
        &format!("{}%", rate),
    );

    for (id, f, lbl) in [
        (ids::HISTORY_FILTER_ALL, HistoryFilter::All, "Filter: All"),
        (ids::HISTORY_FILTER_SENT, HistoryFilter::Sent, "Filter: Sent"),
        (
            ids::HISTORY_FILTER_RECEIVED,
            HistoryFilter::Received,
            "Filter: Received",
        ),
        (
            ids::HISTORY_FILTER_PROBES,
            HistoryFilter::Probes,
            "Filter: Probes",
        ),
    ] {
        tree.button(
            id,
            Layout::history_filter_btn(f),
            lbl,
            true,
            state.history_filter == f,
        );
    }

    let filtered = state.filtered_history_indices();
    tree.button(
        ids::HISTORY_PREV,
        Layout::history_prev_btn(),
        "History Previous Page",
        state.history_scroll > 0,
        false,
    );
    tree.button(
        ids::HISTORY_NEXT,
        Layout::history_next_btn(),
        "History Next Page",
        state.history_scroll + HISTORY_ROWS < filtered.len(),
        false,
    );

    let hist_scroll_val = format!("{}/{}", state.history_scroll, filtered.len());
    tree.scrollarea(
        ids::HISTORY_SCROLL,
        Layout::history_table_card(),
        "Transfer History List",
        &hist_scroll_val,
    );
    for i in 0..HISTORY_ROWS {
        let fidx = state.history_scroll + i;
        let Some(&hidx) = filtered.get(fidx) else {
            break;
        };
        let Some(rec) = state.history.get(hidx) else {
            break;
        };
        let label = format!("Record #{}: {}", rec.seq, rec.file_name);
        let val = format!(
            "{} {} {} [{}]",
            rec.direction.tag(),
            rec.peer_alias,
            format_bytes(rec.bytes),
            rec.status_label
        );
        tree.list_item_in(
            ids::HISTORY_ROW_BASE + i as u32,
            ids::HISTORY_SCROLL,
            Layout::history_row_rect(i),
            &label,
            &val,
            fidx == state.selected_history,
        );
    }

    let (insp_val, has_sha) = if let Some(&hidx) = filtered.get(state.selected_history) {
        if let Some(rec) = state.history.get(hidx) {
            let v = format!(
                "#{} {} {} ({}) [{}] sha={} — {}",
                rec.seq,
                rec.direction.tag(),
                rec.file_name,
                rec.peer_alias,
                rec.status_label,
                if rec.sha256.is_empty() {
                    String::from("none")
                } else {
                    short_hash(&rec.sha256)
                },
                rec.detail
            );
            (v, !rec.sha256.is_empty())
        } else {
            (String::from("No transfer record selected"), false)
        }
    } else {
        (String::from("No transfer records match current filter"), false)
    };
    tree.panel(
        ids::READOUT_4,
        Rect::from_xywh(208, 420, 476, 98),
        "Selected Transfer Record",
        &insp_val,
    );
    tree.button(
        ids::HISTORY_COPY_SHA,
        Layout::history_copy_sha_btn(),
        "Copy Record SHA-256",
        has_sha,
        false,
    );
}

fn build_settings_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.heading(
        ids::VIEW_HEADING,
        Rect::from_xywh(200, 38, 396, 36),
        "Device Identity & Network",
    );
    tree.button(
        ids::CFG_SAVE,
        Layout::cfg_save_btn(),
        "Save Config",
        true,
        false,
    );
    tree.button(
        ids::CFG_CHECK_LAN,
        Layout::cfg_check_lan_btn(),
        "Check LAN",
        true,
        false,
    );

    tree.textbox(
        ids::INPUT_CFG_ALIAS,
        Layout::cfg_alias_input(),
        "Device Alias",
        &state.cfg_alias,
        state.focused_input == Some(InputField::CfgAlias),
    );
    tree.textbox(
        ids::INPUT_CFG_MODEL,
        Layout::cfg_model_input(),
        "Device Model",
        &state.cfg_model,
        state.focused_input == Some(InputField::CfgModel),
    );
    tree.push(
        ids::INPUT_CFG_PORT,
        Role::Textbox,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SET_VALUE
            | CAP_ADJUST
            | if state.focused_input == Some(InputField::CfgPort) {
                ST_FOCUSED
            } else {
                0
            },
        Layout::cfg_port_input(),
        "Default Port",
        &state.cfg_port,
    );
    tree.checkbox(
        ids::CFG_PROTO_HTTPS,
        Layout::cfg_proto_btn(),
        "Default Protocol HTTPS",
        state.cfg_proto == Protocol::Https,
        true,
    );
    tree.password(
        ids::INPUT_CFG_PIN,
        Layout::cfg_pin_input(),
        "Default PIN (Optional)",
        state.focused_input == Some(InputField::CfgPin),
    );
    let dtype_lbl = format!("Device Type: {}", state.cfg_type.as_str());
    tree.button(
        ids::CFG_TYPE_CYCLE,
        Layout::cfg_type_btn(),
        &dtype_lbl,
        true,
        false,
    );

    tree.panel(
        ids::READOUT_1,
        Rect::from_xywh(216, 236, 330, 68),
        "Device SHA-256 Fingerprint",
        &state.identity.fingerprint,
    );
    tree.button(
        ids::CFG_REGEN_FP,
        Layout::cfg_regen_fp_btn(),
        "Regenerate Fingerprint",
        true,
        false,
    );
    tree.button(
        ids::CFG_COPY_FP,
        Layout::cfg_copy_fp_btn(),
        "Copy Device Fingerprint",
        true,
        false,
    );

    let lan_val = format!(
        "{} IP={} GW={} DNS={} MAC={}",
        if state.lan_info.online {
            "ONLINE"
        } else if state.lan_info.probed {
            "OFFLINE"
        } else {
            "UNPROBED"
        },
        state.lan_info.ip,
        state.lan_info.gateway,
        state.lan_info.dns,
        state.lan_info.mac
    );
    tree.panel(
        ids::READOUT_2,
        Rect::from_xywh(216, 336, 282, 174),
        "LAN Adapter Status",
        &lan_val,
    );
    tree.panel(
        ids::READOUT_3,
        Rect::from_xywh(510, 336, 284, 174),
        "LocalSend v2 Protocol Endpoints",
        "/info /register /prepare-upload /upload /prepare-download /download",
    );
}

fn apply_scroll_offset(scroll: &mut usize, total: usize, page: usize, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = total.saturating_sub(page);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        *scroll = scroll.saturating_sub(1);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        *scroll = (*scroll + 1).min(max_s);
        return true;
    }
    if s.eq_ignore_ascii_case("page_up") {
        *scroll = scroll.saturating_sub(page);
        return true;
    }
    if s.eq_ignore_ascii_case("page_down") {
        *scroll = (*scroll + page).min(max_s);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("start") {
        *scroll = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        *scroll = max_s;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, *scroll as i32, 1, 0, max_s as i32) {
        *scroll = next as usize;
        return true;
    }
    false
}

fn parse_tab_arg(arg: &str) -> Option<Tab> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "send" | "files" => Some(Tab::Send),
        "peers" | "lan" | "discovery" => Some(Tab::Peers),
        "receive" | "pull" | "inbox" => Some(Tab::Receive),
        "history" | "log" | "audit" => Some(Tab::History),
        "settings" | "config" | "identity" | "net" => Some(Tab::Settings),
        _ => None,
    }
}

fn parse_proto_arg(arg: &str) -> Option<Protocol> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "http" => Some(Protocol::Http),
        "https" | "tls" => Some(Protocol::Https),
        _ => None,
    }
}

/// Execute a declarative Semantic Control v3 command on `NID_APP_CTL` (`id=1`).
/// Strictly redacts all PIN inputs from both status text and `state.sem_log`!
pub fn execute_app_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, PlatformOp) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, PlatformOp::None);
    }

    let is_secret = is_sensitive_command_text(raw);
    let result: Option<PlatformOp> = if verb_eq(verb, "tab") {
        parse_tab_arg(args).map(|tab| {
            state.focused_input = None;
            state.tab = tab;
            state.set_status(StatusTone::Info, format!("View: {}", tab.label()));
            if tab == Tab::Receive {
                PlatformOp::RefreshInbox
            } else {
                PlatformOp::None
            }
        })
    } else if verb_eq(verb, "send.target") {
        let mut changed = false;
        if let Some(h) = parse_kv_arg(args, "host") {
            if !h.trim().is_empty() {
                state.set_input_value(InputField::SendHost, h);
                changed = true;
            }
        }
        if let Some(p) = parse_kv_arg(args, "port") {
            if p.parse::<u16>().ok().is_some_and(|v| v > 0) {
                state.set_input_value(InputField::SendPort, p);
                changed = true;
            } else {
                return (SemanticOutcome::Unsupported, PlatformOp::None);
            }
        }
        if let Some(pr) = parse_kv_arg(args, "proto") {
            if let Some(proto) = parse_proto_arg(pr) {
                state.send_proto = proto;
                changed = true;
            } else {
                return (SemanticOutcome::Unsupported, PlatformOp::None);
            }
        }
        if changed {
            state.focused_input = None;
            let (proto, host, port) = state.active_send_target();
            state.set_status(
                StatusTone::Ok,
                format!("Send target -> {}://{}:{}", proto.as_str(), host, port),
            );
            Some(PlatformOp::None)
        } else {
            None
        }
    } else if verb_eq(verb, "send.pin") || verb_eq(verb, "pin") {
        let tok = args.trim();
        if tok.is_empty() {
            None
        } else if tok.eq_ignore_ascii_case("clear") || tok.eq_ignore_ascii_case("none") {
            state.send_pin.clear();
            state.set_status(StatusTone::Ok, "Cleared Send PIN");
            Some(PlatformOp::None)
        } else {
            state.set_input_value(InputField::SendPin, tok);
            state.focused_input = None;
            state.set_status(StatusTone::Ok, "Updated Send PIN (hidden)");
            Some(PlatformOp::None)
        }
    } else if verb_eq(verb, "send.hash") {
        let prev = state.tab;
        state.tab = Tab::Send;
        let (out, op) = handle_send_act(state, ids::SEND_HASH_ALL, SemanticAction::Invoke);
        state.tab = prev;
        if out == SemanticOutcome::Ok {
            Some(op)
        } else {
            None
        }
    } else if verb_eq(verb, "send.push") {
        let prev = state.tab;
        state.tab = Tab::Send;
        let (out, op) = handle_send_act(state, ids::SEND_PUSH_NOW, SemanticAction::Invoke);
        state.tab = prev;
        if out == SemanticOutcome::Ok {
            Some(op)
        } else {
            None
        }
    } else if verb_eq(verb, "send.announce") {
        state.focused_input = None;
        state.set_status(StatusTone::Info, "Announcing device via POST /register...");
        Some(PlatformOp::RegisterActivePeer)
    } else if verb_eq(verb, "send.manifest") {
        match args.trim().to_ascii_lowercase().as_str() {
            "save" | "export" => {
                state.set_status(StatusTone::Ok, "Exporting LocalSend v2 manifest JSON...");
                Some(PlatformOp::ExportManifestJson)
            }
            "copy" | "" => {
                state.set_status(
                    StatusTone::Ok,
                    format!("Prepared LocalSend v2 manifest JSON ({} files)", state.queue.len()),
                );
                Some(PlatformOp::CopyManifestJson)
            }
            _ => None,
        }
    } else if verb_eq(verb, "browser.up") {
        if state.current_dir == "/home" {
            state.set_status(StatusTone::Info, "Already at /home");
            Some(PlatformOp::None)
        } else {
            state.current_dir = parent_dir(&state.current_dir);
            state.browser_scroll = 0;
            state.selected_browser = 0;
            state.set_status(StatusTone::Info, format!("Browsing {}", state.current_dir));
            Some(PlatformOp::RefreshBrowser)
        }
    } else if verb_eq(verb, "browser.refresh") {
        state.set_status(StatusTone::Info, format!("Refreshed {}", state.current_dir));
        Some(PlatformOp::RefreshBrowser)
    } else if verb_eq(verb, "browser.sample") {
        state.set_status(StatusTone::Info, "Creating quick sample note...");
        Some(PlatformOp::CreateSampleNote)
    } else if verb_eq(verb, "browser.toggle") {
        if let Ok(idx) = args.trim().parse::<usize>() {
            if let Some(entry) = state.browser_entries.get(idx).cloned() {
                state.selected_browser = idx;
                if entry.is_dir {
                    state.current_dir = entry.full_path;
                    state.browser_scroll = 0;
                    state.selected_browser = 0;
                    state.set_status(StatusTone::Info, format!("Opened {}", state.current_dir));
                    Some(PlatformOp::RefreshBrowser)
                } else if state.toggle_queue_browser_entry(idx).is_some() {
                    Some(PlatformOp::HashQueuedIndex(state.queue.len().saturating_sub(1)))
                } else {
                    Some(PlatformOp::None)
                }
            } else {
                None
            }
        } else {
            None
        }
    } else if verb_eq(verb, "queue.remove") {
        if let Ok(idx) = args.trim().parse::<usize>() {
            if idx < state.queue.len() {
                state.remove_queue_index(idx);
                Some(PlatformOp::None)
            } else {
                None
            }
        } else {
            None
        }
    } else if verb_eq(verb, "queue.clear") {
        state.clear_queue();
        Some(PlatformOp::None)
    } else if verb_eq(verb, "peer.select") {
        let tok = args.trim();
        let target_idx = if let Ok(i) = tok.parse::<usize>() {
            (i < state.peers.len()).then_some(i)
        } else if !tok.is_empty() {
            state
                .peers
                .iter()
                .position(|p| p.alias.eq_ignore_ascii_case(tok))
        } else {
            None
        };
        target_idx.map(|i| {
            state.select_peer(i);
            PlatformOp::None
        })
    } else if verb_eq(verb, "peer.add") {
        state.add_new_peer_draft();
        if !args.trim().is_empty() {
            if let Some(a) = parse_kv_arg(args, "alias") {
                state.set_input_value(InputField::PeerAlias, a);
            }
            if let Some(h) = parse_kv_arg(args, "host") {
                state.set_input_value(InputField::PeerHost, h);
            }
            if let Some(p) = parse_kv_arg(args, "port") {
                state.set_input_value(InputField::PeerPort, p);
            }
            if let Some(pr) = parse_kv_arg(args, "proto").and_then(parse_proto_arg) {
                state.edit_peer_proto = pr;
            }
            if let Some(m) = parse_kv_arg(args, "model") {
                state.set_input_value(InputField::PeerModel, m);
            }
            state.focused_input = None;
            let op = if state.save_edited_peer() {
                PlatformOp::SavePeers
            } else {
                PlatformOp::None
            };
            Some(op)
        } else {
            Some(PlatformOp::None)
        }
    } else if verb_eq(verb, "peer.edit") {
        let mut touched = false;
        if let Some(a) = parse_kv_arg(args, "alias") {
            state.set_input_value(InputField::PeerAlias, a);
            touched = true;
        }
        if let Some(h) = parse_kv_arg(args, "host") {
            state.set_input_value(InputField::PeerHost, h);
            touched = true;
        }
        if let Some(p) = parse_kv_arg(args, "port") {
            state.set_input_value(InputField::PeerPort, p);
            touched = true;
        }
        if let Some(pr) = parse_kv_arg(args, "proto") {
            if let Some(proto) = parse_proto_arg(pr) {
                state.edit_peer_proto = proto;
                touched = true;
            } else {
                return (SemanticOutcome::Unsupported, PlatformOp::None);
            }
        }
        if let Some(t) = parse_kv_arg(args, "type") {
            state.edit_peer_type = DeviceType::parse(t);
            touched = true;
        }
        if let Some(m) = parse_kv_arg(args, "model") {
            state.set_input_value(InputField::PeerModel, m);
            touched = true;
        }
        if touched {
            state.focused_input = None;
            let op = if state.save_edited_peer() {
                PlatformOp::SavePeers
            } else {
                PlatformOp::None
            };
            Some(op)
        } else {
            None
        }
    } else if verb_eq(verb, "peer.delete") {
        let op = if state.delete_selected_peer() {
            PlatformOp::SavePeers
        } else {
            PlatformOp::None
        };
        Some(op)
    } else if verb_eq(verb, "peer.probe") {
        state.set_status(StatusTone::Info, "Probing active target peer (/info)...");
        Some(PlatformOp::ProbeActivePeer)
    } else if verb_eq(verb, "peer.register") {
        state.set_status(StatusTone::Info, "Registering presence with peer...");
        Some(PlatformOp::RegisterActivePeer)
    } else if verb_eq(verb, "peer.use") {
        let idx = state.selected_peer;
        state.select_peer(idx);
        state.tab = Tab::Send;
        Some(PlatformOp::None)
    } else if verb_eq(verb, "receive.endpoint") {
        let url = args.trim();
        if url.is_empty() {
            None
        } else {
            state.set_input_value(InputField::PullEndpoint, url);
            state.focused_input = None;
            state.set_status(StatusTone::Ok, "Updated Share Endpoint URL");
            Some(PlatformOp::None)
        }
    } else if verb_eq(verb, "receive.pin") || verb_eq(verb, "pull.pin") {
        let tok = args.trim();
        if tok.is_empty() {
            None
        } else if tok.eq_ignore_ascii_case("clear") || tok.eq_ignore_ascii_case("none") {
            state.pull_pin.clear();
            state.set_status(StatusTone::Ok, "Cleared Download PIN");
            Some(PlatformOp::None)
        } else {
            state.set_input_value(InputField::PullPin, tok);
            state.focused_input = None;
            state.set_status(StatusTone::Ok, "Updated Download PIN (hidden)");
            Some(PlatformOp::None)
        }
    } else if verb_eq(verb, "receive.fetch") {
        state.set_status(StatusTone::Info, "Fetching LocalSend v2 offer...");
        Some(PlatformOp::FetchRemoteOffer)
    } else if verb_eq(verb, "receive.demo") {
        state.stage_demo_remote_offer();
        Some(PlatformOp::None)
    } else if verb_eq(verb, "receive.pull") {
        let tok = args.trim();
        if tok.is_empty() || tok.eq_ignore_ascii_case("all") {
            if state.remote_offers.is_empty() {
                state.set_status(StatusTone::Info, "No offered files to pull");
                Some(PlatformOp::None)
            } else {
                state.set_status(StatusTone::Info, "Downloading all offered files...");
                Some(PlatformOp::PullAllOffers)
            }
        } else if let Ok(idx) = tok.parse::<usize>() {
            if idx < state.remote_offers.len() {
                let fname = state.remote_offers[idx].file_name.clone();
                state.set_status(StatusTone::Info, format!("Pulling offer {}...", fname));
                Some(PlatformOp::PullOfferIndex(idx))
            } else {
                None
            }
        } else {
            None
        }
    } else if verb_eq(verb, "inbox.verify") {
        state.set_status(StatusTone::Info, "Verifying inbox SHA-256 digests...");
        Some(PlatformOp::VerifyAllInbox)
    } else if verb_eq(verb, "inbox.refresh") {
        state.set_status(
            StatusTone::Info,
            format!("Inbox refreshed ({} files)", state.inbox_entries.len()),
        );
        Some(PlatformOp::RefreshInbox)
    } else if verb_eq(verb, "history.filter") {
        let f = match args.trim().to_ascii_lowercase().as_str() {
            "all" => Some(HistoryFilter::All),
            "sent" => Some(HistoryFilter::Sent),
            "received" | "recv" => Some(HistoryFilter::Received),
            "probes" | "probe" | "ping" => Some(HistoryFilter::Probes),
            _ => None,
        };
        f.map(|flt| {
            state.history_filter = flt;
            state.history_scroll = 0;
            state.selected_history = 0;
            state.clamp_scrolls();
            let count = state.filtered_history_indices().len();
            state.set_status(
                StatusTone::Info,
                format!("History filter: {} ({} records)", flt.label(), count),
            );
            PlatformOp::None
        })
    } else if verb_eq(verb, "history.export") {
        state.set_status(StatusTone::Ok, "Exporting transfer audit log...");
        Some(PlatformOp::ExportHistoryLog)
    } else if verb_eq(verb, "history.clear") {
        state.history.clear();
        state.selected_history = 0;
        state.history_scroll = 0;
        state.set_status(StatusTone::Info, "Cleared transfer audit history");
        Some(PlatformOp::SaveHistory)
    } else if verb_eq(verb, "cfg.set") {
        let mut touched = false;
        if let Some(a) = parse_kv_arg(args, "alias") {
            state.set_input_value(InputField::CfgAlias, a);
            touched = true;
        }
        if let Some(m) = parse_kv_arg(args, "model") {
            state.set_input_value(InputField::CfgModel, m);
            touched = true;
        }
        if let Some(p) = parse_kv_arg(args, "port") {
            if p.parse::<u16>().ok().is_some_and(|v| v > 0) {
                state.set_input_value(InputField::CfgPort, p);
                touched = true;
            } else {
                return (SemanticOutcome::Unsupported, PlatformOp::None);
            }
        }
        if let Some(pr) = parse_kv_arg(args, "proto") {
            if let Some(proto) = parse_proto_arg(pr) {
                state.cfg_proto = proto;
                touched = true;
            } else {
                return (SemanticOutcome::Unsupported, PlatformOp::None);
            }
        }
        if let Some(t) = parse_kv_arg(args, "type") {
            state.cfg_type = DeviceType::parse(t);
            touched = true;
        }
        if let Some(pin) = parse_kv_arg(args, "pin") {
            if pin.eq_ignore_ascii_case("clear") || pin.eq_ignore_ascii_case("none") {
                state.cfg_pin.clear();
            } else {
                state.set_input_value(InputField::CfgPin, pin);
            }
            touched = true;
        }
        if touched {
            state.focused_input = None;
            let op = if state.save_settings_from_inputs() {
                PlatformOp::SaveConfig
            } else {
                PlatformOp::None
            };
            Some(op)
        } else {
            None
        }
    } else if verb_eq(verb, "cfg.regen_fp") {
        let fallback_seed = (state.next_history_seq as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (state.identity.fingerprint.as_bytes().first().copied().unwrap_or(1) as u64);
        state.identity.regenerate_fingerprint(fallback_seed);
        state.set_status(StatusTone::Ok, "Generated new SHA-256 device fingerprint");
        Some(PlatformOp::RegenFingerprint)
    } else if verb_eq(verb, "cfg.copy_fp") {
        let short = short_hash(&state.identity.fingerprint);
        state.set_status(StatusTone::Ok, format!("Device fingerprint ready: {}", short));
        Some(PlatformOp::CopyFingerprint)
    } else if verb_eq(verb, "lan.check") {
        state.set_status(StatusTone::Info, "Querying LAN adapter via netsrv...");
        Some(PlatformOp::CheckLanAdapter)
    } else if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        let ok = match target.to_ascii_lowercase().as_str() {
            "browser" => apply_scroll_offset(
                &mut state.browser_scroll,
                state.browser_entries.len(),
                BROWSER_ROWS,
                dir,
            ),
            "queue" => apply_scroll_offset(
                &mut state.queue_scroll,
                state.queue.len(),
                QUEUE_ROWS,
                dir,
            ),
            "peers" => apply_scroll_offset(
                &mut state.peer_scroll,
                state.peers.len(),
                PEER_ROWS,
                dir,
            ),
            "inbox" => apply_scroll_offset(
                &mut state.inbox_scroll,
                state.inbox_entries.len(),
                INBOX_ROWS,
                dir,
            ),
            "history" => {
                let len = state.filtered_history_indices().len();
                apply_scroll_offset(&mut state.history_scroll, len, HISTORY_ROWS, dir)
            }
            _ => false,
        };
        if ok {
            Some(PlatformOp::None)
        } else {
            None
        }
    } else if verb_eq(verb, "help") {
        state.set_status(
            StatusTone::Info,
            format!(
                "Commands ({}): tab, send.*, browser.*, queue.*, peer.*, receive.*, inbox.*, history.*, cfg.*, lan.check, scroll, schema, status",
                COMMANDS.len()
            ),
        );
        Some(PlatformOp::None)
    } else if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: localdrop v{} | {} cmds | {} B JSON",
                env!("CARGO_PKG_VERSION"),
                COMMANDS.len(),
                js.len()
            ),
        );
        Some(PlatformOp::None)
    } else if verb_eq(verb, "status") {
        let (proto, host, port) = state.active_send_target();
        state.set_status(
            StatusTone::Info,
            format!(
                "{} | target {}://{}:{} | {} queued ({}) | {} peers | {} inbox | PIN {}",
                state.tab.label(),
                proto.as_str(),
                host,
                port,
                state.queue.len(),
                format_bytes(state.queue_total_bytes()),
                state.peers.len(),
                state.inbox_entries.len(),
                if state.send_pin.is_empty() && state.identity.default_pin.is_empty() {
                    "unset"
                } else {
                    "set"
                }
            ),
        );
        Some(PlatformOp::None)
    } else {
        None
    };

    match result {
        Some(op) => {
            if is_secret {
                state
                    .sem_log
                    .log_secret(now_ms(), LogActor::Agent, NID_APP_CTL, verb, "PIN");
            } else {
                state
                    .sem_log
                    .log_cmd(now_ms(), LogActor::Agent, 0, verb, "localdrop", args);
            }
            (SemanticOutcome::Ok, op)
        }
        None => (SemanticOutcome::Unsupported, PlatformOp::None),
    }
}

fn handle_input_action(
    state: &mut AppState,
    field: InputField,
    label: &str,
    secret: bool,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match action {
        SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
            state.focused_input = Some(field);
            state.set_status(StatusTone::Info, format!("Focused {}", label));
            (SemanticOutcome::Ok, PlatformOp::None)
        }
        SemanticAction::SetValue(val) => {
            state.set_input_value(field, val);
            if secret {
                state.set_status(StatusTone::Ok, format!("Updated {} (hidden)", label));
            } else {
                state.set_status(StatusTone::Ok, format!("Updated {}", label));
            }
            (SemanticOutcome::Ok, PlatformOp::None)
        }
        SemanticAction::Adjust(delta)
            if matches!(
                field,
                InputField::SendPort | InputField::PeerPort | InputField::CfgPort
            ) =>
        {
            let cur_str = match field {
                InputField::SendPort => state.send_port.as_str(),
                InputField::PeerPort => state.edit_peer_port.as_str(),
                InputField::CfgPort => state.cfg_port.as_str(),
                _ => "53317",
            };
            let cur = cur_str.trim().parse::<i32>().unwrap_or(53317);
            if let Some(next) = parse_adjust_delta(delta, cur, 1, 1, 65535) {
                let s = format!("{}", next);
                state.set_input_value(field, &s);
                state.set_status(StatusTone::Ok, format!("{} -> {}", label, next));
                (SemanticOutcome::Ok, PlatformOp::None)
            } else {
                (SemanticOutcome::Unsupported, PlatformOp::None)
            }
        }
        SemanticAction::Toggle
        | SemanticAction::Scroll(_)
        | SemanticAction::Adjust(_)
        | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, PlatformOp::None),
    }
}

/// Pure host-testable semantic action dispatcher returning both the `SemanticOutcome`
/// and any optional bare-metal `PlatformOp` for filesystem/network/clipboard work.
/// Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act_with_op(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    // ---- Root App Controller (`NID_APP_CTL = 1`, Command + SetValue fallback) ----
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_app_command(state, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        };
    }

    // ---- Persistent Sidebar Tabs ----
    if let Some(tab) = tab_from_id(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.focused_input = None;
                state.tab = tab;
                state.set_status(StatusTone::Info, format!("View: {}", tab.label()));
                let op = if tab == Tab::Receive {
                    PlatformOp::RefreshInbox
                } else {
                    PlatformOp::None
                };
                (SemanticOutcome::Ok, op)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        };
    }

    // ---- Persistent Sidebar Buttons ----
    match node_id {
        ids::SIDEBAR_PING => {
            return match action {
                SemanticAction::Invoke => {
                    state.focused_input = None;
                    state.set_status(StatusTone::Info, "Probing active target peer (/info)...");
                    (SemanticOutcome::Ok, PlatformOp::ProbeActivePeer)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            };
        }
        ids::SIDEBAR_COPY_FP => {
            return match action {
                SemanticAction::Invoke => {
                    state.focused_input = None;
                    let short = short_hash(&state.identity.fingerprint);
                    state.set_status(
                        StatusTone::Ok,
                        format!("Device fingerprint ready: {}", short),
                    );
                    (SemanticOutcome::Ok, PlatformOp::CopyFingerprint)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            };
        }
        ids::SIDEBAR_TARGET_PANEL
        | ids::SIDEBAR_IDENTITY_PANEL
        | ids::STATUS_BAR
        | ids::VIEW_HEADING => {
            return (SemanticOutcome::Unsupported, PlatformOp::None);
        }
        _ => {}
    }

    // ---- Active Tab Nodes ----
    match state.tab {
        Tab::Send => handle_send_act(state, node_id, action),
        Tab::Peers => handle_peers_act(state, node_id, action),
        Tab::Receive => handle_receive_act(state, node_id, action),
        Tab::History => handle_history_act(state, node_id, action),
        Tab::Settings => handle_settings_act(state, node_id, action),
    }
}

/// Host-testable semantic action entry point matching the standard FreeModOS signature.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_op(state, node_id, action).0
}

fn handle_send_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match node_id {
        ids::SEND_HASH_ALL => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                if state.queue.is_empty() {
                    state.set_status(
                        StatusTone::Warn,
                        "Transfer queue is empty — select files on left to add",
                    );
                    return (SemanticOutcome::Ok, PlatformOp::None);
                }
                for q in &mut state.queue {
                    if let Some(data) = &q.inline_data {
                        q.sha256 = sha256_hex(data);
                        q.size = data.len() as u64;
                        q.status = QueueItemStatus::Hashed;
                    }
                }
                state.set_status(
                    StatusTone::Ok,
                    format!(
                        "SHA-256 verified for {}/{} files ({})",
                        state.queue_hashed_count(),
                        state.queue.len(),
                        format_bytes(state.queue_total_bytes())
                    ),
                );
                (SemanticOutcome::Ok, PlatformOp::HashAllQueued)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::SEND_PUSH_NOW => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                if state.queue.is_empty() {
                    state.set_status(
                        StatusTone::Warn,
                        "Queue is empty — select files to send first",
                    );
                    return (SemanticOutcome::Ok, PlatformOp::None);
                }
                let (_, host, port) = state.active_send_target();
                state.set_status(
                    StatusTone::Info,
                    format!("Preparing LocalSend v2 upload to {}:{}...", host, port),
                );
                (SemanticOutcome::Ok, PlatformOp::SendQueueNow)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::BROWSER_UP => match action {
            SemanticAction::Invoke => {
                if state.current_dir == "/home" {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                state.focused_input = None;
                state.current_dir = parent_dir(&state.current_dir);
                state.browser_scroll = 0;
                state.selected_browser = 0;
                state.set_status(
                    StatusTone::Info,
                    format!("Browsing {}", state.current_dir),
                );
                (SemanticOutcome::Ok, PlatformOp::RefreshBrowser)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::BROWSER_REFRESH => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(
                    StatusTone::Info,
                    format!("Refreshed {}", state.current_dir),
                );
                (SemanticOutcome::Ok, PlatformOp::RefreshBrowser)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::BROWSER_NEW_SAMPLE => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Creating quick sample note...");
                (SemanticOutcome::Ok, PlatformOp::CreateSampleNote)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::BROWSER_PREV => match action {
            SemanticAction::Invoke => {
                if state.browser_scroll == 0 {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                state.browser_scroll = state.browser_scroll.saturating_sub(BROWSER_ROWS);
                state.set_status(StatusTone::Info, "Scrolled file browser up");
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::BROWSER_NEXT => match action {
            SemanticAction::Invoke => {
                if state.browser_scroll + BROWSER_ROWS >= state.browser_entries.len() {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                let max_s = state.browser_entries.len().saturating_sub(BROWSER_ROWS);
                state.browser_scroll = (state.browser_scroll + BROWSER_ROWS).min(max_s);
                state.set_status(StatusTone::Info, "Scrolled file browser down");
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_SAVE_MANIFEST => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(
                    StatusTone::Ok,
                    "Exporting LocalSend v2 manifest JSON...",
                );
                (SemanticOutcome::Ok, PlatformOp::ExportManifestJson)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_CLEAR => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.clear_queue();
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_PREV => match action {
            SemanticAction::Invoke => {
                if state.queue_scroll == 0 {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                state.queue_scroll = state.queue_scroll.saturating_sub(1);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_NEXT => match action {
            SemanticAction::Invoke => {
                if state.queue_scroll + QUEUE_ROWS >= state.queue.len() {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                let max_s = state.queue.len().saturating_sub(QUEUE_ROWS);
                state.queue_scroll = (state.queue_scroll + 1).min(max_s);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::COPY_MANIFEST_JSON => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(
                    StatusTone::Ok,
                    format!(
                        "Prepared LocalSend v2 manifest JSON ({} files)",
                        state.queue.len()
                    ),
                );
                (SemanticOutcome::Ok, PlatformOp::CopyManifestJson)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::SEND_PROTO_HTTPS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.focused_input = None;
                state.send_proto = state.send_proto.toggle();
                state.set_status(
                    StatusTone::Info,
                    format!(
                        "Send transport switched to {}",
                        state.send_proto.label()
                    ),
                );
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::SEND_ANNOUNCE => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Announcing device via POST /register...");
                (SemanticOutcome::Ok, PlatformOp::RegisterActivePeer)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INPUT_SEND_HOST => {
            handle_input_action(state, InputField::SendHost, "Peer Host / IP", false, action)
        }
        ids::INPUT_SEND_PORT => {
            handle_input_action(state, InputField::SendPort, "Peer Port", false, action)
        }
        ids::INPUT_SEND_PIN => {
            handle_input_action(state, InputField::SendPin, "Send PIN", true, action)
        }
        ids::BROWSER_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.browser_scroll,
                    state.browser_entries.len(),
                    BROWSER_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.queue_scroll,
                    state.queue.len(),
                    QUEUE_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::READOUT_1 | ids::READOUT_2 | ids::READOUT_3 => {
            (SemanticOutcome::Unsupported, PlatformOp::None)
        }
        id if (ids::QUICK_PEER_BASE..ids::QUICK_PEER_BASE + 4).contains(&id) => {
            let idx = (id - ids::QUICK_PEER_BASE) as usize;
            if idx >= state.peers.len() {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.focused_input = None;
                    state.select_peer(idx);
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        id if (ids::QUEUE_REMOVE_BASE..ids::QUEUE_REMOVE_BASE + QUEUE_ROWS as u32).contains(&id) => {
            let slot = (id - ids::QUEUE_REMOVE_BASE) as usize;
            let idx = state.queue_scroll + slot;
            if idx >= state.queue.len() {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.focused_input = None;
                    state.remove_queue_index(idx);
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        id if (ids::BROWSER_ROW_BASE..ids::BROWSER_ROW_BASE + BROWSER_ROWS as u32).contains(&id) => {
            let slot = (id - ids::BROWSER_ROW_BASE) as usize;
            let idx = state.browser_scroll + slot;
            let Some(entry) = state.browser_entries.get(idx).cloned() else {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.focused_input = None;
                    state.selected_browser = idx;
                    if entry.is_dir {
                        state.current_dir = entry.full_path;
                        state.browser_scroll = 0;
                        state.selected_browser = 0;
                        state.set_status(
                            StatusTone::Info,
                            format!("Opened {}", state.current_dir),
                        );
                        (SemanticOutcome::Ok, PlatformOp::RefreshBrowser)
                    } else if state.toggle_queue_browser_entry(idx).is_some() {
                        let q_idx = state.queue.len().saturating_sub(1);
                        (SemanticOutcome::Ok, PlatformOp::HashQueuedIndex(q_idx))
                    } else {
                        (SemanticOutcome::Ok, PlatformOp::None)
                    }
                }
                SemanticAction::Select => {
                    state.selected_browser = idx;
                    state.set_status(
                        StatusTone::Info,
                        format!(
                            "Selected {} ({})",
                            entry.name,
                            if entry.is_dir {
                                String::from("DIR")
                            } else {
                                format_bytes(entry.size)
                            }
                        ),
                    );
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        id if (ids::QUEUE_ROW_BASE..ids::QUEUE_ROW_BASE + QUEUE_ROWS as u32).contains(&id) => {
            let slot = (id - ids::QUEUE_ROW_BASE) as usize;
            let idx = state.queue_scroll + slot;
            let Some(item) = state.queue.get(idx).cloned() else {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_status(
                        StatusTone::Info,
                        format!(
                            "Queued {}: {} [{}] sha256={}",
                            item.name,
                            format_bytes(item.size),
                            item.status.label(),
                            if item.sha256.is_empty() {
                                String::from("pending")
                            } else {
                                short_hash(&item.sha256)
                            }
                        ),
                    );
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PlatformOp::None),
    }
}

fn handle_peers_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match node_id {
        ids::PEERS_PROBE_SELECTED | ids::PEER_PING => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Probing selected LAN peer (/info)...");
                (SemanticOutcome::Ok, PlatformOp::ProbeActivePeer)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEERS_ADD_NEW => match action {
            SemanticAction::Invoke => {
                state.add_new_peer_draft();
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEERS_PREV => match action {
            SemanticAction::Invoke => {
                if state.peer_scroll == 0 {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                state.peer_scroll = state.peer_scroll.saturating_sub(1);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEERS_NEXT => match action {
            SemanticAction::Invoke => {
                if state.peer_scroll + PEER_ROWS >= state.peers.len() {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                let max_s = state.peers.len().saturating_sub(PEER_ROWS);
                state.peer_scroll = (state.peer_scroll + 1).min(max_s);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_PROTO_HTTPS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.edit_peer_proto = state.edit_peer_proto.toggle();
                state.set_status(
                    StatusTone::Info,
                    format!("Peer protocol set to {}", state.edit_peer_proto.label()),
                );
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_TYPE_CYCLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.edit_peer_type = state.edit_peer_type.next();
                state.set_status(
                    StatusTone::Info,
                    format!("Peer device type: {}", state.edit_peer_type.as_str()),
                );
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_SAVE => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                let op = if state.save_edited_peer() {
                    PlatformOp::SavePeers
                } else {
                    PlatformOp::None
                };
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_REGISTER => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Registering presence with peer...");
                (SemanticOutcome::Ok, PlatformOp::RegisterActivePeer)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_USE_IN_SEND => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                let idx = state.selected_peer;
                state.select_peer(idx);
                state.tab = Tab::Send;
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::PEER_DELETE => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                let op = if state.delete_selected_peer() {
                    PlatformOp::SavePeers
                } else {
                    PlatformOp::None
                };
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INPUT_PEER_ALIAS => {
            handle_input_action(state, InputField::PeerAlias, "Peer Alias", false, action)
        }
        ids::INPUT_PEER_HOST => {
            handle_input_action(state, InputField::PeerHost, "Peer Host / IPv4", false, action)
        }
        ids::INPUT_PEER_PORT => {
            handle_input_action(state, InputField::PeerPort, "Peer Port", false, action)
        }
        ids::INPUT_PEER_MODEL => handle_input_action(
            state,
            InputField::PeerModel,
            "Peer Model / Description",
            false,
            action,
        ),
        ids::PEERS_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.peer_scroll,
                    state.peers.len(),
                    PEER_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::READOUT_1 => (SemanticOutcome::Unsupported, PlatformOp::None),
        id if (ids::PEER_ROW_BASE..ids::PEER_ROW_BASE + PEER_ROWS as u32).contains(&id) => {
            let slot = (id - ids::PEER_ROW_BASE) as usize;
            let idx = state.peer_scroll + slot;
            if idx >= state.peers.len() {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.focused_input = None;
                    state.select_peer(idx);
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PlatformOp::None),
    }
}

fn handle_receive_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match node_id {
        ids::RECEIVE_FETCH_OFFER => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Fetching LocalSend v2 offer...");
                (SemanticOutcome::Ok, PlatformOp::FetchRemoteOffer)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::RECEIVE_DOWNLOAD_ALL => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                if state.remote_offers.is_empty() {
                    state.set_status(
                        StatusTone::Info,
                        "No offered files yet — click Fetch Offer or Stage Demo Offer",
                    );
                    return (SemanticOutcome::Ok, PlatformOp::None);
                }
                state.set_status(StatusTone::Info, "Downloading all offered files...");
                (SemanticOutcome::Ok, PlatformOp::PullAllOffers)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::RECEIVE_STAGE_DEMO => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.stage_demo_remote_offer();
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INBOX_VERIFY_ALL => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Verifying inbox SHA-256 digests...");
                (SemanticOutcome::Ok, PlatformOp::VerifyAllInbox)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INBOX_REFRESH => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(
                    StatusTone::Info,
                    format!("Inbox refreshed ({} files)", state.inbox_entries.len()),
                );
                (SemanticOutcome::Ok, PlatformOp::RefreshInbox)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INPUT_PULL_ENDPOINT => handle_input_action(
            state,
            InputField::PullEndpoint,
            "Share Endpoint URL",
            false,
            action,
        ),
        ids::INPUT_PULL_PIN => {
            handle_input_action(state, InputField::PullPin, "Download PIN", true, action)
        }
        ids::OFFERS_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(&mut 0usize, state.remote_offers.len(), OFFER_ROWS, arg) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INBOX_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.inbox_scroll,
                    state.inbox_entries.len(),
                    INBOX_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::READOUT_1 | ids::READOUT_2 => (SemanticOutcome::Unsupported, PlatformOp::None),
        id if (ids::OFFER_PULL_BASE..ids::OFFER_PULL_BASE + OFFER_ROWS as u32).contains(&id) => {
            let idx = (id - ids::OFFER_PULL_BASE) as usize;
            if idx >= state.remote_offers.len() {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.focused_input = None;
                    let fname = state.remote_offers[idx].file_name.clone();
                    state.set_status(StatusTone::Info, format!("Pulling offer {}...", fname));
                    (SemanticOutcome::Ok, PlatformOp::PullOfferIndex(idx))
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        id if (ids::OFFER_ROW_BASE..ids::OFFER_ROW_BASE + OFFER_ROWS as u32).contains(&id) => {
            let idx = (id - ids::OFFER_ROW_BASE) as usize;
            let Some(offer) = state.remote_offers.get(idx).cloned() else {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            };
            match action {
                SemanticAction::Invoke => {
                    state.focused_input = None;
                    state.set_status(
                        StatusTone::Info,
                        format!("Pulling offer {}...", offer.file_name),
                    );
                    (SemanticOutcome::Ok, PlatformOp::PullOfferIndex(idx))
                }
                SemanticAction::Select => {
                    state.set_status(
                        StatusTone::Info,
                        format!(
                            "Offer: {} ({}) sha256={}",
                            offer.file_name,
                            format_bytes(offer.size),
                            short_hash(&offer.sha256)
                        ),
                    );
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        id if (ids::INBOX_ROW_BASE..ids::INBOX_ROW_BASE + INBOX_ROWS as u32).contains(&id) => {
            let slot = (id - ids::INBOX_ROW_BASE) as usize;
            let idx = state.inbox_scroll + slot;
            let Some(entry) = state.inbox_entries.get(idx).cloned() else {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_status(
                        StatusTone::Info,
                        format!("Inbox file: {} ({})", entry.full_path, format_bytes(entry.size)),
                    );
                    (SemanticOutcome::Ok, PlatformOp::CopyInboxPath(idx))
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PlatformOp::None),
    }
}

fn handle_history_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match node_id {
        ids::HISTORY_EXPORT => match action {
            SemanticAction::Invoke => {
                state.set_status(StatusTone::Ok, "Exporting transfer audit log...");
                (SemanticOutcome::Ok, PlatformOp::ExportHistoryLog)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::HISTORY_CLEAR => match action {
            SemanticAction::Invoke => {
                state.history.clear();
                state.selected_history = 0;
                state.history_scroll = 0;
                state.set_status(StatusTone::Info, "Cleared transfer audit history");
                (SemanticOutcome::Ok, PlatformOp::SaveHistory)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::HISTORY_FILTER_ALL
        | ids::HISTORY_FILTER_SENT
        | ids::HISTORY_FILTER_RECEIVED
        | ids::HISTORY_FILTER_PROBES => {
            let f = match node_id {
                ids::HISTORY_FILTER_SENT => HistoryFilter::Sent,
                ids::HISTORY_FILTER_RECEIVED => HistoryFilter::Received,
                ids::HISTORY_FILTER_PROBES => HistoryFilter::Probes,
                _ => HistoryFilter::All,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.history_filter = f;
                    state.history_scroll = 0;
                    state.selected_history = 0;
                    state.clamp_scrolls();
                    let count = state.filtered_history_indices().len();
                    state.set_status(
                        StatusTone::Info,
                        format!("History filter: {} ({} records)", f.label(), count),
                    );
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        ids::HISTORY_PREV => match action {
            SemanticAction::Invoke => {
                if state.history_scroll == 0 {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                state.history_scroll = state.history_scroll.saturating_sub(HISTORY_ROWS);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::HISTORY_NEXT => match action {
            SemanticAction::Invoke => {
                let len = state.filtered_history_indices().len();
                if state.history_scroll + HISTORY_ROWS >= len {
                    return (SemanticOutcome::Unsupported, PlatformOp::None);
                }
                let max_s = len.saturating_sub(HISTORY_ROWS);
                state.history_scroll = (state.history_scroll + HISTORY_ROWS).min(max_s);
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::HISTORY_COPY_SHA => match action {
            SemanticAction::Invoke => {
                let filtered = state.filtered_history_indices();
                if let Some(&hidx) = filtered.get(state.selected_history) {
                    if let Some(rec) = state.history.get(hidx) {
                        if !rec.sha256.is_empty() {
                            state.set_status(
                                StatusTone::Ok,
                                format!("SHA-256: {}", short_hash(&rec.sha256)),
                            );
                            return (SemanticOutcome::Ok, PlatformOp::CopyHistorySha);
                        }
                    }
                }
                (SemanticOutcome::Unsupported, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::HISTORY_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                let len = state.filtered_history_indices().len();
                if apply_scroll_offset(&mut state.history_scroll, len, HISTORY_ROWS, arg) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::READOUT_1 | ids::READOUT_2 | ids::READOUT_3 | ids::READOUT_4 => {
            (SemanticOutcome::Unsupported, PlatformOp::None)
        }
        id if (ids::HISTORY_ROW_BASE..ids::HISTORY_ROW_BASE + HISTORY_ROWS as u32).contains(&id) => {
            let slot = (id - ids::HISTORY_ROW_BASE) as usize;
            let fidx = state.history_scroll + slot;
            let filtered = state.filtered_history_indices();
            let Some(&hidx) = filtered.get(fidx) else {
                return (SemanticOutcome::NotFound, PlatformOp::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.selected_history = fidx;
                    if let Some(rec) = state.history.get(hidx) {
                        state.set_status(
                            StatusTone::Info,
                            format!(
                                "Record #{}: {} ({}) [{}]",
                                rec.seq, rec.file_name, rec.peer_alias, rec.status_label
                            ),
                        );
                    }
                    (SemanticOutcome::Ok, PlatformOp::None)
                }
                _ => (SemanticOutcome::Unsupported, PlatformOp::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PlatformOp::None),
    }
}

fn handle_settings_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
    match node_id {
        ids::CFG_SAVE => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                let op = if state.save_settings_from_inputs() {
                    PlatformOp::SaveConfig
                } else {
                    PlatformOp::None
                };
                (SemanticOutcome::Ok, op)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::CFG_CHECK_LAN => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(StatusTone::Info, "Querying LAN adapter via netsrv...");
                (SemanticOutcome::Ok, PlatformOp::CheckLanAdapter)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::CFG_PROTO_HTTPS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cfg_proto = state.cfg_proto.toggle();
                state.set_status(
                    StatusTone::Info,
                    format!("Default protocol set to {}", state.cfg_proto.label()),
                );
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::CFG_TYPE_CYCLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cfg_type = state.cfg_type.next();
                state.set_status(
                    StatusTone::Info,
                    format!("Device type: {}", state.cfg_type.as_str()),
                );
                (SemanticOutcome::Ok, PlatformOp::None)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::CFG_REGEN_FP => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                let fallback_seed = (state.next_history_seq as u64)
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    ^ (state.identity.fingerprint.as_bytes().first().copied().unwrap_or(1) as u64);
                state.identity.regenerate_fingerprint(fallback_seed);
                state.set_status(
                    StatusTone::Ok,
                    "Generated new SHA-256 device fingerprint",
                );
                (SemanticOutcome::Ok, PlatformOp::RegenFingerprint)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::CFG_COPY_FP => match action {
            SemanticAction::Invoke => {
                state.focused_input = None;
                state.set_status(
                    StatusTone::Ok,
                    format!(
                        "Device fingerprint ready: {}",
                        short_hash(&state.identity.fingerprint)
                    ),
                );
                (SemanticOutcome::Ok, PlatformOp::CopyFingerprint)
            }
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::INPUT_CFG_ALIAS => {
            handle_input_action(state, InputField::CfgAlias, "Device Alias", false, action)
        }
        ids::INPUT_CFG_MODEL => {
            handle_input_action(state, InputField::CfgModel, "Device Model", false, action)
        }
        ids::INPUT_CFG_PORT => {
            handle_input_action(state, InputField::CfgPort, "Default Port", false, action)
        }
        ids::INPUT_CFG_PIN => {
            handle_input_action(state, InputField::CfgPin, "Default PIN", true, action)
        }
        ids::BROWSER_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.browser_scroll,
                    state.browser_entries.len(),
                    BROWSER_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::QUEUE_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                if apply_scroll_offset(
                    &mut state.queue_scroll,
                    state.queue.len(),
                    QUEUE_ROWS,
                    arg,
                ) {
                    (SemanticOutcome::Ok, PlatformOp::None)
                } else {
                    (SemanticOutcome::Unsupported, PlatformOp::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PlatformOp::None),
            _ => (SemanticOutcome::Unsupported, PlatformOp::None),
        },
        ids::READOUT_1 | ids::READOUT_2 | ids::READOUT_3 => {
            (SemanticOutcome::Unsupported, PlatformOp::None)
        }
        _ => (SemanticOutcome::NotFound, PlatformOp::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{InboxEntry, WIN_H, WIN_W};
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED,
        ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED,
    };

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut seen: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !seen.contains(&n.label.as_str()),
                    "duplicate interactive semantic label '{}' (node {})",
                    n.label,
                    n.id
                );
                seen.push(&n.label);
            }
        }
    }

    #[test]
    fn semantic_tree_valid_and_unique_across_all_five_tabs() {
        let mut st = AppState::new();
        // Default Send tab
        let t_send = build_semantic_tree(&st);
        t_send.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_send);
        assert!(t_send.find(ids::STATUS_BAR).unwrap().value.contains("Studio-MacBook"));

        // Peers tab
        st.tab = Tab::Peers;
        let t_peers = build_semantic_tree(&st);
        t_peers.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_peers);

        // Receive tab (empty, then with staged demo offer + inbox entry)
        st.tab = Tab::Receive;
        let t_recv_empty = build_semantic_tree(&st);
        t_recv_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_recv_empty);

        st.stage_demo_remote_offer();
        st.inbox_entries.push(InboxEntry {
            name: String::from("release-notes.md"),
            full_path: String::from("/home/.appdata/localdrop/inbox/release-notes.md"),
            size: 217,
            sha256: sha256_hex(b"demo"),
            verified: true,
        });
        let t_recv_full = build_semantic_tree(&st);
        t_recv_full.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_recv_full);

        // History tab
        st.tab = Tab::History;
        let t_hist = build_semantic_tree(&st);
        t_hist.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_hist);
        assert_eq!(t_hist.find(ids::READOUT_1).unwrap().value, "4");

        // Settings tab
        st.tab = Tab::Settings;
        st.lan_info.probed = true;
        st.lan_info.online = true;
        st.lan_info.ip = String::from("10.0.2.15");
        let t_cfg = build_semantic_tree(&st);
        t_cfg.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_cfg);
        assert!(t_cfg.find(ids::READOUT_2).unwrap().value.contains("10.0.2.15"));
    }

    #[test]
    fn semantic_pin_fields_always_redacted_and_never_leak() {
        let mut st = AppState::new();

        // Send PIN
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_SEND_PIN, SemanticAction::SetValue("4299")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_pin, "4299");
        assert!(!st.status_text.contains("4299"));
        let t = build_semantic_tree(&st);
        t.assert_valid(WIN_W as i32, WIN_H as i32);
        let pin_node = t.find(ids::INPUT_SEND_PIN).unwrap();
        assert_eq!(pin_node.role, Role::Password);
        assert_ne!(pin_node.states & ST_SECRET, 0);
        assert!(pin_node.value.is_empty());

        // Receive Pull PIN
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_RECEIVE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_PULL_PIN, SemanticAction::SetValue("7711")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pull_pin, "7711");
        assert!(!st.status_text.contains("7711"));
        let t2 = build_semantic_tree(&st);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        let pin2 = t2.find(ids::INPUT_PULL_PIN).unwrap();
        assert_eq!(pin2.role, Role::Password);
        assert_ne!(pin2.states & ST_SECRET, 0);
        assert!(pin2.value.is_empty());

        // Settings Default PIN
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_SETTINGS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_CFG_PIN, SemanticAction::SetValue("8822")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cfg_pin, "8822");
        assert!(!st.status_text.contains("8822"));
        let t3 = build_semantic_tree(&st);
        t3.assert_valid(WIN_W as i32, WIN_H as i32);
        let pin3 = t3.find(ids::INPUT_CFG_PIN).unwrap();
        assert_eq!(pin3.role, Role::Password);
        assert_ne!(pin3.states & ST_SECRET, 0);
        assert!(pin3.value.is_empty());
    }

    #[test]
    fn semantic_actions_invoke_select_toggle_setvalue_focus_and_errors() {
        let mut st = AppState::new();
        let fp0 = build_semantic_tree(&st).fingerprint();

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab input ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_PEER_ALIAS, SemanticAction::Focus),
            SemanticOutcome::NotFound
        );
        // Unsupported action on a valid button returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, ids::SEND_HASH_ALL, SemanticAction::SetValue("nope")),
            SemanticOutcome::Unsupported
        );

        // Toggle HTTPS checkbox on Send tab
        assert_eq!(st.send_proto, Protocol::Https);
        assert_eq!(
            handle_semantic_act(&mut st, ids::SEND_PROTO_HTTPS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_proto, Protocol::Http);
        let t_http = build_semantic_tree(&st);
        assert_eq!(t_http.find(ids::SEND_PROTO_HTTPS).unwrap().states & ST_CHECKED, 0);
        assert_ne!(t_http.fingerprint(), fp0);

        // Focus + SetValue on SendHost and digits-only SendPort
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_SEND_HOST, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_ne!(
            build_semantic_tree(&st).find(ids::INPUT_SEND_HOST).unwrap().states & ST_FOCUSED,
            0
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ids::INPUT_SEND_HOST,
                SemanticAction::SetValue("10.0.2.2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_host, "10.0.2.2");
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ids::INPUT_SEND_PORT,
                SemanticAction::SetValue("54abc321")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_port, "54321");

        // Select a quick peer chip
        assert_eq!(
            handle_semantic_act(&mut st, ids::QUICK_PEER_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_peer, 1);
        assert_ne!(
            build_semantic_tree(&st)
                .find(ids::QUICK_PEER_BASE + 1)
                .unwrap()
                .states
                & ST_SELECTED,
            0
        );

        // Invoke Hash All + toggle browser row + Clear Queue
        assert_eq!(
            handle_semantic_act(&mut st, ids::SEND_HASH_ALL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::BROWSER_ROW_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.queue.len(), 2);
        assert_eq!(
            handle_semantic_act(&mut st, ids::QUEUE_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.queue.is_empty());

        // Switch to Peers tab, add & save peer
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_PEERS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Peers);
        assert_eq!(
            handle_semantic_act(&mut st, ids::PEERS_ADD_NEW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ids::INPUT_PEER_ALIAS,
                SemanticAction::SetValue("QA-Node")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::PEER_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_peer().unwrap().alias, "QA-Node");

        // Switch to Receive tab and stage demo offer
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_RECEIVE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::RECEIVE_STAGE_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.remote_offers.len(), 2);

        // Switch to History tab and filter by Sent
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_HISTORY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::HISTORY_FILTER_SENT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.history_filter, HistoryFilter::Sent);
        assert_eq!(
            handle_semantic_act(&mut st, ids::HISTORY_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );

        // Switch to Settings tab, update alias, toggle HTTPS, save
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_SETTINGS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ids::INPUT_CFG_ALIAS,
                SemanticAction::SetValue("FreeModOS-QA")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::CFG_PROTO_HTTPS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::CFG_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.identity.alias, "FreeModOS-QA");
        assert_eq!(st.identity.protocol, Protocol::Https);
    }

    #[test]
    fn semantic_platform_ops_and_pagination_behavior() {
        let mut st = AppState::new();

        // Sidebar Ping & Copy Fingerprint return proper platform ops
        let (out, op) = handle_semantic_act_with_op(&mut st, ids::SIDEBAR_PING, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, PlatformOp::ProbeActivePeer);

        let (out, op) = handle_semantic_act_with_op(&mut st, ids::SIDEBAR_COPY_FP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, PlatformOp::CopyFingerprint);

        // Browser Up disabled at /home
        assert_eq!(
            handle_semantic_act(&mut st, ids::BROWSER_UP, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        // Browser Up works when inside a subdirectory
        st.current_dir = String::from("/home/.appdata/localdrop/samples");
        let (out, op) = handle_semantic_act_with_op(&mut st, ids::BROWSER_UP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, PlatformOp::RefreshBrowser);
        assert_eq!(st.current_dir, "/home/.appdata/localdrop");

        // Peers pagination when > 6 peers exist
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_PEERS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        for _ in 0..4 {
            assert_eq!(
                handle_semantic_act(&mut st, ids::PEERS_ADD_NEW, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(st.peers.len(), 8);
        assert!(st.peer_scroll > 0);
        build_semantic_tree(&st).assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(
            handle_semantic_act(&mut st, ids::PEERS_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::PEERS_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Settings Regenerate Fingerprint mutates fingerprint & returns RegenFingerprint op
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_SETTINGS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let old_fp = st.identity.fingerprint.clone();
        let (out, op) = handle_semantic_act_with_op(&mut st, ids::CFG_REGEN_FP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, PlatformOp::RegenFingerprint);
        assert_ne!(st.identity.fingerprint, old_fp);

        // Receive tab pull offer returns PullOfferIndex
        assert_eq!(
            handle_semantic_act(&mut st, ids::TAB_RECEIVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::RECEIVE_STAGE_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let (out, op) =
            handle_semantic_act_with_op(&mut st, ids::OFFER_PULL_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, PlatformOp::PullOfferIndex(0));
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_and_strict_pin_redaction() {
        let mut st = AppState::new();

        // Check NID_APP_CTL, ScrollArea parents, and Adjust cap on port field
        let t0 = build_semantic_tree(&st);
        t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let ctl = t0.find(NID_APP_CTL).expect("NID_APP_CTL present");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        assert_eq!(t0.find(ids::BROWSER_SCROLL).unwrap().role, Role::ScrollArea);
        assert_ne!(t0.find(ids::BROWSER_SCROLL).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            t0.find(ids::BROWSER_ROW_BASE).unwrap().parent_id,
            ids::BROWSER_SCROLL
        );
        assert_eq!(
            t0.find(ids::QUEUE_ROW_BASE).unwrap().parent_id,
            ids::QUEUE_SCROLL
        );
        assert_ne!(t0.find(ids::INPUT_SEND_PORT).unwrap().states & CAP_ADJUST, 0);

        // Adjust action on SendPort
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_SEND_PORT, SemanticAction::Adjust("+10")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_port, "53327");
        assert_eq!(
            handle_semantic_act(&mut st, ids::INPUT_SEND_PORT, SemanticAction::Adjust("-10")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_port, "53317");

        // Scroll actions across tabs
        assert_eq!(
            handle_semantic_act(&mut st, ids::BROWSER_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ids::QUEUE_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("send.target host=10.0.2.9 port=53318 proto=http")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.send_host, "10.0.2.9");
        assert_eq!(st.send_port, "53318");
        assert_eq!(st.send_proto, Protocol::Http);

        // Complete command coverage on NID_APP_CTL
        for (cmd, expected_op) in [
            ("send.hash", PlatformOp::HashAllQueued),
            ("send.push", PlatformOp::SendQueueNow),
            ("send.announce", PlatformOp::RegisterActivePeer),
            ("send.manifest save", PlatformOp::ExportManifestJson),
            ("send.manifest copy", PlatformOp::CopyManifestJson),
            ("browser.refresh", PlatformOp::RefreshBrowser),
            ("browser.sample", PlatformOp::CreateSampleNote),
            ("browser.up", PlatformOp::None),
            ("queue.remove 0", PlatformOp::None),
            ("queue.clear", PlatformOp::None),
            ("tab peers", PlatformOp::None),
            ("peer.select 1", PlatformOp::None),
            ("peer.add alias=LabNode host=10.0.2.20 port=53317 proto=http", PlatformOp::SavePeers),
            ("peer.edit model=FreeModOS-Test", PlatformOp::SavePeers),
            ("peer.probe", PlatformOp::ProbeActivePeer),
            ("peer.register", PlatformOp::RegisterActivePeer),
            ("peer.use", PlatformOp::None),
            ("peer.delete", PlatformOp::SavePeers),
            ("tab receive", PlatformOp::RefreshInbox),
            ("receive.endpoint http://10.0.2.2:53317", PlatformOp::None),
            ("receive.fetch", PlatformOp::FetchRemoteOffer),
            ("receive.demo", PlatformOp::None),
            ("receive.pull 0", PlatformOp::PullOfferIndex(0)),
            ("receive.pull all", PlatformOp::PullAllOffers),
            ("inbox.verify", PlatformOp::VerifyAllInbox),
            ("inbox.refresh", PlatformOp::RefreshInbox),
            ("tab history", PlatformOp::None),
            ("history.filter sent", PlatformOp::None),
            ("history.export", PlatformOp::ExportHistoryLog),
            ("history.clear", PlatformOp::SaveHistory),
            ("tab settings", PlatformOp::None),
            ("cfg.set alias=NodeAlpha port=53320 proto=https type=desktop", PlatformOp::SaveConfig),
            ("cfg.regen_fp", PlatformOp::RegenFingerprint),
            ("cfg.copy_fp", PlatformOp::CopyFingerprint),
            ("lan.check", PlatformOp::CheckLanAdapter),
            ("scroll browser top", PlatformOp::None),
            ("scroll peers top", PlatformOp::None),
            ("scroll inbox top", PlatformOp::None),
            ("scroll history top", PlatformOp::None),
            ("help", PlatformOp::None),
            ("schema", PlatformOp::None),
            ("status", PlatformOp::None),
        ] {
            let (out, op) = handle_semantic_act_with_op(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command {:?} failed", cmd);
            assert_eq!(op, expected_op, "command {:?} returned unexpected op", cmd);
        }

        // Strict PIN redaction across NID_APP_CTL commands AND dispatch_action_logged!
        let mut dispatch_log = SemanticLogger::new("localdrop");
        for (secret_cmd, secret_pin) in [
            ("send.pin 9482", "9482"),
            ("receive.pin 7319", "7319"),
            ("cfg.set alias=SecureNode pin=5566", "5566"),
        ] {
            let snap = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, secret_cmd);
            let out = dispatch_action_logged(
                NID_APP_CTL,
                55,
                Some(SemanticAction::Command(secret_cmd)),
                &mut dispatch_log,
                1000,
                Some(&snap),
                |nid, act| handle_semantic_act(&mut st, nid, act),
            );
            assert_eq!(out, SemanticOutcome::Ok);
            assert!(
                !st.status_text.contains(secret_pin),
                "status_text leaked PIN {}",
                secret_pin
            );
            let last_disp = dispatch_log.last().expect("dispatch entry");
            assert!(last_disp.sensitive, "PIN command must be flagged sensitive");
            assert_eq!(last_disp.detail, "[REDACTED]");
            for e in st.sem_log.entries() {
                assert!(
                    !e.detail.contains(secret_pin) && !e.target.contains(secret_pin),
                    "state.sem_log leaked PIN {}: {:?}",
                    secret_pin,
                    e
                );
            }
            for e in dispatch_log.entries() {
                assert!(
                    !e.detail.contains(secret_pin) && !e.target.contains(secret_pin),
                    "dispatch_log leaked PIN {}: {:?}",
                    secret_pin,
                    e
                );
            }
        }
        assert_eq!(st.send_pin, "9482");
        assert_eq!(st.pull_pin, "7319");
        assert_eq!(st.identity.default_pin, "5566");

        // Verify tree NEVER publishes any PIN value
        for tab in Tab::ALL {
            st.tab = tab;
            let t = build_semantic_tree(&st);
            t.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            for n in t.nodes() {
                for pin in ["9482", "7319", "5566"] {
                    assert!(
                        !n.value.contains(pin) && !n.label.contains(pin),
                        "semantic tree leaked PIN {} in node {:?}",
                        pin,
                        n
                    );
                }
            }
        }

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_verb",
            "tab bogus",
            "send.target port=0",
            "send.target proto=ftp",
            "send.pin",
            "receive.pin",
            "browser.toggle 999",
            "queue.remove 999",
            "peer.select nonexistent",
            "history.filter bogus",
            "scroll bogus up",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = AppState::new();
        assert!(
            st.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "AppState::new() must log app.start"
        );

        let cmd = "send.target host=192.168.1.99 port=53317";
        let snap = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, cmd);
        let mut dispatch_log = SemanticLogger::new("localdrop");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue(cmd)),
            &mut dispatch_log,
            500,
            Some(&snap),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(dispatch_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(dispatch_log.last().unwrap().verb, "command");
        assert_eq!(dispatch_log.last().unwrap().target, "LocalDrop Control");

        merge_semantic_log(&mut st.sem_log, &dispatch_log);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = AppState::new();
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"localdrop\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&AppState::new())"
        );
    }
}
