//! OS-Native Semantic Control v3 tree builder, command schema, and direct
//! `OP_SEMANTIC_ACT` dispatcher for NetProbe.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    compute_latency_stats, format_count, format_ipv4, lookup_service, AppState, AppTab,
    FocusField, PortCategory, PortState, ProbeProto, ScanFilter, CIDR_PRESETS, QUICK_PREFIXES,
    SCAN_PROFILES, SERVICE_TABLE,
};
use crate::layout;

// =========================================================================
// Stable Node IDs (NID_APP_CTL = 1 reserved; 10..=151 globally unique)
// =========================================================================

// 10..29: Tabs, top toolbar, sidebar controls & NIC telemetry
pub const NODE_TAB_BASE: u32 = 10; // 10..=13
pub const NODE_MODE_BADGE: u32 = 14;
pub const NODE_BTN_NIC_INFO: u32 = 15;
pub const NODE_BTN_COPY: u32 = 16;
pub const NODE_BTN_SAVE: u32 = 17;

pub const NODE_BTN_ADD_TARGET: u32 = 20;
pub const NODE_BTN_DEL_TARGET: u32 = 21;
pub const NODE_TELEMETRY_PANEL: u32 = 22;
pub const NODE_SIDEBAR_SCROLL: u32 = 23; // ScrollArea parent for watchlist targets

// 30..64: Active-tab action buttons, presets, filters & mode toggles
pub const NODE_PROBE_PROTO: u32 = 30;
pub const NODE_PROBE_RUN: u32 = 31;
pub const NODE_PROBE_CLEAR: u32 = 32;

pub const NODE_SCAN_RUN: u32 = 33;
pub const NODE_SCAN_PROFILE_BASE: u32 = 34; // 34..=37 (4 scan profiles)
pub const NODE_SCAN_FILTER_BASE: u32 = 38; // 38..=40 (All / Open / Closed)
pub const NODE_SCAN_PROBE_PORT: u32 = 41;

pub const NODE_CIDR_DEC: u32 = 42;
pub const NODE_CIDR_INC: u32 = 43;
pub const NODE_CIDR_PREV: u32 = 44;
pub const NODE_CIDR_NEXT: u32 = 45;
pub const NODE_CIDR_USE_TARGET: u32 = 46;
pub const NODE_CIDR_PREFIX_BASE: u32 = 47; // 47..=53 (7 quick prefixes)
pub const NODE_CIDR_PRESET_BASE: u32 = 54; // 54..=57 (4 presets)
pub const NODE_CIDR_SPLIT_BASE: u32 = 58; // 58..=60 (/2, /4, /8)

pub const NODE_REF_ADD_SCANNER: u32 = 61;

// 65..69: Textbox inputs
pub const NODE_INPUT_PROBE_TARGET: u32 = 65;
pub const NODE_INPUT_SCAN_HOST: u32 = 66;
pub const NODE_INPUT_SCAN_PORTS: u32 = 67;
pub const NODE_INPUT_CIDR: u32 = 68;
pub const NODE_INPUT_REF_SEARCH: u32 = 69;

// 70..75: Reference category filters
pub const NODE_REF_CAT_BASE: u32 = 70; // 70..=75 (6 categories)

// 80..119 & 140..151: Visible list/table items
pub const NODE_SIDEBAR_TARGET_BASE: u32 = 80; // 80..=86 (up to 7 visible targets)
pub const NODE_PROBE_ROW_BASE: u32 = 90; // 90..=95 (up to 6 visible probe rows)
pub const NODE_SCAN_ROW_BASE: u32 = 96; // 96..=105 (up to 10 visible scan rows)
pub const NODE_CIDR_SPLIT_ROW_BASE: u32 = 106; // 106..=109 (up to 4 visible VLSM rows)
pub const NODE_REF_ROW_BASE: u32 = 140; // 140..=151 (up to 12 visible reference rows)

// 120..139: Computed outputs, canvas, sliders, scroll containers, inspectors & status bar
pub const NODE_KPI_AVG: u32 = 120;
pub const NODE_KPI_MINMAX: u32 = 121;
pub const NODE_KPI_P95: u32 = 122;
pub const NODE_KPI_REACH: u32 = 123;
pub const NODE_CHART_SUMMARY: u32 = 124; // Role::Canvas

pub const NODE_SCAN_SUMMARY: u32 = 125;
pub const NODE_SCAN_INSPECTOR: u32 = 126;

pub const NODE_CIDR_LEFT_SUMMARY: u32 = 127;
pub const NODE_CIDR_RIGHT_SUMMARY: u32 = 128;
pub const NODE_CIDR_BITS_SUMMARY: u32 = 129; // Role::Slider when valid CIDR, Role::Panel on error

pub const NODE_STATUS: u32 = 130;
pub const NODE_REF_INSPECTOR: u32 = 131;

pub const NODE_PROBE_SCROLL: u32 = 132;
pub const NODE_SCAN_SCROLL: u32 = 133;
pub const NODE_CIDR_SPLIT_SCROLL: u32 = 134;
pub const NODE_REF_SCROLL: u32 = 135;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<latency|scanner|cidr|reference>",
        summary: "Switch active NetProbe workspace tab",
    },
    CommandSpec {
        verb: "target.select",
        args: "<idx|name>",
        summary: "Select watchlist target by index or host/name",
    },
    CommandSpec {
        verb: "target.add",
        args: "[host]",
        summary: "Add current or specified host to watchlist",
    },
    CommandSpec {
        verb: "target.remove",
        args: "",
        summary: "Remove selected target from watchlist",
    },
    CommandSpec {
        verb: "probe.proto",
        args: "<http|https|tcp|next>",
        summary: "Set or cycle latency probe protocol",
    },
    CommandSpec {
        verb: "probe.target",
        args: "<URL_OR_HOST>",
        summary: "Set latency/DNS/HTTP probe target",
    },
    CommandSpec {
        verb: "probe.run",
        args: "[target] [proto=http|https|tcp]",
        summary: "Run live DNS/TCP/HTTP/HTTPS latency probe",
    },
    CommandSpec {
        verb: "probe.clear",
        args: "",
        summary: "Clear latency samples for active target",
    },
    CommandSpec {
        verb: "probe.select",
        args: "<idx>",
        summary: "Select probe sample row by index",
    },
    CommandSpec {
        verb: "ping",
        args: "<host[:port]>",
        summary: "Run TCP latency ping probe against host",
    },
    CommandSpec {
        verb: "http",
        args: "<url>",
        summary: "Run HTTP/HTTPS HEAD latency probe",
    },
    CommandSpec {
        verb: "dns",
        args: "<host>",
        summary: "Resolve & time DNS + connect probe for host",
    },
    CommandSpec {
        verb: "scan.host",
        args: "<HOST>",
        summary: "Set TCP port scanner target host",
    },
    CommandSpec {
        verb: "scan.ports",
        args: "<SPEC>",
        summary: "Set TCP port list/range (e.g. 80,443,8000-8010)",
    },
    CommandSpec {
        verb: "scan.profile",
        args: "<web|infra|data|top12|0..3>",
        summary: "Apply built-in port scan profile",
    },
    CommandSpec {
        verb: "scan.filter",
        args: "<all|open|closed>",
        summary: "Filter port scan results",
    },
    CommandSpec {
        verb: "scan.run",
        args: "[host=<H>] [ports=<P>]",
        summary: "Run live bounded TCP port scan",
    },
    CommandSpec {
        verb: "scan.select",
        args: "<idx>",
        summary: "Select filtered port scan row by index",
    },
    CommandSpec {
        verb: "scan.probe_port",
        args: "",
        summary: "Jump to Latency tab for selected port",
    },
    CommandSpec {
        verb: "cidr.set",
        args: "<IP/PREFIX>",
        summary: "Compute IPv4 CIDR subnet & host range",
    },
    CommandSpec {
        verb: "cidr.prefix",
        args: "<0..32|+N|-N|inc|dec|min|max>",
        summary: "Set or adjust CIDR prefix length",
    },
    CommandSpec {
        verb: "cidr.step",
        args: "<prev|next|+N|-N>",
        summary: "Step to adjacent IPv4 subnet block",
    },
    CommandSpec {
        verb: "cidr.preset",
        args: "<qemu|lan|vpc|p2p|0..3>",
        summary: "Load CIDR subnet preset",
    },
    CommandSpec {
        verb: "cidr.use_target",
        args: "",
        summary: "Load active target IP into CIDR calculator",
    },
    CommandSpec {
        verb: "cidr.split",
        args: "<2|4|8>",
        summary: "Set VLSM child subnet split ways",
    },
    CommandSpec {
        verb: "cidr.drill",
        args: "<idx>",
        summary: "Drill into VLSM child subnet by index",
    },
    CommandSpec {
        verb: "ref.search",
        args: "<QUERY>",
        summary: "Search IANA port & service reference",
    },
    CommandSpec {
        verb: "ref.category",
        args: "<all|web|remote|data|mail|infra>",
        summary: "Filter service directory by category",
    },
    CommandSpec {
        verb: "ref.select",
        args: "<idx>",
        summary: "Select filtered service entry by index",
    },
    CommandSpec {
        verb: "ref.add_scanner",
        args: "",
        summary: "Add selected service port to Port Scanner",
    },
    CommandSpec {
        verb: "nic",
        args: "",
        summary: "Query live FreeModOS NIC / DHCP / DNS status",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom> [target=sidebar|probe|scan|cidr|ref]",
        summary: "Scroll active table or watchlist",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy diagnostic report to clipboard",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save watchlist and settings to appdata",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show NetProbe command summary in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active diagnostics and log summary",
    },
];

