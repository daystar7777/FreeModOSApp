//! TreeMap Disk Analyzer — 100% original MIT-licensed native FreeModOS `uitk` Rust app.
//! Interactive directory scanner, extension breakdown, largest-files inspector, and
//! squarified 3D cushion treemap with full OS-native Semantic Control v3 + Bounded Log v1.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout_tm;
mod scanner;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::engine::{
        AppAction, AppState, ExportFormat, Hit, ViewTab, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::scanner::{format_bytes, scan_home};
    use crate::semantic::{build_semantic_tree, handle_semantic_act, sem_id};
    use crate::ui;
    use alloc::format;
    use app_semantic::{LogActor, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    const DOUBLE_CLICK_NS: u64 = 450_000_000;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn write_report_file(path: &str, data: &[u8]) -> bool {
        let Ok(fd) = syscall::open(
            path.as_bytes(),
            abi::O_WRONLY | abi::O_CREAT | abi::O_TRUNC,
        ) else {
            return false;
        };
        let mut off = 0usize;
        let mut ok = true;
        while off < data.len() {
            match syscall::write(fd, &data[off..]) {
                Ok(0) | Err(_) => {
                    ok = false;
                    break;
                }
                Ok(n) => off += n,
            }
        }
        let _ = syscall::close(fd);
        ok
    }

    fn draw(client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>, state: &AppState) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, state, win.active);
        }
        let _ = client.commit_full(win);
    }

    fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.log_lifecycle(now_ms(), LogActor::Human, "app.exit", reason);
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn execute_action(action: AppAction, state: &mut AppState, actor: LogActor) -> bool {
        let ts = now_ms();
        state.set_clock_ms(ts);
        match action {
            AppAction::None => false,
            AppAction::Redraw => true,
            AppAction::Rescan => {
                let fresh = scan_home();
                state.apply_rescan(fresh);
                let root = state.tree.root();
                state.sem_log.log_file(
                    ts,
                    actor,
                    "scan.home",
                    "/home",
                    &format!("{} files {}", root.file_count, format_bytes(root.total_size)),
                );
                true
            }
            AppAction::ExportReport(fmt) => {
                let path = fmt.path();
                let payload = state.export_report(fmt);
                if write_report_file(path, payload.as_bytes()) {
                    state.last_export = format!("{} ({}B)", path, payload.len());
                    state.status_override = Some(format!(
                        "Exported {} report ({} B) -> {}",
                        fmt.ext(),
                        payload.len(),
                        path
                    ));
                    state.sem_log.log_file(
                        ts,
                        actor,
                        "export.report",
                        path,
                        &format!("{} {}B", fmt.ext(), payload.len()),
                    );
                } else {
                    state.status_override = Some(format!(
                        "Export failed for {} (check /home write access)",
                        path
                    ));
                    state.sem_log.log_error(
                        ts,
                        sem_id::NID_APP_CTL,
                        "export.report",
                        path,
                        "write failed",
                    );
                }
                true
            }
        }
    }

    fn log_human_hit(state: &mut AppState, hit: Hit, is_dbl: bool) {
        let ts = now_ms();
        match hit {
            Hit::BtnRescan => {
                state
                    .sem_log
                    .log_human(ts, sem_id::BTN_RESCAN, "ui.rescan", "/home", "click");
            }
            Hit::BtnUp => {
                state
                    .sem_log
                    .log_human(ts, sem_id::BTN_UP, "ui.up", "Folder", "up");
            }
            Hit::BtnReset => {
                state
                    .sem_log
                    .log_human(ts, sem_id::BTN_RESET, "ui.reset", "/home", "reset");
            }
            Hit::BtnDrill => {
                state
                    .sem_log
                    .log_human(ts, sem_id::BTN_DRILL, "ui.drill", "Folder", "drill");
            }
            Hit::Tab(tab) => {
                let nid = match tab {
                    ViewTab::TreemapTree => sem_id::TAB_TREEMAP,
                    ViewTab::LargestFiles => sem_id::TAB_LARGEST,
                    ViewTab::Extensions => sem_id::TAB_EXTENSIONS,
                };
                state
                    .sem_log
                    .log_human(ts, nid, "ui.tab", tab.label(), tab.slug());
            }
            Hit::ChkLabels => {
                state.sem_log.log_human(
                    ts,
                    sem_id::CHK_LABELS,
                    "ui.toggle",
                    "Show Labels",
                    if state.show_labels { "on" } else { "off" },
                );
            }
            Hit::ChkCushion => {
                state.sem_log.log_human(
                    ts,
                    sem_id::CHK_CUSHION,
                    "ui.toggle",
                    "Cushion Shading",
                    if state.show_cushion { "on" } else { "off" },
                );
            }
            Hit::TreeToggle(idx) => {
                state.sem_log.log_human(
                    ts,
                    sem_id::LIST_TREE,
                    "ui.tree_toggle",
                    "Directory Tree",
                    &format!("row={idx}"),
                );
            }
            Hit::TreeRow(idx) => {
                state.sem_log.log_human(
                    ts,
                    sem_id::LIST_TREE,
                    if is_dbl { "ui.tree_drill" } else { "ui.tree_select" },
                    "Directory Tree",
                    &format!("row={idx}"),
                );
            }
            Hit::ExtRow(idx) => {
                let ext = state
                    .ext_stats
                    .get(idx)
                    .map(|s| s.ext.as_str())
                    .unwrap_or("ext");
                state.sem_log.log_human(
                    ts,
                    sem_id::LIST_EXT,
                    "ui.ext_filter",
                    ext,
                    if is_dbl { "focus" } else { "toggle" },
                );
            }
            Hit::LargestRow(idx) => {
                state.sem_log.log_human(
                    ts,
                    sem_id::LIST_LARGEST,
                    if is_dbl { "ui.largest_drill" } else { "ui.largest_select" },
                    "Largest Files",
                    &format!("rank={}", idx + 1),
                );
            }
            Hit::TreemapTile(nid) => {
                let name = state
                    .tree
                    .get(nid)
                    .map(|n| n.name.as_str())
                    .unwrap_or("tile");
                state.sem_log.log_human(
                    ts,
                    sem_id::PANEL_TREEMAP,
                    if is_dbl { "ui.tile_drill" } else { "ui.tile_select" },
                    name,
                    &format!("id={nid}"),
                );
            }
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "TreeMap Disk Analyzer",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let initial_tree = scan_home();
        let mut state = AppState::new(initial_tree);
        let start_detail = {
            let root = state.tree.root();
            format!(
                "root={} files={} size={}",
                root.path,
                root.file_count,
                format_bytes(root.total_size)
            )
        };
        state.log_lifecycle(now_ms(), LogActor::App, "app.start", &start_detail);

        let mut drag: Option<(i32, i32)> = None;
        let mut pressed: Option<Hit> = None;
        let mut last_click: Option<(u64, Hit)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw(&mut client, &mut win, &font, &state);
        build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            pressed = None;
                            state.hover = None;
                            state.hovered_tile_id = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        state.set_clock_ms(ts);
                        let snap = build_semantic_tree(&state);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("treemap"),
                        );
                        let mut pending = AppAction::None;
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&snap),
                            |nid, sem_act| {
                                let (outcome, app_act) =
                                    handle_semantic_act(&mut state, nid, sem_act);
                                pending = app_act;
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            state.sem_log.record(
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
                        if handled {
                            redraw = true;
                            redraw |= execute_action(pending, &mut state, LogActor::Agent);
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let ts = now_ms();
                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        let alt = (k.modifiers & MOD_ALT) != 0;
                        let shift = (k.modifiers & MOD_SHIFT) != 0;

                        let act = if ctrl && !alt && k.vk == b'R' as u16 {
                            state
                                .sem_log
                                .log_human(ts, sem_id::BTN_RESCAN, "ui.key_rescan", "/home", "Ctrl+R");
                            AppAction::Rescan
                        } else if ctrl && !alt && k.vk == b'E' as u16 {
                            state.sem_log.log_human(
                                ts,
                                sem_id::NID_APP_CTL,
                                "ui.key_export",
                                "Report",
                                "json",
                            );
                            AppAction::ExportReport(ExportFormat::Json)
                        } else if !ctrl && !alt {
                            match k.vk {
                                VK_TAB => {
                                    let next = if shift {
                                        state.view.prev()
                                    } else {
                                        state.view.next()
                                    };
                                    state.set_view(next);
                                    state.sem_log.log_human(
                                        ts,
                                        sem_id::NID_APP_CTL,
                                        "ui.key_tab",
                                        next.label(),
                                        next.slug(),
                                    );
                                    AppAction::Redraw
                                }
                                VK_UP => {
                                    if state.move_selection(-1) {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_nav", "Selection", "up");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_DOWN => {
                                    if state.move_selection(1) {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_nav", "Selection", "down");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_PRIOR => {
                                    if state.move_selection(-6) {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_nav", "Selection", "page_up");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_NEXT => {
                                    if state.move_selection(6) {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_nav", "Selection", "page_down");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_RETURN => {
                                    if state.view == ViewTab::Extensions {
                                        if state.ext_filter.is_some() {
                                            state.set_view(ViewTab::TreemapTree);
                                            state.sem_log.log_human(ts, sem_id::TAB_TREEMAP, "ui.key_enter", "Treemap", "filter");
                                            AppAction::Redraw
                                        } else {
                                            AppAction::None
                                        }
                                    } else if state.drill_down(state.selected_id) {
                                        state.set_view(ViewTab::TreemapTree);
                                        state.sem_log.log_human(ts, sem_id::BTN_DRILL, "ui.key_drill", "Folder", "enter");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_BACK => {
                                    if state.up_folder() {
                                        state.sem_log.log_human(ts, sem_id::BTN_UP, "ui.key_up", "Folder", "backspace");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_LEFT => {
                                    if state.view == ViewTab::TreemapTree
                                        && state.toggle_expand(state.selected_id)
                                    {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_expand", "Folder", "toggle");
                                        AppAction::Redraw
                                    } else if state.up_folder() {
                                        state.sem_log.log_human(ts, sem_id::BTN_UP, "ui.key_up", "Folder", "left");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_RIGHT | VK_SPACE => {
                                    if state.view == ViewTab::TreemapTree
                                        && state.toggle_expand(state.selected_id)
                                    {
                                        state.sem_log.log_human(ts, sem_id::LIST_TREE, "ui.key_expand", "Folder", "toggle");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_ESCAPE => {
                                    if state.ext_filter.take().is_some()
                                        || state.focused_node.take().is_some()
                                    {
                                        state.rebuild_derived();
                                        state.sem_log.log_human(ts, sem_id::NID_APP_CTL, "ui.key_esc", "Filter", "clear");
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                _ if k.vk == b'L' as u16 => {
                                    state.toggle_labels();
                                    state.sem_log.log_human(
                                        ts,
                                        sem_id::CHK_LABELS,
                                        "ui.key_toggle",
                                        "Show Labels",
                                        if state.show_labels { "on" } else { "off" },
                                    );
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'C' as u16 => {
                                    state.toggle_cushion();
                                    state.sem_log.log_human(
                                        ts,
                                        sem_id::CHK_CUSHION,
                                        "ui.key_toggle",
                                        "Cushion Shading",
                                        if state.show_cushion { "on" } else { "off" },
                                    );
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'1' as u16 => {
                                    state.set_view(ViewTab::TreemapTree);
                                    state.sem_log.log_human(ts, sem_id::TAB_TREEMAP, "ui.key_tab", "Treemap", "1");
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'2' as u16 => {
                                    state.set_view(ViewTab::LargestFiles);
                                    state.sem_log.log_human(ts, sem_id::TAB_LARGEST, "ui.key_tab", "Largest", "2");
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'3' as u16 => {
                                    state.set_view(ViewTab::Extensions);
                                    state.sem_log.log_human(ts, sem_id::TAB_EXTENSIONS, "ui.key_tab", "Extensions", "3");
                                    AppAction::Redraw
                                }
                                _ => AppAction::None,
                            }
                        } else {
                            AppAction::None
                        };
                        redraw |= execute_action(act, &mut state, LogActor::Human);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            state.hover = hit;
                            state.hovered_tile_id = match hit {
                                Some(Hit::TreemapTile(nid)) => Some(nid),
                                _ => None,
                            };
                            pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hit = state.hit_test(p.x, p.y);
                                let tile_hov = match hit {
                                    Some(Hit::TreemapTile(nid)) => Some(nid),
                                    _ => None,
                                };
                                if state.hover != hit || state.hovered_tile_id != tile_hov {
                                    state.hover = hit;
                                    state.hovered_tile_id = tile_hov;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = pressed.take() {
                                let cur = state.hit_test(p.x, p.y);
                                state.hover = cur;
                                if cur == Some(target) {
                                    let now = syscall::clock_ns();
                                    let is_dbl = matches!(
                                        last_click,
                                        Some((ts, prev)) if prev == target && now.saturating_sub(ts) <= DOUBLE_CLICK_NS
                                    );
                                    if is_dbl {
                                        last_click = None;
                                    } else {
                                        last_click = Some((now, target));
                                    }
                                    let act = state.apply_click(target, is_dbl);
                                    log_human_hit(&mut state, target, is_dbl);
                                    redraw |= execute_action(act, &mut state, LogActor::Human);
                                } else {
                                    redraw = true;
                                }
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 {
                                -2
                            } else if p.wheel < 0 {
                                2
                            } else {
                                0
                            };
                            if state.scroll_at(p.x, p.y, step) {
                                let nid = match state.view {
                                    ViewTab::TreemapTree => sem_id::LIST_TREE,
                                    ViewTab::LargestFiles => sem_id::LIST_LARGEST,
                                    ViewTab::Extensions => sem_id::LIST_EXT,
                                };
                                state.sem_log.log_human(
                                    now_ms(),
                                    nid,
                                    "ui.wheel_scroll",
                                    state.view.label(),
                                    &format!("step={step}"),
                                );
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                draw(&mut client, &mut win, &font, &state);
                build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            }

            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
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
        let st = engine::AppState::new(scanner::build_sample_tree());
        println!("{}", semantic::schema_json(&st));
    }
}
