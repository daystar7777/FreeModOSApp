//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for LocalDrop.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Every interactive control and key diagnostic readout is exposed via stable IDs
//! with exact layout rectangles matching `ui.rs`, strict password/PIN redaction,
//! and zero-coordinate semantic action handling.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::engine::{
    format_bytes, parent_dir, sha256_hex, short_hash, AppState, HistoryFilter, InputField, Layout,
    Protocol, QueueItemStatus, StatusTone, Tab, BROWSER_ROWS, HISTORY_ROWS, INBOX_ROWS, OFFER_ROWS,
    PEER_ROWS, QUEUE_ROWS,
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

/// Build the complete, deterministic OS-native Semantic UI tree for the active window state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // Visible browser entries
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
        tree.list_item(
            ids::BROWSER_ROW_BASE + i as u32,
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

    // Visible queued files + remove buttons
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
        tree.list_item(
            ids::QUEUE_ROW_BASE + i as u32,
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
    tree.textbox(
        ids::INPUT_SEND_PORT,
        Layout::send_port_input(),
        "Peer Port",
        &state.send_port,
        state.focused_input == Some(InputField::SendPort),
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
        tree.list_item(
            ids::PEER_ROW_BASE + i as u32,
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
    tree.textbox(
        ids::INPUT_PEER_PORT,
        Layout::peer_port_input(),
        "Peer Port",
        &state.edit_peer_port,
        state.focused_input == Some(InputField::PeerPort),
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
        tree.list_item(
            ids::OFFER_ROW_BASE + i as u32,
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
        tree.list_item(
            ids::INBOX_ROW_BASE + i as u32,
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
        tree.list_item(
            ids::HISTORY_ROW_BASE + i as u32,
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
    tree.textbox(
        ids::INPUT_CFG_PORT,
        Layout::cfg_port_input(),
        "Default Port",
        &state.cfg_port,
        state.focused_input == Some(InputField::CfgPort),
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
        SemanticAction::Toggle => (SemanticOutcome::Unsupported, PlatformOp::None),
    }
}

/// Pure host-testable semantic action dispatcher returning both the `SemanticOutcome`
/// and any optional bare-metal `PlatformOp` for filesystem/network/clipboard work.
pub fn handle_semantic_act_with_op(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PlatformOp) {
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
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED};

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
        t_send.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_send);
        assert!(t_send.find(ids::STATUS_BAR).unwrap().value.contains("Studio-MacBook"));

        // Peers tab
        st.tab = Tab::Peers;
        let t_peers = build_semantic_tree(&st);
        t_peers.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_peers);

        // Receive tab (empty, then with staged demo offer + inbox entry)
        st.tab = Tab::Receive;
        let t_recv_empty = build_semantic_tree(&st);
        t_recv_empty.assert_valid(WIN_W as i32, WIN_H as i32);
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
        t_recv_full.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_recv_full);

        // History tab
        st.tab = Tab::History;
        let t_hist = build_semantic_tree(&st);
        t_hist.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_hist);
        assert_eq!(t_hist.find(ids::READOUT_1).unwrap().value, "4");

        // Settings tab
        st.tab = Tab::Settings;
        st.lan_info.probed = true;
        st.lan_info.online = true;
        st.lan_info.ip = String::from("10.0.2.15");
        let t_cfg = build_semantic_tree(&st);
        t_cfg.assert_valid(WIN_W as i32, WIN_H as i32);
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
}