/// Side-effect requested by a semantic action that requires bare-metal I/O (network/fs/clipboard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingIo {
    None,
    NicInfo,
    CopyReport,
    SaveState,
    ProbeLive,
    ScanLive,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for NetProbe.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("netprobe", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries recorded during a semantic handler back into the main logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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

fn tab_slug(tab: AppTab) -> &'static str {
    match tab {
        AppTab::Latency => "latency",
        AppTab::Scanner => "scanner",
        AppTab::Cidr => "cidr",
        AppTab::Reference => "reference",
    }
}

/// Build the complete deterministic Semantic Control v3 tree from `AppState` and `layout` rects.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // --- 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect) ---
    let cur = state.current_target();
    let ctl_summary = format!(
        "tab={} | target={} ({}) | {} | {} targets",
        tab_slug(state.tab),
        cur.name,
        cur.resolved_ip,
        state.probe_proto.as_str(),
        state.targets.len()
    );
    tree.app_control(
        Rect::from_xywh(0, 0, layout::WIDTH as i32, layout::TITLEBAR_H),
        "NetProbe Control",
        &ctl_summary,
    );

    // --- Top navigation tabs ---
    const TAB_LABELS: [&str; 4] = [
        "Tab 1: Latency Probe",
        "Tab 2: Port Scanner",
        "Tab 3: CIDR Calculator",
        "Tab 4: Port Reference",
    ];
    for (i, &lbl) in TAB_LABELS.iter().enumerate() {
        let tab = AppTab::from_idx(i);
        tree.tab(
            NODE_TAB_BASE + i as u32,
            layout::tab_rect(i),
            lbl,
            state.tab == tab,
            false,
        );
    }

    // --- Mode indicator & global toolbar buttons ---
    let mode_val = if state.busy_label.is_some() {
        "PROBING"
    } else if state.live_probes_run > 0 || state.nic.is_some() {
        "LIVE"
    } else {
        "OFFLINE"
    };
    tree.label_val(NODE_MODE_BADGE, layout::BADGE_RECT, "Network Mode", mode_val);
    tree.button(NODE_BTN_NIC_INFO, layout::BTN_NIC_INFO, "NIC Info", true, false);
    tree.button(NODE_BTN_COPY, layout::BTN_COPY, "Copy Report", true, false);
    tree.button(
        NODE_BTN_SAVE,
        layout::BTN_SAVE,
        "Save Config",
        true,
        state.dirty,
    );

    // --- Left Sidebar: ScrollArea + Watchlist targets, buttons, and NIC/session summary ---
    let sb_rect = Rect::new(14, layout::SIDEBAR_LIST_Y - 2, 198, 392);
    let sb_summary = format!(
        "selected {}/{} (offset {})",
        state.selected_target + 1,
        state.targets.len(),
        state.sidebar_scroll
    );
    tree.scrollarea(NODE_SIDEBAR_SCROLL, sb_rect, "Watchlist Targets", &sb_summary);

    for vis_i in 0..layout::SIDEBAR_VISIBLE_ROWS {
        let idx = state.sidebar_scroll + vis_i;
        let Some(t) = state.targets.get(idx) else {
            break;
        };
        let label = format!("Target {}: {}", idx + 1, t.name);
        let value = format!(
            "{} | {} | {} | {} open",
            t.proto.as_str(),
            t.resolved_ip,
            t.avg_rtt_label(),
            t.open_ports_count()
        );
        tree.list_item_in(
            NODE_SIDEBAR_TARGET_BASE + vis_i as u32,
            NODE_SIDEBAR_SCROLL,
            layout::sidebar_row_rect(vis_i),
            &label,
            &value,
            idx == state.selected_target,
        );
    }

    tree.button(
        NODE_BTN_ADD_TARGET,
        layout::BTN_ADD_TARGET,
        "Add Target",
        state.targets.len() < 16,
        false,
    );
    tree.button(
        NODE_BTN_DEL_TARGET,
        layout::BTN_DEL_TARGET,
        "Remove Target",
        state.targets.len() > 1,
        false,
    );

    let telemetry_val = if let Some(nic) = &state.nic {
        format!(
            "IP {} | GW {} | DNS {}",
            nic.cidr_string(),
            format_ipv4(nic.gw),
            format_ipv4(nic.dns)
        )
    } else {
        let open_total: usize = state.targets.iter().map(|t| t.open_ports_count()).sum();
        format!(
            "NIC offline | Live probes: {} | Open: {} ports",
            state.live_probes_run, open_total
        )
    };
    tree.panel(
        NODE_TELEMETRY_PANEL,
        layout::TELEMETRY_CARD_RECT,
        "Host NIC & Session",
        &telemetry_val,
    );

    // --- Active Tab Content ---
    match state.tab {
        AppTab::Latency => build_latency_nodes(&mut tree, state),
        AppTab::Scanner => build_scanner_nodes(&mut tree, state),
        AppTab::Cidr => build_cidr_nodes(&mut tree, state),
        AppTab::Reference => build_reference_nodes(&mut tree, state),
    }

    // --- Bottom Status Bar ---
    let status_val = state.busy_label.as_deref().unwrap_or(&state.status_msg);
    tree.label_val(NODE_STATUS, layout::STATUSBAR_RECT, "Status", status_val);

    tree
}

fn build_latency_nodes(tree: &mut SemanticTree, state: &AppState) {
    let proto_lbl = format!("Cycle Protocol ({})", state.probe_proto.as_str());
    tree.button(NODE_PROBE_PROTO, layout::PROBE_PROTO_BTN, &proto_lbl, true, false);
    tree.textbox(
        NODE_INPUT_PROBE_TARGET,
        layout::PROBE_TARGET_INPUT,
        "Probe Target URL",
        &state.probe_input,
        state.focus == FocusField::ProbeTarget,
    );
    tree.button(NODE_PROBE_RUN, layout::PROBE_RUN_BTN, "Probe Live", true, false);
    tree.button(NODE_PROBE_CLEAR, layout::PROBE_CLEAR_BTN, "Clear Trace", true, false);

    let target = state.current_target();
    let stats = compute_latency_stats(&target.samples);

    let avg_v = if stats.ok_count > 0 {
        format!("{} ms (last {} ms)", stats.avg_ms, stats.last_ms)
    } else {
        String::from("No OK samples")
    };
    let mm_v = if stats.ok_count > 0 {
        format!(
            "{} / {} ms (spread {} ms)",
            stats.min_ms,
            stats.max_ms,
            stats.max_ms.saturating_sub(stats.min_ms)
        )
    } else {
        String::from("--")
    };
    let p95_v = if stats.ok_count > 0 {
        format!("{} ms (jitter +-{} ms)", stats.p95_ms, stats.jitter_ms)
    } else {
        String::from("--")
    };
    let reach_v = if stats.total > 0 {
        let ok_pct = 100u32.saturating_sub(stats.loss_pct);
        format!(
            "{ok_pct}% ({}/{} OK, {}% loss)",
            stats.ok_count, stats.total, stats.loss_pct
        )
    } else {
        String::from("No samples")
    };

    tree.label_val(NODE_KPI_AVG, layout::kpi_card_rect(0), "Avg Latency", &avg_v);
    tree.label_val(NODE_KPI_MINMAX, layout::kpi_card_rect(1), "Min / Max Latency", &mm_v);
    tree.label_val(NODE_KPI_P95, layout::kpi_card_rect(2), "P95 / Jitter", &p95_v);
    tree.label_val(NODE_KPI_REACH, layout::kpi_card_rect(3), "Reachability", &reach_v);

    let has_live = target.samples.iter().any(|s| s.live);
    let mode_tag = if has_live { "Live+Base" } else { "Starter" };
    let chart_val = if let Some(sel) = state.selected_sample.and_then(|i| target.samples.get(i)) {
        if sel.ok {
            format!(
                "#{} {} DNS {}ms Conn {}ms Tot {}ms | {}",
                sel.seq, sel.status_label, sel.dns_ms, sel.connect_ms, sel.total_ms, mode_tag
            )
        } else {
            format!(
                "#{} {} ({}) | {}",
                sel.seq, sel.status_label, sel.resolved_ip, mode_tag
            )
        }
    } else {
        format!("No samples ({})", target.name)
    };
    tree.canvas(
        NODE_CHART_SUMMARY,
        layout::CHART_CARD_RECT,
        "RTT Latency Sparkline",
        &chart_val,
        false,
    );

    let total = target.samples.len();
    let tbl_summary = format!("{} samples (scroll {})", total, state.probe_scroll);
    tree.scrollarea(
        NODE_PROBE_SCROLL,
        layout::PROBE_TABLE_RECT,
        "Probe Samples Table",
        &tbl_summary,
    );

    for vis_i in 0..layout::PROBE_TABLE_VISIBLE_ROWS {
        let rev_off = state.probe_scroll + vis_i;
        if rev_off >= total {
            break;
        }
        let sample_idx = total - 1 - rev_off;
        let s = &target.samples[sample_idx];
        let lbl = format!("Probe #{} {}", s.seq, s.proto.as_str());
        let tot_s = if s.ok {
            format!("{}ms", s.total_ms)
        } else {
            String::from("ERR")
        };
        let val = format!(
            "{} | {} | DNS {}ms Conn {}ms Tot {}",
            s.resolved_ip, s.status_label, s.dns_ms, s.connect_ms, tot_s
        );
        tree.list_item_in(
            NODE_PROBE_ROW_BASE + vis_i as u32,
            NODE_PROBE_SCROLL,
            layout::probe_row_rect(vis_i),
            &lbl,
            &val,
            state.selected_sample == Some(sample_idx),
        );
    }
}

