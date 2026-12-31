//! NetProbe — Native FreeModOS `uitk` Network Diagnostics Suite
//! TCP port scanner, HTTP/TCP latency sparkline, IPv4 CIDR subnet calculator, and IANA port reference.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;

#[cfg(target_os = "none")]
mod net_probe;
#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{clipboard, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        format_ipv4, parse_port_spec, AppState, AppTab, FocusField, PortCategory, ScanFilter,
        CIDR_PRESETS, QUICK_PREFIXES,
    };
    use crate::layout::{self, HitTarget, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::semantic::{self, PendingIo};
    use crate::{net_probe, storage, ui};

    const VK_F5: u16 = 0x74;

    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct Runtime {
        state: AppState,
        hover: Option<HitTarget>,
        pressed: Option<HitTarget>,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl Runtime {
        fn new(win: &ShmWindow) -> Self {
            let loaded = storage::load_config();
            let loaded_ok = loaded.is_some();
            let mut state = AppState::new(loaded.as_deref());
            if loaded_ok {
                state.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "load",
                    "/home/.appdata/netprobe/state.cfg",
                    &format!("{} targets", state.targets.len()),
                );
            }
            Self {
                state,
                hover: None,
                pressed: None,
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
                last_win_pos: (win.x, win.y),
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.state.sem_log.record(
                now_ms(),
                0,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "netprobe",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn sync_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, &self.font, win.active, &self.state, self.hover);
            drop(surf);
            let _ = client.commit_full(win);
            self.sync_semantic(client, win);
        }

        fn persist_if_dirty_silent(&mut self, actor: LogActor) {
            if !self.state.dirty {
                return;
            }
            let cfg = self.state.serialize_state();
            let ts = now_ms();
            match storage::save_config(&cfg) {
                Ok(bytes) => {
                    self.state.dirty = false;
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "save",
                        "/home/.appdata/netprobe/state.cfg",
                        &format!("{bytes} B"),
                    );
                }
                Err(e) => {
                    self.state.sem_log.log_error(
                        ts,
                        semantic::NODE_BTN_SAVE,
                        "save",
                        "/home/.appdata/netprobe/state.cfg",
                        e,
                    );
                }
            }
        }

        fn current_hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let sb_vis = self.state.targets.len().saturating_sub(self.state.sidebar_scroll);
            let samples_len = self.state.current_target().samples.len();
            let chart_bars = samples_len.min(layout::CHART_MAX_BARS);
            let probe_vis = samples_len.saturating_sub(self.state.probe_scroll);
            let scan_vis = self
                .state
                .filtered_scan_indices()
                .len()
                .saturating_sub(self.state.scan_scroll);
            let cidr_vis = self
                .state
                .cidr_child_subnets()
                .len()
                .saturating_sub(self.state.cidr_split_scroll);
            let ref_vis = self
                .state
                .filtered_ref_indices()
                .len()
                .saturating_sub(self.state.ref_scroll);

            layout::hit_test(
                x,
                y,
                self.state.tab.to_idx(),
                sb_vis,
                chart_bars,
                probe_vis,
                scan_vis,
                cidr_vis,
                ref_vis,
            )
        }

        fn save_now(&mut self, actor: LogActor) {
            let cfg = self.state.serialize_state();
            let ts = now_ms();
            match storage::save_config(&cfg) {
                Ok(bytes) => {
                    self.state.dirty = false;
                    self.state.status_msg = format!(
                        "Saved {} targets ({bytes} B) to /home/.appdata/netprobe/state.cfg",
                        self.state.targets.len()
                    );
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "save",
                        "/home/.appdata/netprobe/state.cfg",
                        &format!("{} targets ({bytes} B)", self.state.targets.len()),
                    );
                }
                Err(e) => {
                    self.state.status_msg = format!("Save failed: {e}");
                    self.state.sem_log.log_error(
                        ts,
                        semantic::NODE_BTN_SAVE,
                        "save",
                        "/home/.appdata/netprobe/state.cfg",
                        e,
                    );
                }
            }
        }

        fn copy_report(&mut self) {
            let report = self.state.format_clipboard_report();
            match clipboard::fs_set(clipboard::CF_UTF8, report.as_bytes()) {
                Ok(()) => {
                    self.state.status_msg =
                        format!("Copied report ({} B) to clipboard", report.len());
                }
                Err(_) => {
                    self.state.status_msg = String::from("Clipboard unavailable");
                    self.state.sem_log.log_error(
                        now_ms(),
                        semantic::NODE_BTN_COPY,
                        "copy",
                        "clipboard",
                        "unavailable",
                    );
                }
            }
        }

        fn paste_into_focus(&mut self) -> bool {
            if self.state.focus == FocusField::None {
                return false;
            }
            let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) else {
                return false;
            };
            let text = String::from_utf8_lossy(&bytes);
            let changed = self.state.insert_str(&text);
            if changed {
                self.state.sem_log.log_human(
                    now_ms(),
                    semantic::NID_APP_CTL,
                    "paste",
                    "input",
                    &format!("{} B", text.len()),
                );
            }
            changed
        }

        fn run_live_nic_info(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            self.state.busy_label = Some(String::from("Querying FreeModOS NIC / DHCP status..."));
            self.draw(client, win);

            let res = net_probe::probe_nic_status();
            let ts = now_ms();
            match res {
                Ok(nic) => {
                    let cidr = nic.cidr_string();
                    let gw = format_ipv4(nic.gw);
                    let mac = nic.mac_string();
                    self.state.nic = Some(nic);
                    self.state.load_cidr_string(&cidr);
                    self.state.status_msg = format!("NIC live: {cidr}  GW {gw}  MAC {mac}");
                    self.state
                        .sem_log
                        .log_net(ts, "nic.info", &cidr, &format!("gw={gw}"));
                }
                Err(e) => {
                    self.state.status_msg = format!("NIC query failed (offline?): {e}");
                    self.state
                        .sem_log
                        .log_error(ts, semantic::NODE_BTN_NIC_INFO, "nic.info", "nic", e);
                }
            }
            self.state.busy_label = None;
        }

        fn run_live_latency_probe(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let target = self.state.probe_input.clone();
            let proto = self.state.probe_proto;
            self.state.busy_label = Some(format!(
                "Running live {} probe to {} (5s max)...",
                proto.as_str(),
                target
            ));
            self.draw(client, win);

            let sample = net_probe::run_live_probe(&target, proto);
            let ts = now_ms();
            if sample.ok {
                self.state.sem_log.log_net(
                    ts,
                    "probe.run",
                    &target,
                    &format!(
                        "{} {} ({}ms)",
                        proto.as_str(),
                        sample.status_label,
                        sample.total_ms
                    ),
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    semantic::NODE_PROBE_RUN,
                    "probe.run",
                    &target,
                    &sample.status_label,
                );
            }
            self.state.busy_label = None;
            self.state.record_probe_sample(sample);
        }

        fn run_live_port_scan(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let ports = match parse_port_spec(&self.state.scan_ports, 64) {
                Ok(p) => p,
                Err(e) => {
                    self.state.status_msg = format!("Invalid port spec: {e}");
                    self.state.sem_log.log_error(
                        now_ms(),
                        semantic::NODE_SCAN_RUN,
                        "scan.run",
                        &self.state.scan_ports,
                        e,
                    );
                    return;
                }
            };
            let host = self.state.scan_host.clone();
            self.state.busy_label = Some(format!(
                "Scanning {} ({} ports, 5s max budget)...",
                host,
                ports.len().min(16)
            ));
            self.draw(client, win);

            let (ip, rows, summary) = net_probe::run_live_port_scan(&host, &ports);
            let ts = now_ms();
            self.state.busy_label = None;
            if rows.is_empty() {
                self.state.status_msg = format!("Port scan failed: {summary}");
                self.state
                    .sem_log
                    .log_error(ts, semantic::NODE_SCAN_RUN, "scan.run", &host, summary);
            } else {
                let open_n = rows
                    .iter()
                    .filter(|r| r.state == crate::engine::PortState::Open)
                    .count();
                self.state.sem_log.log_net(
                    ts,
                    "scan.run",
                    &host,
                    &format!("{open_n}/{} open ({summary})", rows.len()),
                );
                self.state.record_scan_results(ip, rows, summary);
            }
        }

        fn handle_click(
            &mut self,
            target: HitTarget,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) {
            let ts = now_ms();
            match target {
                HitTarget::Tab(i) => {
                    let tab = AppTab::from_idx(i);
                    self.state.switch_tab(tab);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_TAB_BASE + i as u32,
                        "select",
                        tab.label(),
                        "click",
                    );
                }
                HitTarget::NicInfo => {
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NODE_BTN_NIC_INFO, "invoke", "NIC Info", "click");
                    self.run_live_nic_info(client, win);
                }
                HitTarget::CopyReport => {
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NODE_BTN_COPY, "invoke", "Copy Report", "click");
                    self.copy_report();
                }
                HitTarget::SaveState => {
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NODE_BTN_SAVE, "invoke", "Save Config", "click");
                    self.save_now(LogActor::Human);
                }
                HitTarget::SidebarTarget(vis_i) => {
                    let idx = self.state.sidebar_scroll + vis_i;
                    self.state.select_target(idx);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SIDEBAR_TARGET_BASE + vis_i as u32,
                        "select",
                        "Target",
                        &format!("idx={idx}"),
                    );
                }
                HitTarget::AddTarget => {
                    self.state.add_custom_target();
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NODE_BTN_ADD_TARGET, "invoke", "Add Target", "click");
                }
                HitTarget::DeleteTarget => {
                    self.state.delete_selected_target();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_BTN_DEL_TARGET,
                        "invoke",
                        "Remove Target",
                        "click",
                    );
                }

                // Tab 0
                HitTarget::ProbeCycleProto => {
                    self.state.cycle_probe_proto();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_PROBE_PROTO,
                        "toggle",
                        "Protocol",
                        self.state.probe_proto.as_str(),
                    );
                }
                HitTarget::ProbeTargetInput => {
                    self.state.focus_field(FocusField::ProbeTarget);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_PROBE_TARGET,
                        "focus",
                        "Probe Target",
                        "click",
                    );
                }
                HitTarget::ProbeRunLive => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_PROBE_RUN,
                        "invoke",
                        "Probe Live",
                        &self.state.probe_input,
                    );
                    self.run_live_latency_probe(client, win);
                }
                HitTarget::ProbeClear => {
                    self.state.clear_probe_samples();
                    self.state
                        .sem_log
                        .log_human(ts, semantic::NODE_PROBE_CLEAR, "invoke", "Clear Trace", "click");
                }
                HitTarget::ChartSample(bar_i) => {
                    let len = self.state.current_target().samples.len();
                    let wstart = len.saturating_sub(layout::CHART_MAX_BARS);
                    let idx = wstart + bar_i;
                    if idx < len {
                        self.state.selected_sample = Some(idx);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_CHART_SUMMARY,
                            "select",
                            "Sparkline",
                            &format!("sample={idx}"),
                        );
                    }
                }
                HitTarget::ProbeRow(vis_i) => {
                    let len = self.state.current_target().samples.len();
                    let rev_off = self.state.probe_scroll + vis_i;
                    if rev_off < len {
                        self.state.selected_sample = Some(len - 1 - rev_off);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_PROBE_ROW_BASE + vis_i as u32,
                            "select",
                            "Probe Row",
                            &format!("row={rev_off}"),
                        );
                    }
                }

                // Tab 1
                HitTarget::ScanHostInput => {
                    self.state.focus_field(FocusField::ScanHost);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SCAN_HOST,
                        "focus",
                        "Scan Host",
                        "click",
                    );
                }
                HitTarget::ScanPortsInput => {
                    self.state.focus_field(FocusField::ScanPorts);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SCAN_PORTS,
                        "focus",
                        "Scan Ports",
                        "click",
                    );
                }
                HitTarget::ScanRunLive => {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SCAN_RUN,
                        "invoke",
                        "Scan Live",
                        &self.state.scan_host,
                    );
                    self.run_live_port_scan(client, win);
                }
                HitTarget::ScanProfile(i) => {
                    self.state.apply_scan_profile(i);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SCAN_PROFILE_BASE + i as u32,
                        "select",
                        "Scan Profile",
                        &format!("idx={i}"),
                    );
                }
                HitTarget::ScanFilter(i) => {
                    self.state.scan_filter = ScanFilter::from_idx(i);
                    self.state.scan_selected = 0;
                    self.state.scan_scroll = 0;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SCAN_FILTER_BASE + i as u32,
                        "select",
                        "Scan Filter",
                        &format!("idx={i}"),
                    );
                }
                HitTarget::ScanRow(vis_i) => {
                    let idx = self.state.scan_scroll + vis_i;
                    if idx < self.state.filtered_scan_indices().len() {
                        self.state.scan_selected = idx;
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_SCAN_ROW_BASE + vis_i as u32,
                            "select",
                            "Scan Row",
                            &format!("idx={idx}"),
                        );
                    }
                }
                HitTarget::ScanProbeSelected => {
                    self.state.jump_probe_selected_scan_port();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SCAN_PROBE_PORT,
                        "invoke",
                        "Probe Selected Port",
                        "click",
                    );
                }

                // Tab 2
                HitTarget::CidrInput => {
                    self.state.focus_field(FocusField::CidrInput);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_CIDR,
                        "focus",
                        "CIDR Input",
                        "click",
                    );
                }
                HitTarget::CidrPrefixDec => {
                    self.state.adjust_cidr_prefix(-1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_DEC,
                        "adjust",
                        "CIDR Prefix",
                        "-1",
                    );
                }
                HitTarget::CidrPrefixInc => {
                    self.state.adjust_cidr_prefix(1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_INC,
                        "adjust",
                        "CIDR Prefix",
                        "+1",
                    );
                }
                HitTarget::CidrPrevNet => {
                    self.state.step_cidr_subnet(-1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_PREV,
                        "invoke",
                        "Previous Subnet",
                        "click",
                    );
                }
                HitTarget::CidrNextNet => {
                    self.state.step_cidr_subnet(1);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_NEXT,
                        "invoke",
                        "Next Subnet",
                        "click",
                    );
                }
                HitTarget::CidrUseTarget => {
                    self.state.load_target_cidr();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_USE_TARGET,
                        "invoke",
                        "Use Target IP",
                        "click",
                    );
                }
                HitTarget::CidrQuickPrefix(i) => {
                    if let Some(&p) = QUICK_PREFIXES.get(i) {
                        self.state.set_cidr_prefix(p);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_CIDR_PREFIX_BASE + i as u32,
                            "select",
                            "CIDR Prefix",
                            &format!("/{p}"),
                        );
                    }
                }
                HitTarget::CidrPreset(i) => {
                    if let Some(&(name, cidr)) = CIDR_PRESETS.get(i) {
                        self.state.load_cidr_string(cidr);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_CIDR_PRESET_BASE + i as u32,
                            "select",
                            name,
                            cidr,
                        );
                    }
                }
                HitTarget::CidrSplitWays(i) => {
                    self.state.cidr_split_ways = match i {
                        0 => 2,
                        1 => 4,
                        _ => 8,
                    };
                    self.state.cidr_split_scroll = 0;
                    self.state.dirty = true;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_CIDR_SPLIT_BASE + i as u32,
                        "select",
                        "VLSM Split",
                        &format!("/{}", self.state.cidr_split_ways),
                    );
                }
                HitTarget::CidrSplitRow(vis_i) => {
                    let idx = self.state.cidr_split_scroll + vis_i;
                    let children = self.state.cidr_child_subnets();
                    if let Some(child) = children.get(idx) {
                        let s = format!("{}/{}", format_ipv4(child.network), child.prefix);
                        self.state.load_cidr_string(&s);
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_CIDR_SPLIT_ROW_BASE + vis_i as u32,
                            "invoke",
                            "VLSM Drill",
                            &s,
                        );
                    }
                }

                // Tab 3
                HitTarget::RefSearchInput => {
                    self.state.focus_field(FocusField::RefSearch);
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_REF_SEARCH,
                        "focus",
                        "Reference Search",
                        "click",
                    );
                }
                HitTarget::RefCategory(i) => {
                    let cat = PortCategory::from_idx(i);
                    self.state.ref_category = cat;
                    self.state.ref_selected = 0;
                    self.state.ref_scroll = 0;
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_REF_CAT_BASE + i as u32,
                        "select",
                        "Ref Category",
                        cat.label(),
                    );
                }
                HitTarget::RefRow(vis_i) => {
                    let idx = self.state.ref_scroll + vis_i;
                    if idx < self.state.filtered_ref_indices().len() {
                        self.state.ref_selected = idx;
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_REF_ROW_BASE + vis_i as u32,
                            "select",
                            "Ref Service",
                            &format!("idx={idx}"),
                        );
                    }
                }
                HitTarget::RefAddToScanner => {
                    self.state.add_selected_ref_to_scanner();
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_REF_ADD_SCANNER,
                        "invoke",
                        "Add to Scanner",
                        "click",
                    );
                }
            }
        }

        fn handle_wheel(&mut self, x: i32, y: i32, delta: i32) -> bool {
            let step: isize = if delta > 0 { -1 } else if delta < 0 { 1 } else { 0 };
            if step == 0 {
                return false;
            }
            let ts = now_ms();
            if layout::SIDEBAR_RECT.contains_point(x, y) {
                let max_s = self
                    .state
                    .targets
                    .len()
                    .saturating_sub(layout::SIDEBAR_VISIBLE_ROWS);
                let next = (self.state.sidebar_scroll as isize + step).clamp(0, max_s as isize) as usize;
                let changed = next != self.state.sidebar_scroll;
                self.state.sidebar_scroll = next;
                if changed {
                    self.state.sem_log.log_human(
                        ts,
                        semantic::NODE_SIDEBAR_SCROLL,
                        "scroll",
                        "Watchlist Targets",
                        &format!("offset={next}"),
                    );
                }
                return changed;
            }
            match self.state.tab {
                AppTab::Latency => {
                    let max_s = self
                        .state
                        .current_target()
                        .samples
                        .len()
                        .saturating_sub(layout::PROBE_TABLE_VISIBLE_ROWS);
                    let next = (self.state.probe_scroll as isize + step).clamp(0, max_s as isize) as usize;
                    let changed = next != self.state.probe_scroll;
                    self.state.probe_scroll = next;
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_PROBE_SCROLL,
                            "scroll",
                            "Probe Samples Table",
                            &format!("offset={next}"),
                        );
                    }
                    changed
                }
                AppTab::Scanner => {
                    let max_s = self
                        .state
                        .filtered_scan_indices()
                        .len()
                        .saturating_sub(layout::SCAN_TABLE_VISIBLE_ROWS);
                    let next = (self.state.scan_scroll as isize + step).clamp(0, max_s as isize) as usize;
                    let changed = next != self.state.scan_scroll;
                    self.state.scan_scroll = next;
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_SCAN_SCROLL,
                            "scroll",
                            "Port Scan Table",
                            &format!("offset={next}"),
                        );
                    }
                    changed
                }
                AppTab::Cidr => {
                    let max_s = self
                        .state
                        .cidr_child_subnets()
                        .len()
                        .saturating_sub(layout::CIDR_SPLIT_VISIBLE_ROWS);
                    let next = (self.state.cidr_split_scroll as isize + step).clamp(0, max_s as isize) as usize;
                    let changed = next != self.state.cidr_split_scroll;
                    self.state.cidr_split_scroll = next;
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_CIDR_SPLIT_SCROLL,
                            "scroll",
                            "VLSM Subnets List",
                            &format!("offset={next}"),
                        );
                    }
                    changed
                }
                AppTab::Reference => {
                    let max_s = self
                        .state
                        .filtered_ref_indices()
                        .len()
                        .saturating_sub(layout::REF_TABLE_VISIBLE_ROWS);
                    let next = (self.state.ref_scroll as isize + step).clamp(0, max_s as isize) as usize;
                    let changed = next != self.state.ref_scroll;
                    self.state.ref_scroll = next;
                    if changed {
                        self.state.sem_log.log_human(
                            ts,
                            semantic::NODE_REF_SCROLL,
                            "scroll",
                            "Service Directory Table",
                            &format!("offset={next}"),
                        );
                    }
                    changed
                }
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
        ) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if alt {
                match vk {
                    0x31..=0x34 => {
                        let idx = (vk - 0x31) as usize;
                        let tab = AppTab::from_idx(idx);
                        self.state.switch_tab(tab);
                        self.state.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_TAB_BASE + idx as u32,
                            "shortcut",
                            tab.label(),
                            "alt+num",
                        );
                        return true;
                    }
                    _ => return false,
                }
            }

            if ctrl {
                let ts = now_ms();
                match vk {
                    0x53 => {
                        self.state.sem_log.log_human(ts, semantic::NODE_BTN_SAVE, "shortcut", "ctrl+s", "save");
                        self.save_now(LogActor::Human);
                        return true;
                    }
                    0x43 => {
                        self.state.sem_log.log_human(ts, semantic::NODE_BTN_COPY, "shortcut", "ctrl+c", "copy");
                        self.copy_report();
                        return true;
                    }
                    0x46 | 0x4C => {
                        self.state.focus_primary_input();
                        self.state.sem_log.log_human(ts, semantic::NID_APP_CTL, "shortcut", "focus", "primary input");
                        return true;
                    }
                    0x55 => return self.state.clear_focused_input(),
                    0x56 => return self.paste_into_focus(),
                    VK_TAB => {
                        let cur = self.state.tab.to_idx();
                        let next = if shift { (cur + 3) % 4 } else { (cur + 1) % 4 };
                        self.state.switch_tab(AppTab::from_idx(next));
                        self.state.sem_log.log_human(ts, semantic::NODE_TAB_BASE + next as u32, "shortcut", "ctrl+tab", "switch tab");
                        return true;
                    }
                    _ => return false,
                }
            }

            if vk == VK_ESCAPE {
                if self.state.focus != FocusField::None {
                    self.state.focus = FocusField::None;
                    self.state.status_msg = String::from("Input unfocused");
                    return true;
                }
                if self.state.tab == AppTab::Reference
                    && (!self.state.ref_search.is_empty()
                        || self.state.ref_category != PortCategory::All)
                {
                    self.state.ref_search.clear();
                    self.state.ref_category = PortCategory::All;
                    self.state.ref_selected = 0;
                    self.state.ref_scroll = 0;
                    self.state.status_msg = String::from("Cleared Port Reference search & filter");
                    return true;
                }
                return false;
            }

            if vk == VK_F5 {
                let ts = now_ms();
                match self.state.tab {
                    AppTab::Latency => {
                        self.state.sem_log.log_human(ts, semantic::NODE_PROBE_RUN, "shortcut", "f5", "probe");
                        self.run_live_latency_probe(client, win);
                    }
                    AppTab::Scanner => {
                        self.state.sem_log.log_human(ts, semantic::NODE_SCAN_RUN, "shortcut", "f5", "scan");
                        self.run_live_port_scan(client, win);
                    }
                    AppTab::Cidr => {
                        self.state.recalc_cidr();
                        self.state.sem_log.log_human(ts, semantic::NODE_INPUT_CIDR, "shortcut", "f5", "recalc");
                    }
                    AppTab::Reference => {}
                }
                return true;
            }

            if self.state.focus != FocusField::None {
                match vk {
                    VK_BACK => {
                        let changed = self.state.backspace();
                        if changed {
                            self.state.sem_log.log_human(now_ms(), semantic::NID_APP_CTL, "edit", "input", "backspace");
                        }
                        return changed;
                    }
                    VK_DELETE => return self.state.delete_char(),
                    VK_LEFT => return self.state.move_cursor(-1),
                    VK_RIGHT => return self.state.move_cursor(1),
                    VK_HOME => return self.state.move_cursor_home(),
                    VK_END => return self.state.move_cursor_end(),
                    VK_TAB => {
                        self.state.cycle_focus(shift);
                        return true;
                    }
                    VK_RETURN => {
                        match self.state.focus {
                            FocusField::ProbeTarget => {
                                self.state.focus = FocusField::None;
                                self.run_live_latency_probe(client, win);
                            }
                            FocusField::ScanHost | FocusField::ScanPorts => {
                                self.state.focus = FocusField::None;
                                self.run_live_port_scan(client, win);
                            }
                            FocusField::CidrInput => {
                                self.state.recalc_cidr();
                                self.state.focus = FocusField::None;
                            }
                            FocusField::RefSearch => {
                                self.state.focus = FocusField::None;
                            }
                            FocusField::None => {}
                        }
                        return true;
                    }
                    _ => {
                        if let Some(ch) = vk_to_ascii(vk, mods) {
                            let changed = self.state.insert_ascii(ch);
                            if changed {
                                self.state.sem_log.log_human(now_ms(), semantic::NID_APP_CTL, "type", "input", "char");
                            }
                            return changed;
                        }
                        return false;
                    }
                }
            }

            // Navigation shortcuts when no text box is focused
            match vk {
                0x31..=0x34 => {
                    self.state.switch_tab(AppTab::from_idx((vk - 0x31) as usize));
                    return true;
                }
                VK_TAB => {
                    self.state.cycle_focus(shift);
                    return true;
                }
                VK_RETURN => {
                    match self.state.tab {
                        AppTab::Latency => self.state.focus_primary_input(),
                        AppTab::Scanner => self.state.jump_probe_selected_scan_port(),
                        AppTab::Cidr => {
                            let children = self.state.cidr_child_subnets();
                            if let Some(child) = children.get(self.state.cidr_split_scroll) {
                                let s = format!("{}/{}", format_ipv4(child.network), child.prefix);
                                self.state.load_cidr_string(&s);
                            }
                        }
                        AppTab::Reference => self.state.add_selected_ref_to_scanner(),
                    }
                    return true;
                }
                VK_UP => {
                    match self.state.tab {
                        AppTab::Scanner => {
                            if self.state.scan_selected > 0 {
                                self.state.scan_selected -= 1;
                                if self.state.scan_selected < self.state.scan_scroll {
                                    self.state.scan_scroll = self.state.scan_selected;
                                }
                                return true;
                            }
                        }
                        AppTab::Reference => {
                            if self.state.ref_selected > 0 {
                                self.state.ref_selected -= 1;
                                if self.state.ref_selected < self.state.ref_scroll {
                                    self.state.ref_scroll = self.state.ref_selected;
                                }
                                return true;
                            }
                        }
                        AppTab::Cidr => {
                            self.state.adjust_cidr_prefix(1);
                            return true;
                        }
                        AppTab::Latency => {
                            if self.state.selected_target > 0 {
                                self.state.select_target(self.state.selected_target - 1);
                                return true;
                            }
                        }
                    }
                    return false;
                }
                VK_DOWN => {
                    match self.state.tab {
                        AppTab::Scanner => {
                            let n = self.state.filtered_scan_indices().len();
                            if self.state.scan_selected + 1 < n {
                                self.state.scan_selected += 1;
                                if self.state.scan_selected
                                    >= self.state.scan_scroll + layout::SCAN_TABLE_VISIBLE_ROWS
                                {
                                    self.state.scan_scroll =
                                        self.state.scan_selected + 1 - layout::SCAN_TABLE_VISIBLE_ROWS;
                                }
                                return true;
                            }
                        }
                        AppTab::Reference => {
                            let n = self.state.filtered_ref_indices().len();
                            if self.state.ref_selected + 1 < n {
                                self.state.ref_selected += 1;
                                if self.state.ref_selected
                                    >= self.state.ref_scroll + layout::REF_TABLE_VISIBLE_ROWS
                                {
                                    self.state.ref_scroll =
                                        self.state.ref_selected + 1 - layout::REF_TABLE_VISIBLE_ROWS;
                                }
                                return true;
                            }
                        }
                        AppTab::Cidr => {
                            self.state.adjust_cidr_prefix(-1);
                            return true;
                        }
                        AppTab::Latency => {
                            if self.state.selected_target + 1 < self.state.targets.len() {
                                self.state.select_target(self.state.selected_target + 1);
                                return true;
                            }
                        }
                    }
                    return false;
                }
                VK_LEFT if self.state.tab == AppTab::Cidr => {
                    self.state.step_cidr_subnet(-1);
                    return true;
                }
                VK_RIGHT if self.state.tab == AppTab::Cidr => {
                    self.state.step_cidr_subnet(1);
                    return true;
                }
                _ => {}
            }

            false
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "NetProbe",
        ) else {
            return 2;
        };

        let mut rt = Runtime::new(&win);
        rt.draw(&mut client, &mut win);
        let _ = rt.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        rt.persist_if_dirty_silent(LogActor::Human);
                        rt.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            rt.hover = None;
                            rt.pressed = None;
                            rt.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            rt.persist_if_dirty_silent(LogActor::Human);
                            rt.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= rt.handle_key(k.vk, k.modifiers, &mut client, &mut win);
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&rt.state);
                        let mut deferred_io = PendingIo::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut rt.state.sem_log,
                            SemanticLogger::new("netprobe"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, io) = semantic::handle_semantic_act_with_io(
                                    &mut rt.state,
                                    nid,
                                    action,
                                );
                                deferred_io = io;
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut rt.state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut rt.state.sem_log, &inner_logs, act_id);
                        if mutated {
                            match deferred_io {
                                PendingIo::CopyReport => rt.copy_report(),
                                PendingIo::SaveState => rt.save_now(LogActor::Agent),
                                PendingIo::NicInfo => rt.run_live_nic_info(&mut client, &mut win),
                                PendingIo::ProbeLive => {
                                    rt.run_live_latency_probe(&mut client, &mut win)
                                }
                                PendingIo::ScanLive => rt.run_live_port_scan(&mut client, &mut win),
                                PendingIo::None => {}
                            }
                            rt.persist_if_dirty_silent(LogActor::Agent);
                            redraw = true;
                        }
                        let _ = rt.state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                rt.persist_if_dirty_silent(LogActor::Human);
                                rt.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = rt.current_hit(p.x, p.y);
                            rt.hover = hit;
                            rt.pressed = hit;
                            if hit.is_none() {
                                rt.state.focus = FocusField::None;
                                if win.is_in_titlebar(p.x, p.y) {
                                    rt.drag = Some((p.x, p.y));
                                }
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = rt.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    rt.sync_semantic(&mut client, &win);
                                }
                            } else {
                                let h = rt.current_hit(p.x, p.y);
                                if rt.hover != h {
                                    rt.hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = rt.pressed.take() {
                                let cur = rt.current_hit(p.x, p.y);
                                rt.hover = cur;
                                if cur == Some(target) {
                                    rt.handle_click(target, &mut client, &mut win);
                                }
                                redraw = true;
                            }
                            rt.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            redraw |= rt.handle_wheel(p.x, p.y, p.wheel);
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                rt.draw(&mut client, &mut win);
            } else if (win.x, win.y) != rt.last_win_pos {
                rt.sync_semantic(&mut client, &win);
            }
            let _ = rt.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::AppState::new(None);
        println!("{}", semantic::schema_json(&st));
    }
}