fn build_scanner_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.textbox(
        NODE_INPUT_SCAN_HOST,
        layout::SCAN_HOST_INPUT,
        "Scan Host",
        &state.scan_host,
        state.focus == FocusField::ScanHost,
    );
    tree.textbox(
        NODE_INPUT_SCAN_PORTS,
        layout::SCAN_PORTS_INPUT,
        "Scan Ports",
        &state.scan_ports,
        state.focus == FocusField::ScanPorts,
    );
    tree.button(NODE_SCAN_RUN, layout::SCAN_RUN_BTN, "Scan Live", true, false);

    for (i, &(name, spec)) in SCAN_PROFILES.iter().enumerate() {
        let lbl = format!("Preset: {name} Ports");
        tree.button(
            NODE_SCAN_PROFILE_BASE + i as u32,
            layout::scan_profile_rect(i),
            &lbl,
            true,
            state.scan_ports.trim() == spec,
        );
    }

    const FILTER_NAMES: [&str; 3] = [
        "Filter: All Ports",
        "Filter: Open Ports",
        "Filter: Closed/Filtered Ports",
    ];
    for (i, &lbl) in FILTER_NAMES.iter().enumerate() {
        tree.button(
            NODE_SCAN_FILTER_BASE + i as u32,
            layout::scan_filter_rect(i),
            lbl,
            true,
            state.scan_filter == ScanFilter::from_idx(i),
        );
    }

    let target = state.current_target();
    let total_n = target.scan_rows.len();
    let open_n = target
        .scan_rows
        .iter()
        .filter(|r| r.state == PortState::Open)
        .count();
    let mode_lbl = if target.scan_is_live { "LIVE" } else { "SAMPLE" };
    let sum_val = format!(
        "IP {} | {open_n} open / {total_n} scanned | {mode_lbl}",
        target.resolved_ip
    );
    tree.label_val(
        NODE_SCAN_SUMMARY,
        layout::SCAN_SUMMARY_RECT,
        "Port Scan Summary",
        &sum_val,
    );

    let filtered = state.filtered_scan_indices();
    let scan_tbl_val = format!("{} rows (scroll {})", filtered.len(), state.scan_scroll);
    tree.scrollarea(
        NODE_SCAN_SCROLL,
        layout::SCAN_TABLE_RECT,
        "Port Scan Table",
        &scan_tbl_val,
    );

    for vis_i in 0..layout::SCAN_TABLE_VISIBLE_ROWS {
        let f_idx = state.scan_scroll + vis_i;
        let Some(&row_idx) = filtered.get(f_idx) else {
            break;
        };
        let row = &target.scan_rows[row_idx];
        let lbl = format!("Port {}/TCP {}", row.port, row.service);
        let rtt_s = if row.rtt_ms > 0 {
            format!("{}ms", row.rtt_ms)
        } else {
            String::from("--")
        };
        let val = format!("{} | {} | {}", row.state.label(), rtt_s, row.note);
        tree.list_item_in(
            NODE_SCAN_ROW_BASE + vis_i as u32,
            NODE_SCAN_SCROLL,
            layout::scan_row_rect(vis_i),
            &lbl,
            &val,
            f_idx == state.scan_selected,
        );
    }

    let inspector_val = if let Some(&row_idx) = filtered.get(state.scan_selected) {
        let row = &target.scan_rows[row_idx];
        lookup_service(row.port)
            .map(|e| {
                format!(
                    "{}/TCP {} ({}) [{}]: {}",
                    e.port,
                    row.state.label(),
                    e.name,
                    e.tls.badge(),
                    e.description
                )
            })
            .unwrap_or_else(|| format!("{}/TCP {} — {}", row.port, row.state.label(), row.note))
    } else {
        String::from("No matching port scan entries")
    };
    let inspector_rect = Rect::new(
        layout::SCAN_FOOTER_RECT.left,
        layout::SCAN_FOOTER_RECT.top,
        672,
        layout::SCAN_FOOTER_RECT.bottom,
    );
    tree.panel(
        NODE_SCAN_INSPECTOR,
        inspector_rect,
        "Selected Port Inspector",
        &inspector_val,
    );
    tree.button(
        NODE_SCAN_PROBE_PORT,
        layout::SCAN_PROBE_PORT_BTN,
        "Probe Selected Port",
        !filtered.is_empty(),
        false,
    );
}

fn build_cidr_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.textbox(
        NODE_INPUT_CIDR,
        layout::CIDR_INPUT_RECT,
        "CIDR Input",
        &state.cidr_input,
        state.focus == FocusField::CidrInput,
    );
    tree.button(
        NODE_CIDR_DEC,
        layout::CIDR_PREFIX_DEC,
        "Decrease CIDR Prefix",
        true,
        false,
    );
    tree.button(
        NODE_CIDR_INC,
        layout::CIDR_PREFIX_INC,
        "Increase CIDR Prefix",
        true,
        false,
    );
    tree.button(
        NODE_CIDR_PREV,
        layout::CIDR_PREV_NET,
        "Previous Subnet",
        true,
        false,
    );
    tree.button(
        NODE_CIDR_NEXT,
        layout::CIDR_NEXT_NET,
        "Next Subnet",
        true,
        false,
    );
    tree.button(
        NODE_CIDR_USE_TARGET,
        layout::CIDR_USE_TARGET,
        "Use Target IP",
        true,
        false,
    );

    let active_prefix = state.cidr_info.as_ref().map(|i| i.prefix);
    for (i, &p) in QUICK_PREFIXES.iter().enumerate() {
        let lbl = format!("Prefix /{p}");
        tree.button(
            NODE_CIDR_PREFIX_BASE + i as u32,
            layout::cidr_quick_prefix_rect(i),
            &lbl,
            true,
            active_prefix == Some(p),
        );
    }

    for (i, &(name, preset_cidr)) in CIDR_PRESETS.iter().enumerate() {
        let lbl = format!("Preset: {name} ({preset_cidr})");
        tree.button(
            NODE_CIDR_PRESET_BASE + i as u32,
            layout::cidr_preset_rect(i),
            &lbl,
            true,
            state.cidr_input.trim() == preset_cidr,
        );
    }

    if let Some(info) = &state.cidr_info {
        let bits_val = format!(
            "/{} | Network {}b / Host {}b | {}",
            info.prefix,
            info.prefix,
            32 - info.prefix,
            info.hex_ip
        );
        tree.slider(
            NODE_CIDR_BITS_SUMMARY,
            layout::CIDR_BITS_CARD,
            "CIDR Prefix Length",
            &bits_val,
            true,
            false,
        );

        let left_val = format!(
            "Net {} | Bcast {} | Mask {} | {}",
            format_ipv4(info.network),
            format_ipv4(info.broadcast),
            format_ipv4(info.netmask),
            info.scope
        );
        tree.panel(
            NODE_CIDR_LEFT_SUMMARY,
            layout::CIDR_LEFT_CARD,
            "CIDR Network Summary",
            &left_val,
        );

        let right_val = format!(
            "{}-{} | {} usable / {} total | {}",
            format_ipv4(info.first_host),
            format_ipv4(info.last_host),
            format_count(info.usable_hosts),
            format_count(info.total_addrs),
            info.ip_class
        );
        tree.panel(
            NODE_CIDR_RIGHT_SUMMARY,
            layout::CIDR_RIGHT_CARD,
            "CIDR Host Range",
            &right_val,
        );

        const SPLIT_OPT: [(u8, &str); 3] = [
            (2, "Split Subnet /2"),
            (4, "Split Subnet /4"),
            (8, "Split Subnet /8"),
        ];
        for (i, &(ways, lbl)) in SPLIT_OPT.iter().enumerate() {
            tree.button(
                NODE_CIDR_SPLIT_BASE + i as u32,
                layout::cidr_split_btn_rect(i),
                lbl,
                true,
                state.cidr_split_ways == ways,
            );
        }

        let children = state.cidr_child_subnets();
        let split_val = format!(
            "{} child subnets (/{}, scroll {})",
            children.len(),
            state.cidr_split_ways,
            state.cidr_split_scroll
        );
        tree.scrollarea(
            NODE_CIDR_SPLIT_SCROLL,
            layout::CIDR_SPLIT_CARD,
            "VLSM Subnets List",
            &split_val,
        );

        for vis_i in 0..layout::CIDR_SPLIT_VISIBLE_ROWS {
            let idx = state.cidr_split_scroll + vis_i;
            let Some(child) = children.get(idx) else {
                break;
            };
            let lbl = format!(
                "VLSM #{}: {}/{}",
                idx + 1,
                format_ipv4(child.network),
                child.prefix
            );
            let val = format!(
                "{}-{} | Bcast {} | {} hosts",
                format_ipv4(child.first_host),
                format_ipv4(child.last_host),
                format_ipv4(child.broadcast),
                format_count(child.usable_hosts)
            );
            tree.list_item_in(
                NODE_CIDR_SPLIT_ROW_BASE + vis_i as u32,
                NODE_CIDR_SPLIT_SCROLL,
                layout::cidr_split_row_rect(vis_i),
                &lbl,
                &val,
                false,
            );
        }
    } else {
        let err = state
            .cidr_error
            .as_deref()
            .unwrap_or("Invalid IPv4/CIDR input");
        tree.panel(
            NODE_CIDR_BITS_SUMMARY,
            layout::CIDR_BITS_CARD,
            "CIDR Error",
            err,
        );
    }
}

fn build_reference_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.textbox(
        NODE_INPUT_REF_SEARCH,
        layout::REF_SEARCH_INPUT,
        "Port Reference Search",
        &state.ref_search,
        state.focus == FocusField::RefSearch,
    );

    for i in 0..6 {
        let cat = PortCategory::from_idx(i);
        let lbl = format!("Category: {}", cat.label());
        tree.button(
            NODE_REF_CAT_BASE + i as u32,
            layout::ref_category_rect(i),
            &lbl,
            true,
            state.ref_category == cat,
        );
    }

    let filtered = state.filtered_ref_indices();
    let ref_tbl_val = format!("{} services (scroll {})", filtered.len(), state.ref_scroll);
    tree.scrollarea(
        NODE_REF_SCROLL,
        layout::REF_TABLE_RECT,
        "Service Directory Table",
        &ref_tbl_val,
    );

    for vis_i in 0..layout::REF_TABLE_VISIBLE_ROWS {
        let f_idx = state.ref_scroll + vis_i;
        let Some(&tbl_idx) = filtered.get(f_idx) else {
            break;
        };
        let entry = SERVICE_TABLE[tbl_idx];
        let lbl = format!("Service {}/{} {}", entry.port, entry.proto, entry.name);
        let val = format!(
            "[{}] [{}] {}",
            entry.category.label(),
            entry.tls.badge(),
            entry.description
        );
        tree.list_item_in(
            NODE_REF_ROW_BASE + vis_i as u32,
            NODE_REF_SCROLL,
            layout::ref_row_rect(vis_i),
            &lbl,
            &val,
            f_idx == state.ref_selected,
        );
    }

    let insp_val = if let Some(&tbl_idx) = filtered.get(state.ref_selected) {
        let e = SERVICE_TABLE[tbl_idx];
        format!(
            "{}/{} {} [{}] [{}]: {}",
            e.port,
            e.proto,
            e.name,
            e.category.label(),
            e.tls.badge(),
            e.description
        )
    } else {
        String::from("No matching services")
    };
    let insp_rect = Rect::new(
        layout::REF_INSPECTOR_RECT.left,
        layout::REF_INSPECTOR_RECT.top,
        658,
        layout::REF_INSPECTOR_RECT.bottom,
    );
    tree.panel(
        NODE_REF_INSPECTOR,
        insp_rect,
        "Selected Service Inspector",
        &insp_val,
    );
    tree.button(
        NODE_REF_ADD_SCANNER,
        layout::REF_ADD_TO_SCAN_BTN,
        "Add Service to Scanner",
        !filtered.is_empty(),
        false,
    );
}

// =========================================================================
// Scrolling & Adjustment Helpers
// =========================================================================

fn apply_scroll_offset(current: &mut usize, max_scroll: usize, page: usize, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") {
        *current = current.saturating_sub(1);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") {
        *current = (*current + 1).min(max_scroll);
        return true;
    }
    if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
        *current = current.saturating_sub(page);
        return true;
    }
    if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
        *current = (*current + page).min(max_scroll);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        *current = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        *current = max_scroll;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, *current as i32, 1, 0, max_scroll as i32) {
        *current = next as usize;
        return true;
    }
    false
}

fn scroll_sidebar(state: &mut AppState, dir: &str) -> bool {
    let max_s = state.targets.len().saturating_sub(layout::SIDEBAR_VISIBLE_ROWS);
    apply_scroll_offset(&mut state.sidebar_scroll, max_s, 3, dir)
}

fn scroll_probe_table(state: &mut AppState, dir: &str) -> bool {
    let max_s = state
        .current_target()
        .samples
        .len()
        .saturating_sub(layout::PROBE_TABLE_VISIBLE_ROWS);
    apply_scroll_offset(&mut state.probe_scroll, max_s, 4, dir)
}

fn scroll_scan_table(state: &mut AppState, dir: &str) -> bool {
    let max_s = state
        .filtered_scan_indices()
        .len()
        .saturating_sub(layout::SCAN_TABLE_VISIBLE_ROWS);
    apply_scroll_offset(&mut state.scan_scroll, max_s, 5, dir)
}

fn scroll_cidr_split(state: &mut AppState, dir: &str) -> bool {
    let max_s = state
        .cidr_child_subnets()
        .len()
        .saturating_sub(layout::CIDR_SPLIT_VISIBLE_ROWS);
    apply_scroll_offset(&mut state.cidr_split_scroll, max_s, 4, dir)
}

fn scroll_ref_table(state: &mut AppState, dir: &str) -> bool {
    let max_s = state
        .filtered_ref_indices()
        .len()
        .saturating_sub(layout::REF_TABLE_VISIBLE_ROWS);
    apply_scroll_offset(&mut state.ref_scroll, max_s, 6, dir)
}

fn parse_prefix_arg(arg: &str, cur_prefix: u8) -> Option<u8> {
    let s = arg.trim();
    let cleaned = s.strip_prefix('/').unwrap_or(s);
    parse_adjust_delta(cleaned, cur_prefix as i32, 1, 0, 32).map(|v| v as u8)
}

// =========================================================================
// `NID_APP_CTL` Command Dispatcher
// =========================================================================

fn handle_app_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, PendingIo) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, PendingIo::None);
    }

    if verb_eq(verb, "tab") {
        let target = match args.trim().to_ascii_lowercase().as_str() {
            "latency" | "probe" | "ping" | "0" => Some(AppTab::Latency),
            "scanner" | "scan" | "ports" | "1" => Some(AppTab::Scanner),
            "cidr" | "subnet" | "2" => Some(AppTab::Cidr),
            "reference" | "ref" | "ports_ref" | "iana" | "3" => Some(AppTab::Reference),
            _ => None,
        };
        return match target {
            Some(t) => {
                state.switch_tab(t);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "target.select") {
        let sel = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args)
            .trim();
        if sel.is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        let idx = if let Ok(i) = sel.parse::<usize>() {
            if i < state.targets.len() {
                Some(i)
            } else {
                None
            }
        } else {
            let needle = sel.to_ascii_lowercase();
            state.targets.iter().position(|t| {
                t.name.to_ascii_lowercase().contains(&needle)
                    || t.host.to_ascii_lowercase().contains(&needle)
            })
        };
        return match idx {
            Some(i) => {
                state.select_target(i);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "target.add") {
        if state.targets.len() >= 16 {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        let host = parse_kv_arg(args, "host").unwrap_or(args).trim();
        if !host.is_empty() {
            state.set_input_value(FocusField::ProbeTarget, host);
        }
        state.add_custom_target();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "target.remove") {
        if state.targets.len() <= 1 {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.delete_selected_target();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "probe.proto") {
        let p = match args.trim().to_ascii_lowercase().as_str() {
            "http" => Some(ProbeProto::Http),
            "https" => Some(ProbeProto::Https),
            "tcp" => Some(ProbeProto::Tcp),
            "" | "next" | "cycle" => Some(state.probe_proto.next()),
            _ => None,
        };
        return match p {
            Some(proto) => {
                state.probe_proto = proto;
                state.status_msg = format!("Probe protocol set to {}", proto.as_str());
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "probe.target") {
        let t = parse_kv_arg(args, "target").unwrap_or(args).trim();
        if t.is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.switch_tab(AppTab::Latency);
        state.set_input_value(FocusField::ProbeTarget, t);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "probe.run") || verb_eq(verb, "ping") || verb_eq(verb, "http") || verb_eq(verb, "dns") {
        state.switch_tab(AppTab::Latency);
        let proto_override = parse_kv_arg(args, "proto");
        let target_arg = parse_kv_arg(args, "target")
            .or_else(|| parse_kv_arg(args, "host"))
            .or_else(|| parse_kv_arg(args, "url"))
            .unwrap_or_else(|| {
                let (first, _) = parse_command_line(args);
                if first.contains('=') {
                    ""
                } else {
                    first
                }
            })
            .trim();
        if !target_arg.is_empty() {
            state.set_input_value(FocusField::ProbeTarget, target_arg);
        }
        if let Some(po) = proto_override {
            match po.to_ascii_lowercase().as_str() {
                "http" => state.probe_proto = ProbeProto::Http,
                "https" => state.probe_proto = ProbeProto::Https,
                "tcp" => state.probe_proto = ProbeProto::Tcp,
                _ => return (SemanticOutcome::Unsupported, PendingIo::None),
            }
        } else if verb_eq(verb, "ping") {
            state.probe_proto = ProbeProto::Tcp;
        } else if verb_eq(verb, "http") {
            if state.probe_input.starts_with("https://") {
                state.probe_proto = ProbeProto::Https;
            } else {
                state.probe_proto = ProbeProto::Http;
            }
        }
        return (SemanticOutcome::Ok, PendingIo::ProbeLive);
    }

    if verb_eq(verb, "probe.clear") {
        state.clear_probe_samples();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "probe.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        let len = state.current_target().samples.len();
        if idx >= len {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        let sample_idx = len - 1 - idx;
        state.selected_sample = Some(sample_idx);
        let seq = state.current_target().samples[sample_idx].seq;
        state.status_msg = format!("Selected probe sample #{seq}");
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "scan.host") {
        let h = parse_kv_arg(args, "host").unwrap_or(args).trim();
        if h.is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.switch_tab(AppTab::Scanner);
        state.set_input_value(FocusField::ScanHost, h);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "scan.ports") {
        let p = parse_kv_arg(args, "ports").unwrap_or(args).trim();
        if p.is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.switch_tab(AppTab::Scanner);
        state.set_input_value(FocusField::ScanPorts, p);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "scan.profile") {
        let idx = match args.trim().to_ascii_lowercase().as_str() {
            "0" | "web" => Some(0),
            "1" | "infra" => Some(1),
            "2" | "data" => Some(2),
            "3" | "top12" | "top" => Some(3),
            _ => None,
        };
        return match idx {
            Some(i) => {
                state.switch_tab(AppTab::Scanner);
                state.apply_scan_profile(i);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "scan.filter") {
        let filter = match args.trim().to_ascii_lowercase().as_str() {
            "all" | "0" => Some(ScanFilter::All),
            "open" | "1" => Some(ScanFilter::OpenOnly),
            "closed" | "filtered" | "2" => Some(ScanFilter::ClosedOrErr),
            _ => None,
        };
        return match filter {
            Some(f) => {
                state.switch_tab(AppTab::Scanner);
                state.scan_filter = f;
                state.scan_selected = 0;
                state.scan_scroll = 0;
                let n = state.filtered_scan_indices().len();
                state.status_msg = format!("Port scan filter updated ({n} rows shown)");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "scan.run") {
        state.switch_tab(AppTab::Scanner);
        if let Some(h) = parse_kv_arg(args, "host") {
            if !h.is_empty() {
                state.set_input_value(FocusField::ScanHost, h);
            }
        }
        if let Some(p) = parse_kv_arg(args, "ports") {
            if !p.is_empty() {
                state.set_input_value(FocusField::ScanPorts, p);
            }
        }
        return (SemanticOutcome::Ok, PendingIo::ScanLive);
    }

    if verb_eq(verb, "scan.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        let filtered = state.filtered_scan_indices();
        let Some(&row_idx) = filtered.get(idx) else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        state.switch_tab(AppTab::Scanner);
        state.scan_selected = idx;
        if idx < state.scan_scroll {
            state.scan_scroll = idx;
        } else if idx >= state.scan_scroll + layout::SCAN_TABLE_VISIBLE_ROWS {
            state.scan_scroll = idx + 1 - layout::SCAN_TABLE_VISIBLE_ROWS;
        }
        let row = &state.current_target().scan_rows[row_idx];
        state.status_msg = format!(
            "Selected port {}/TCP ({}) — {}",
            row.port,
            row.service,
            row.state.label()
        );
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "scan.probe_port") {
        if state.filtered_scan_indices().is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.jump_probe_selected_scan_port();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "cidr.set") {
        let spec = parse_kv_arg(args, "cidr").unwrap_or(args).trim();
        if spec.is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.switch_tab(AppTab::Cidr);
        state.set_input_value(FocusField::CidrInput, spec);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "cidr.prefix") {
        let cur = state.cidr_info.as_ref().map(|i| i.prefix).unwrap_or(24);
        let Some(next) = parse_prefix_arg(args, cur) else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        state.switch_tab(AppTab::Cidr);
        state.set_cidr_prefix(next);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "cidr.step") {
        let s = args.trim().to_ascii_lowercase();
        let delta: i32 = match s.as_str() {
            "prev" | "dec" | "-1" => -1,
            "next" | "inc" | "+1" | "1" => 1,
            _ => match s.parse::<i32>() {
                Ok(v) if v != 0 => v,
                _ => return (SemanticOutcome::Unsupported, PendingIo::None),
            },
        };
        state.switch_tab(AppTab::Cidr);
        state.step_cidr_subnet(delta);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "cidr.preset") {
        let idx = match args.trim().to_ascii_lowercase().as_str() {
            "0" | "qemu" => Some(0),
            "1" | "lan" => Some(1),
            "2" | "vpc" => Some(2),
            "3" | "p2p" => Some(3),
            _ => None,
        };
        return match idx {
            Some(i) => {
                state.switch_tab(AppTab::Cidr);
                state.load_cidr_string(CIDR_PRESETS[i].1);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "cidr.use_target") {
        state.switch_tab(AppTab::Cidr);
        state.load_target_cidr();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "cidr.split") {
        let ways = match args.trim().strip_prefix('/').unwrap_or(args.trim()) {
            "2" => Some(2u8),
            "4" => Some(4u8),
            "8" => Some(8u8),
            _ => None,
        };
        return match ways {
            Some(w) => {
                state.switch_tab(AppTab::Cidr);
                state.cidr_split_ways = w;
                state.cidr_split_scroll = 0;
                state.dirty = true;
                state.status_msg = format!("VLSM splitter set to /{w} subnets");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "cidr.drill") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        let children = state.cidr_child_subnets();
        let Some(child) = children.get(idx) else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        state.switch_tab(AppTab::Cidr);
        let s = format!("{}/{}", format_ipv4(child.network), child.prefix);
        state.load_cidr_string(&s);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "ref.search") {
        let q = parse_kv_arg(args, "query").unwrap_or(args);
        state.switch_tab(AppTab::Reference);
        state.set_input_value(FocusField::RefSearch, q);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "ref.category") {
        let cat = match args.trim().to_ascii_lowercase().as_str() {
            "all" | "0" => Some(PortCategory::All),
            "web" | "1" => Some(PortCategory::Web),
            "remote" | "2" => Some(PortCategory::Remote),
            "data" | "3" => Some(PortCategory::Data),
            "mail" | "4" => Some(PortCategory::Mail),
            "infra" | "5" => Some(PortCategory::Infra),
            _ => None,
        };
        return match cat {
            Some(c) => {
                state.switch_tab(AppTab::Reference);
                state.ref_category = c;
                state.ref_selected = 0;
                state.ref_scroll = 0;
                let n = state.filtered_ref_indices().len();
                state.status_msg = format!("Category '{}': {n} services", c.label());
                (SemanticOutcome::Ok, PendingIo::None)
            }
            None => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    if verb_eq(verb, "ref.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        let filtered = state.filtered_ref_indices();
        let Some(&tbl_idx) = filtered.get(idx) else {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        };
        state.switch_tab(AppTab::Reference);
        state.ref_selected = idx;
        if idx < state.ref_scroll {
            state.ref_scroll = idx;
        } else if idx >= state.ref_scroll + layout::REF_TABLE_VISIBLE_ROWS {
            state.ref_scroll = idx + 1 - layout::REF_TABLE_VISIBLE_ROWS;
        }
        let e = SERVICE_TABLE[tbl_idx];
        state.status_msg = format!("Selected service {}/{} ({})", e.port, e.proto, e.name);
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "ref.add_scanner") {
        if state.filtered_ref_indices().is_empty() {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        state.add_selected_ref_to_scanner();
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "nic") {
        return (SemanticOutcome::Ok, PendingIo::NicInfo);
    }

    if verb_eq(verb, "scroll") {
        let target = parse_kv_arg(args, "target").unwrap_or("");
        let (dir_tok, _) = parse_command_line(args);
        let dir = parse_kv_arg(args, "dir").unwrap_or(dir_tok);
        let ok = if target.eq_ignore_ascii_case("sidebar") || target.eq_ignore_ascii_case("targets") {
            scroll_sidebar(state, dir)
        } else if target.eq_ignore_ascii_case("probe") || target.eq_ignore_ascii_case("latency") {
            scroll_probe_table(state, dir)
        } else if target.eq_ignore_ascii_case("scan") || target.eq_ignore_ascii_case("scanner") {
            scroll_scan_table(state, dir)
        } else if target.eq_ignore_ascii_case("cidr") || target.eq_ignore_ascii_case("vlsm") {
            scroll_cidr_split(state, dir)
        } else if target.eq_ignore_ascii_case("ref") || target.eq_ignore_ascii_case("reference") {
            scroll_ref_table(state, dir)
        } else {
            match state.tab {
                AppTab::Latency => scroll_probe_table(state, dir),
                AppTab::Scanner => scroll_scan_table(state, dir),
                AppTab::Cidr => scroll_cidr_split(state, dir),
                AppTab::Reference => scroll_ref_table(state, dir),
            }
        };
        return if ok {
            (SemanticOutcome::Ok, PendingIo::None)
        } else {
            (SemanticOutcome::Unsupported, PendingIo::None)
        };
    }

    if verb_eq(verb, "copy") {
        let report = state.format_clipboard_report();
        state.status_msg = format!("Prepared report ({} B) for clipboard", report.len());
        return (SemanticOutcome::Ok, PendingIo::CopyReport);
    }

    if verb_eq(verb, "save") {
        state.status_msg = format!("Saving {} targets...", state.targets.len());
        return (SemanticOutcome::Ok, PendingIo::SaveState);
    }

    if verb_eq(verb, "help") {
        state.status_msg = format!(
            "Commands ({}): tab, target.*, probe.*, ping, http, dns, scan.*, cidr.*, ref.*, nic, scroll, copy, save, schema, status",
            COMMANDS.len()
        );
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        let tree = build_semantic_tree(state);
        state.status_msg = format!(
            "Schema v3: {} cmds, {} nodes, {} B",
            COMMANDS.len(),
            tree.len(),
            js.len()
        );
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    if verb_eq(verb, "status") {
        let cur = state.current_target();
        let stats = compute_latency_stats(&cur.samples);
        let log_sum = state.sem_log.summary_text();
        state.status_msg = if log_sum.is_empty() {
            format!(
                "tab={} | {} ({}) | avg={}ms | {} open | cidr={}",
                tab_slug(state.tab),
                cur.name,
                cur.resolved_ip,
                stats.avg_ms,
                cur.open_ports_count(),
                state.cidr_input
            )
        } else {
            format!(
                "tab={} | {} ({}) | avg={}ms | log: {}",
                tab_slug(state.tab),
                cur.name,
                cur.resolved_ip,
                stats.avg_ms,
                log_sum
            )
        };
        return (SemanticOutcome::Ok, PendingIo::None);
    }

    (SemanticOutcome::Unsupported, PendingIo::None)
}

// =========================================================================
// Direct Semantic Action Handler (`OP_SEMANTIC_ACT`)
// =========================================================================

#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_io(state, node_id, action).0
}

pub fn handle_semantic_act_with_io(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PendingIo) {
    // --- 0. Root Command/Action Controller (`NID_APP_CTL = 1`) ---
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_app_command(state, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                handle_app_command(state, "status")
            }
            SemanticAction::Toggle => {
                state.cycle_probe_proto();
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::Scroll(dir) => handle_app_command(state, &format!("scroll {dir}")),
            SemanticAction::Adjust(delta) => {
                if state.tab == AppTab::Cidr {
                    handle_app_command(state, &format!("cidr.prefix {delta}"))
                } else {
                    handle_app_command(state, &format!("scroll {delta}"))
                }
            }
        };
    }

    // --- Global tabs ---
    if (NODE_TAB_BASE..NODE_TAB_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_TAB_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.switch_tab(AppTab::from_idx(idx));
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    // --- Global toolbar & sidebar controls ---
    match node_id {
        NODE_BTN_NIC_INFO => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, PendingIo::NicInfo),
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_BTN_COPY => {
            return match action {
                SemanticAction::Invoke => {
                    let report = state.format_clipboard_report();
                    state.status_msg =
                        format!("Prepared report ({} B) for clipboard", report.len());
                    (SemanticOutcome::Ok, PendingIo::CopyReport)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_BTN_SAVE => {
            return match action {
                SemanticAction::Invoke => {
                    state.status_msg = format!("Saving {} targets...", state.targets.len());
                    (SemanticOutcome::Ok, PendingIo::SaveState)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_BTN_ADD_TARGET => {
            return match action {
                SemanticAction::Invoke => {
                    if state.targets.len() >= 16 {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    } else {
                        state.add_custom_target();
                        (SemanticOutcome::Ok, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_BTN_DEL_TARGET => {
            return match action {
                SemanticAction::Invoke => {
                    if state.targets.len() <= 1 {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    } else {
                        state.delete_selected_target();
                        (SemanticOutcome::Ok, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_SIDEBAR_SCROLL => {
            return match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if scroll_sidebar(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            };
        }
        NODE_MODE_BADGE | NODE_TELEMETRY_PANEL | NODE_STATUS => {
            return (SemanticOutcome::Unsupported, PendingIo::None);
        }
        _ => {}
    }

    // --- Global sidebar targets ---
    if (NODE_SIDEBAR_TARGET_BASE..NODE_SIDEBAR_TARGET_BASE + layout::SIDEBAR_VISIBLE_ROWS as u32)
        .contains(&node_id)
    {
        let vis_i = (node_id - NODE_SIDEBAR_TARGET_BASE) as usize;
        let idx = state.sidebar_scroll + vis_i;
        if idx >= state.targets.len() {
            return (SemanticOutcome::NotFound, PendingIo::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_target(idx);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::Scroll(dir) => {
                if scroll_sidebar(state, dir) {
                    (SemanticOutcome::Ok, PendingIo::None)
                } else {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        };
    }

    // --- Tab-scoped nodes ---
    match state.tab {
        AppTab::Latency => handle_latency_act(state, node_id, action),
        AppTab::Scanner => handle_scanner_act(state, node_id, action),
        AppTab::Cidr => handle_cidr_act(state, node_id, action),
        AppTab::Reference => handle_reference_act(state, node_id, action),
    }
}

fn handle_latency_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PendingIo) {
    match node_id {
        NODE_PROBE_PROTO => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_probe_proto();
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_INPUT_PROBE_TARGET => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_field(FocusField::ProbeTarget);
                state.status_msg = String::from("Focused Probe Target input");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_input_value(FocusField::ProbeTarget, text);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_PROBE_RUN => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, PendingIo::ProbeLive),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_PROBE_CLEAR => match action {
            SemanticAction::Invoke => {
                state.clear_probe_samples();
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CHART_SUMMARY => match action {
            SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                let len = state.current_target().samples.len();
                if len == 0 {
                    return (SemanticOutcome::Unsupported, PendingIo::None);
                }
                let cur = state.selected_sample.unwrap_or(len - 1) as i32;
                let next = if dir.eq_ignore_ascii_case("up") || dir.eq_ignore_ascii_case("left") {
                    Some((cur - 1).max(0))
                } else if dir.eq_ignore_ascii_case("down") || dir.eq_ignore_ascii_case("right") {
                    Some((cur + 1).min((len - 1) as i32))
                } else if dir.eq_ignore_ascii_case("top") {
                    Some(0)
                } else if dir.eq_ignore_ascii_case("bottom") {
                    Some((len - 1) as i32)
                } else {
                    parse_adjust_delta(dir, cur, 1, 0, (len - 1) as i32)
                };
                if let Some(n) = next {
                    state.selected_sample = Some(n as usize);
                    let seq = state.current_target().samples[n as usize].seq;
                    state.status_msg = format!("Selected sparkline sample #{seq}");
                    (SemanticOutcome::Ok, PendingIo::None)
                } else {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                }
            }
            SemanticAction::Command(cmd) => handle_app_command(state, cmd),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_PROBE_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_probe_table(state, dir) {
                    (SemanticOutcome::Ok, PendingIo::None)
                } else {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_KPI_AVG | NODE_KPI_MINMAX | NODE_KPI_P95 | NODE_KPI_REACH => {
            (SemanticOutcome::Unsupported, PendingIo::None)
        }
        id if (NODE_PROBE_ROW_BASE..NODE_PROBE_ROW_BASE + layout::PROBE_TABLE_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            let vis_i = (id - NODE_PROBE_ROW_BASE) as usize;
            let len = state.current_target().samples.len();
            let rev_off = state.probe_scroll + vis_i;
            if rev_off >= len {
                return (SemanticOutcome::NotFound, PendingIo::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    let sample_idx = len - 1 - rev_off;
                    state.selected_sample = Some(sample_idx);
                    let seq = state.current_target().samples[sample_idx].seq;
                    state.status_msg = format!("Selected probe sample #{seq}");
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Scroll(dir) => {
                    if scroll_probe_table(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PendingIo::None),
    }
}

fn handle_scanner_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PendingIo) {
    match node_id {
        NODE_INPUT_SCAN_HOST => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_field(FocusField::ScanHost);
                state.status_msg = String::from("Focused Scan Host input");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_input_value(FocusField::ScanHost, text);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_INPUT_SCAN_PORTS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_field(FocusField::ScanPorts);
                state.status_msg = String::from("Focused Scan Ports input");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_input_value(FocusField::ScanPorts, text);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_SCAN_RUN => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, PendingIo::ScanLive),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        id if (NODE_SCAN_PROFILE_BASE..NODE_SCAN_PROFILE_BASE + 4).contains(&id) => {
            let idx = (id - NODE_SCAN_PROFILE_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.apply_scan_profile(idx);
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        id if (NODE_SCAN_FILTER_BASE..NODE_SCAN_FILTER_BASE + 3).contains(&id) => {
            let idx = (id - NODE_SCAN_FILTER_BASE) as usize;
            let target_filter = ScanFilter::from_idx(idx);
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.scan_filter = target_filter;
                    state.scan_selected = 0;
                    state.scan_scroll = 0;
                    let n = state.filtered_scan_indices().len();
                    state.status_msg = format!("Port scan filter updated ({n} rows shown)");
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Toggle => {
                    state.scan_filter = if state.scan_filter == target_filter {
                        ScanFilter::All
                    } else {
                        target_filter
                    };
                    state.scan_selected = 0;
                    state.scan_scroll = 0;
                    let n = state.filtered_scan_indices().len();
                    state.status_msg = format!("Toggled port filter ({n} rows shown)");
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        NODE_SCAN_PROBE_PORT => match action {
            SemanticAction::Invoke => {
                if state.filtered_scan_indices().is_empty() {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                } else {
                    state.jump_probe_selected_scan_port();
                    (SemanticOutcome::Ok, PendingIo::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_SCAN_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_scan_table(state, dir) {
                    (SemanticOutcome::Ok, PendingIo::None)
                } else {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_SCAN_SUMMARY | NODE_SCAN_INSPECTOR => (SemanticOutcome::Unsupported, PendingIo::None),
        id if (NODE_SCAN_ROW_BASE..NODE_SCAN_ROW_BASE + layout::SCAN_TABLE_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            let vis_i = (id - NODE_SCAN_ROW_BASE) as usize;
            let idx = state.scan_scroll + vis_i;
            let filtered = state.filtered_scan_indices();
            let Some(&row_idx) = filtered.get(idx) else {
                return (SemanticOutcome::NotFound, PendingIo::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.scan_selected = idx;
                    let row = &state.current_target().scan_rows[row_idx];
                    state.status_msg = format!(
                        "Selected port {}/TCP ({}) — {}",
                        row.port,
                        row.service,
                        row.state.label()
                    );
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Scroll(dir) => {
                    if scroll_scan_table(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PendingIo::None),
    }
}

fn handle_cidr_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PendingIo) {
    match node_id {
        NODE_INPUT_CIDR => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_field(FocusField::CidrInput);
                state.status_msg = String::from("Focused CIDR Input");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_input_value(FocusField::CidrInput, text);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CIDR_DEC => match action {
            SemanticAction::Invoke => {
                state.adjust_cidr_prefix(-1);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CIDR_INC => match action {
            SemanticAction::Invoke => {
                state.adjust_cidr_prefix(1);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CIDR_PREV => match action {
            SemanticAction::Invoke => {
                state.step_cidr_subnet(-1);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CIDR_NEXT => match action {
            SemanticAction::Invoke => {
                state.step_cidr_subnet(1);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_CIDR_USE_TARGET => match action {
            SemanticAction::Invoke => {
                state.load_target_cidr();
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        id if (NODE_CIDR_PREFIX_BASE..NODE_CIDR_PREFIX_BASE + QUICK_PREFIXES.len() as u32)
            .contains(&id) =>
        {
            let idx = (id - NODE_CIDR_PREFIX_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Some(&p) = QUICK_PREFIXES.get(idx) {
                        state.set_cidr_prefix(p);
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::NotFound, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        id if (NODE_CIDR_PRESET_BASE..NODE_CIDR_PRESET_BASE + CIDR_PRESETS.len() as u32)
            .contains(&id) =>
        {
            let idx = (id - NODE_CIDR_PRESET_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Some(&(_, cidr)) = CIDR_PRESETS.get(idx) {
                        state.load_cidr_string(cidr);
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::NotFound, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        id if (NODE_CIDR_SPLIT_BASE..NODE_CIDR_SPLIT_BASE + 3).contains(&id) => {
            if state.cidr_info.is_none() {
                return (SemanticOutcome::NotFound, PendingIo::None);
            }
            let idx = (id - NODE_CIDR_SPLIT_BASE) as usize;
            let ways = match idx {
                0 => 2,
                1 => 4,
                _ => 8,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.cidr_split_ways = ways;
                    state.cidr_split_scroll = 0;
                    state.dirty = true;
                    state.status_msg = format!("VLSM splitter set to /{ways} subnets");
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Toggle => {
                    state.cidr_split_ways = match state.cidr_split_ways {
                        2 => 4,
                        4 => 8,
                        _ => 2,
                    };
                    state.cidr_split_scroll = 0;
                    state.dirty = true;
                    state.status_msg = format!("VLSM splitter cycled to /{}", state.cidr_split_ways);
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        NODE_CIDR_BITS_SUMMARY => {
            let Some(info) = &state.cidr_info else {
                return (SemanticOutcome::Unsupported, PendingIo::None);
            };
            let cur_p = info.prefix;
            match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    if let Some(next) = parse_prefix_arg(arg, cur_p) {
                        state.set_cidr_prefix(next);
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        NODE_CIDR_SPLIT_SCROLL => {
            if state.cidr_info.is_none() {
                return (SemanticOutcome::NotFound, PendingIo::None);
            }
            match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if scroll_cidr_split(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        NODE_CIDR_LEFT_SUMMARY | NODE_CIDR_RIGHT_SUMMARY => {
            if state.cidr_info.is_none() {
                (SemanticOutcome::NotFound, PendingIo::None)
            } else {
                (SemanticOutcome::Unsupported, PendingIo::None)
            }
        }
        id if (NODE_CIDR_SPLIT_ROW_BASE
            ..NODE_CIDR_SPLIT_ROW_BASE + layout::CIDR_SPLIT_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            let vis_i = (id - NODE_CIDR_SPLIT_ROW_BASE) as usize;
            let idx = state.cidr_split_scroll + vis_i;
            let children = state.cidr_child_subnets();
            let Some(child) = children.get(idx) else {
                return (SemanticOutcome::NotFound, PendingIo::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let s = format!("{}/{}", format_ipv4(child.network), child.prefix);
                    state.load_cidr_string(&s);
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Scroll(dir) => {
                    if scroll_cidr_split(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PendingIo::None),
    }
}

fn handle_reference_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, PendingIo) {
    match node_id {
        NODE_INPUT_REF_SEARCH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_field(FocusField::RefSearch);
                state.status_msg = String::from("Focused Port Reference search");
                (SemanticOutcome::Ok, PendingIo::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_input_value(FocusField::RefSearch, text);
                (SemanticOutcome::Ok, PendingIo::None)
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        id if (NODE_REF_CAT_BASE..NODE_REF_CAT_BASE + 6).contains(&id) => {
            let idx = (id - NODE_REF_CAT_BASE) as usize;
            let target_cat = PortCategory::from_idx(idx);
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.ref_category = target_cat;
                    state.ref_selected = 0;
                    state.ref_scroll = 0;
                    let n = state.filtered_ref_indices().len();
                    state.status_msg = format!("Category '{}': {n} services", target_cat.label());
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Toggle => {
                    state.ref_category = if state.ref_category == target_cat {
                        PortCategory::All
                    } else {
                        target_cat
                    };
                    state.ref_selected = 0;
                    state.ref_scroll = 0;
                    let n = state.filtered_ref_indices().len();
                    state.status_msg =
                        format!("Category '{}': {n} services", state.ref_category.label());
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        NODE_REF_ADD_SCANNER => match action {
            SemanticAction::Invoke => {
                if state.filtered_ref_indices().is_empty() {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                } else {
                    state.add_selected_ref_to_scanner();
                    (SemanticOutcome::Ok, PendingIo::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_REF_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_ref_table(state, dir) {
                    (SemanticOutcome::Ok, PendingIo::None)
                } else {
                    (SemanticOutcome::Unsupported, PendingIo::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, PendingIo::None),
            _ => (SemanticOutcome::Unsupported, PendingIo::None),
        },
        NODE_REF_INSPECTOR => (SemanticOutcome::Unsupported, PendingIo::None),
        id if (NODE_REF_ROW_BASE..NODE_REF_ROW_BASE + layout::REF_TABLE_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            let vis_i = (id - NODE_REF_ROW_BASE) as usize;
            let idx = state.ref_scroll + vis_i;
            let filtered = state.filtered_ref_indices();
            let Some(&tbl_idx) = filtered.get(idx) else {
                return (SemanticOutcome::NotFound, PendingIo::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.ref_selected = idx;
                    let e = SERVICE_TABLE[tbl_idx];
                    state.status_msg =
                        format!("Selected service {}/{} ({})", e.port, e.proto, e.name);
                    (SemanticOutcome::Ok, PendingIo::None)
                }
                SemanticAction::Scroll(dir) => {
                    if scroll_ref_table(state, dir) {
                        (SemanticOutcome::Ok, PendingIo::None)
                    } else {
                        (SemanticOutcome::Unsupported, PendingIo::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, PendingIo::None),
            }
        }
        _ => (SemanticOutcome::NotFound, PendingIo::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::NicSnapshot;
    use crate::layout::{HEIGHT, WIDTH};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role as SemRole,
        SCHEMA_JSON_MAX, ST_FOCUSED, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("bad obj delim {:?} at {}", other, self.i)),
                    }
                }
            }
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("bad arr delim {:?} at {}", other, self.i)),
                    }
                }
            }
            fn str(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            if self.i >= self.b.len() {
                                return Err(String::from("truncated escape"));
                            }
                            if self.b[self.i] == b'u' {
                                self.i += 5;
                            } else {
                                self.i += 1;
                            }
                        }
                        c if c < 0x20 => return Err(format!("control byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let s = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == s {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P { b: s.as_bytes(), i: 0 };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_states() {
        let mut st = AppState::new(None);
        let win_w = WIDTH as i32;
        let win_h = HEIGHT as i32;

        // Tab 0: Default Latency
        let t0 = build_semantic_tree(&st);
        t0.assert_valid_v3(win_w, win_h);
        assert_eq!(t0.find(NID_APP_CTL).unwrap().label, "NetProbe Control");
        assert_eq!(t0.find(NODE_CHART_SUMMARY).unwrap().role, SemRole::Canvas);
        assert_eq!(
            t0.find(NODE_SIDEBAR_TARGET_BASE).unwrap().parent_id,
            NODE_SIDEBAR_SCROLL
        );
        assert_eq!(
            t0.find(NODE_PROBE_ROW_BASE).unwrap().parent_id,
            NODE_PROBE_SCROLL
        );
        assert!(t0.find(NODE_KPI_AVG).unwrap().value.contains("ms"));
        assert!(t0.find(NODE_STATUS).unwrap().value.contains("Ready"));
        assert_ne!(t0.find(NODE_TAB_BASE).unwrap().states & ST_SELECTED, 0);

        // Tab 1: Port Scanner (default + Open filter + empty filter)
        st.switch_tab(AppTab::Scanner);
        let t1 = build_semantic_tree(&st);
        t1.assert_valid_v3(win_w, win_h);
        assert_eq!(
            t1.find(NODE_SCAN_ROW_BASE).unwrap().parent_id,
            NODE_SCAN_SCROLL
        );
        assert!(t1.find(NODE_SCAN_SUMMARY).unwrap().value.contains("open"));
        assert!(t1.find(NODE_SCAN_INSPECTOR).unwrap().value.contains("22/TCP"));

        // Tab 2: CIDR Calculator (valid + invalid error state)
        st.switch_tab(AppTab::Cidr);
        let t2 = build_semantic_tree(&st);
        t2.assert_valid_v3(win_w, win_h);
        assert_eq!(t2.find(NODE_CIDR_BITS_SUMMARY).unwrap().role, SemRole::Slider);
        assert_eq!(
            t2.find(NODE_CIDR_SPLIT_ROW_BASE).unwrap().parent_id,
            NODE_CIDR_SPLIT_SCROLL
        );
        assert!(t2.find(NODE_CIDR_LEFT_SUMMARY).unwrap().value.contains("192.168.10.0"));
        assert!(t2.find(NODE_CIDR_RIGHT_SUMMARY).unwrap().value.contains("254 usable"));

        st.set_input_value(FocusField::CidrInput, "999.999.999.999/99");
        let t2_err = build_semantic_tree(&st);
        t2_err.assert_valid_v3(win_w, win_h);
        assert!(t2_err.find(NODE_CIDR_BITS_SUMMARY).unwrap().value.contains("Invalid"));

        // Tab 3: Port Reference (all + filtered + no matches + live NIC)
        st.switch_tab(AppTab::Reference);
        st.nic = Some(NicSnapshot {
            ip: [10, 0, 2, 15],
            mask: [255, 255, 255, 0],
            gw: [10, 0, 2, 2],
            dns: [10, 0, 2, 3],
            mac: [0x52, 0x54, 0x00, 0x12, 0x34, 0x56],
        });
        let t3 = build_semantic_tree(&st);
        t3.assert_valid_v3(win_w, win_h);
        assert_eq!(t3.find(NODE_REF_ROW_BASE).unwrap().parent_id, NODE_REF_SCROLL);
        assert!(t3.find(NODE_TELEMETRY_PANEL).unwrap().value.contains("10.0.2.15/24"));
        assert_eq!(t3.find(NODE_MODE_BADGE).unwrap().value, "LIVE");

        st.set_input_value(FocusField::RefSearch, "zzzz-no-match");
        let t3_empty = build_semantic_tree(&st);
        t3_empty.assert_valid_v3(win_w, win_h);
        assert_eq!(
            t3_empty.find(NODE_REF_INSPECTOR).unwrap().value,
            "No matching services"
        );
    }

    #[test]
    fn semantic_act_handles_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = AppState::new(None);
        let fp_initial = build_semantic_tree(&st).fingerprint();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab node (CIDR inc while on Latency tab) -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CIDR_INC, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Unsupported action on read-only node -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );

        // Toggle protocol on Tab 0 (HTTPS -> TCP)
        assert_eq!(st.probe_proto, ProbeProto::Https);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PROBE_PROTO, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.probe_proto, ProbeProto::Tcp);

        // Focus & SetValue on ProbeTarget
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_PROBE_TARGET, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusField::ProbeTarget);
        assert_ne!(
            build_semantic_tree(&st)
                .find(NODE_INPUT_PROBE_TARGET)
                .unwrap()
                .states
                & ST_FOCUSED,
            0
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_PROBE_TARGET,
                SemanticAction::SetValue("https://cloudflare.com/")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.probe_input, "https://cloudflare.com/");
        assert_eq!(st.probe_proto, ProbeProto::Https);

        // Select sidebar target #2 (1.1.1.1 DNS)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SIDEBAR_TARGET_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_target, 1);
        assert_ne!(build_semantic_tree(&st).fingerprint(), fp_initial);

        // Switch to Tab 2 (CIDR) via Invoke
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Cidr);

        // SetValue on CIDR input immediately recomputes subnet tree
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_INPUT_CIDR,
                SemanticAction::SetValue("10.0.2.15/24")
            ),
            SemanticOutcome::Ok
        );
        let cidr_tree = build_semantic_tree(&st);
        cidr_tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(cidr_tree.find(NODE_CIDR_LEFT_SUMMARY).unwrap().value.contains("10.0.2.0"));

        // Adjust CIDR Prefix slider directly
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CIDR_BITS_SUMMARY, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_info.as_ref().unwrap().prefix, 26);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CIDR_BITS_SUMMARY, SemanticAction::SetValue("/24")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_info.as_ref().unwrap().prefix, 24);

        // Invoke VLSM child row #2 (10.0.2.64/26)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CIDR_SPLIT_ROW_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_input, "10.0.2.64/26");

        // Switch to Tab 3 (Reference), SetValue search, Select row, Invoke Add to Scanner
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INPUT_REF_SEARCH, SemanticAction::SetValue("redis")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filtered_ref_indices().len(), 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_REF_ADD_SCANNER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Scanner);
        assert!(st.scan_ports.contains("6379"));

        // Toggle Open filter on Scanner tab
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SCAN_FILTER_BASE + 1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scan_filter, ScanFilter::OpenOnly);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SCAN_FILTER_BASE + 1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scan_filter, ScanFilter::All);

        // Verify IO-triggering buttons return expected PendingIo
        assert_eq!(
            handle_semantic_act_with_io(&mut st, NODE_SCAN_RUN, SemanticAction::Invoke),
            (SemanticOutcome::Ok, PendingIo::ScanLive)
        );
        assert_eq!(
            handle_semantic_act_with_io(&mut st, NODE_BTN_SAVE, SemanticAction::Invoke),
            (SemanticOutcome::Ok, PendingIo::SaveState)
        );
        assert_eq!(
            handle_semantic_act_with_io(&mut st, NODE_BTN_COPY, SemanticAction::Invoke),
            (SemanticOutcome::Ok, PendingIo::CopyReport)
        );
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = AppState::new(None);

        // Ping / HTTP / DNS / Scan / CIDR / Ref / NIC commands + SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act_with_io(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("ping 1.1.1.1:443")
            ),
            (SemanticOutcome::Ok, PendingIo::ProbeLive)
        );
        assert_eq!(st.probe_proto, ProbeProto::Tcp);
        assert_eq!(st.probe_input, "1.1.1.1:443");

        assert_eq!(
            handle_semantic_act_with_io(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("http https://example.org/")
            ),
            (SemanticOutcome::Ok, PendingIo::ProbeLive)
        );
        assert_eq!(st.probe_proto, ProbeProto::Https);
        assert_eq!(st.probe_input, "https://example.org/");

        assert_eq!(
            handle_semantic_act_with_io(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("dns example.com")
            ),
            (SemanticOutcome::Ok, PendingIo::ProbeLive)
        );

        assert_eq!(
            handle_semantic_act_with_io(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("scan.run host=10.0.2.2 ports=22,80,443")
            ),
            (SemanticOutcome::Ok, PendingIo::ScanLive)
        );
        assert_eq!(st.tab, AppTab::Scanner);
        assert_eq!(st.scan_host, "10.0.2.2");
        assert_eq!(st.scan_ports, "22,80,443");

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("cidr.set 172.16.0.1/20")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Cidr);
        assert_eq!(st.cidr_info.as_ref().unwrap().prefix, 20);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_info.as_ref().unwrap().prefix, 24);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("cidr.split 8")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_split_ways, 8);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CIDR_SPLIT_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cidr_split_scroll, 1);

        // Reference scroll + search
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab reference")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_REF_SCROLL, SemanticAction::Scroll("page_down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.ref_scroll, 6);

        // Latency sparkline canvas scroll & probe table scroll
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab latency")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PROBE_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.probe_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHART_SUMMARY, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_sample, Some(0));

        // nic, help, schema, status
        assert_eq!(
            handle_semantic_act_with_io(&mut st, NID_APP_CTL, SemanticAction::Command("nic")),
            (SemanticOutcome::Ok, PendingIo::NicInfo)
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        // Bad commands return Unsupported cleanly
        for bad in ["", "unknown", "tab nope", "cidr.split 3", "scan.profile 9", "ref.category xyz"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = AppState::new(None);
        let tree = build_semantic_tree(&st);
        let mut logger = SemanticLogger::new("netprobe");

        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("cidr.set 10.10.0.1/16")),
            &mut logger,
            500,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.tab, AppTab::Cidr);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "NetProbe Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let st = AppState::new(None);
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"netprobe\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }

    #[test]
    fn semantic_node_labels_are_unique_within_each_tab() {
        let mut st = AppState::new(None);
        for tab_i in 0..4 {
            st.switch_tab(AppTab::from_idx(tab_i));
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
            let mut seen: alloc::vec::Vec<&str> = alloc::vec::Vec::new();
            for n in tree.nodes() {
                assert!(
                    !seen.contains(&n.label.as_str()),
                    "duplicate semantic label '{}' on tab {}",
                    n.label,
                    tab_i
                );
                seen.push(n.label.as_str());
            }
        }
    }
}
