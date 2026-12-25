//! DiskBench — CrystalDiskMark-style native storage throughput & IOPS benchmark for FreeModOS.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
#[cfg(target_os = "none")]
mod bench_io;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::bench_io::{
        cleanup_temp_file, export_report, load_history, query_volume_info, save_history,
        BenchRunner, StepOutcome,
    };
    use crate::engine::{
        build_semantic_tree, handle_semantic_act_with_action, hit_test, Action, AppState, Hit, Tab,
        VISIBLE_HISTORY_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::ui;
    use alloc::format;
    use alloc::string::String;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    const REDRAW_INTERVAL_NS: u64 = 75_000_000; // ~13 fps live telemetry updates while running

    fn draw(client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>, state: &AppState) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, state, win.active);
        }
        let _ = client.commit_full(win);
    }

    fn execute_action(
        action: Action,
        state: &mut AppState,
        runner: &mut Option<BenchRunner>,
    ) -> bool {
        match action {
            Action::None => false,
            Action::Redraw => true,
            Action::StartAll => {
                if runner.is_some() {
                    return false;
                }
                match BenchRunner::start(state, None) {
                    Ok(r) => {
                        *runner = Some(r);
                    }
                    Err(msg) => {
                        state.status_msg = msg;
                    }
                }
                true
            }
            Action::StartSingle(kind) => {
                if runner.is_some() {
                    return false;
                }
                match BenchRunner::start(state, Some(kind)) {
                    Ok(r) => {
                        *runner = Some(r);
                    }
                    Err(msg) => {
                        state.status_msg = msg;
                    }
                }
                true
            }
            Action::StopBench => {
                if let Some(mut r) = runner.take() {
                    r.cancel(state);
                    true
                } else {
                    false
                }
            }
            Action::RefreshVolume => {
                state.volume = query_volume_info();
                state.status_msg = format!(
                    "Refreshed {}  •  {} / {} MiB free",
                    state.volume.mount,
                    state.volume.free_mib(),
                    state.volume.total_mib()
                );
                true
            }
            Action::ExportReport => {
                let run = if state.tab == Tab::History {
                    state
                        .history
                        .get(state.selected_history)
                        .unwrap_or(&state.active_run)
                } else {
                    &state.active_run
                };
                let (saved, copied) = export_report(run, &state.volume);
                state.status_msg = match (saved, copied) {
                    (true, true) => {
                        String::from("Report copied & saved to /home/.appdata/diskbench/report.txt")
                    }
                    (true, false) => {
                        String::from("Report saved to /home/.appdata/diskbench/report.txt")
                    }
                    (false, true) => String::from("Report copied to FreeModOS clipboard"),
                    (false, false) => String::from("Could not export report (check /home permissions)"),
                };
                true
            }
            Action::PersistHistory => {
                let _ = save_history(&state.history);
                true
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
            "DiskBench",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let volume = query_volume_info();
        let loaded = load_history();
        let mut state = AppState::new(loaded, volume);
        let mut runner: Option<BenchRunner> = None;
        let mut drag: Option<(i32, i32)> = None;
        let mut pressed: Option<Hit> = None;
        let mut last_draw_ns = syscall::clock_ns();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw(&mut client, &mut win, &font, &state);
        build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        drop(runner);
                        cleanup_temp_file();
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        drop(runner);
                        cleanup_temp_file();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            pressed = None;
                            state.hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut pending_action = Action::None;
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, sem_act| {
                                let (outcome, app_act) =
                                    handle_semantic_act_with_action(&mut state, nid, sem_act);
                                pending_action = app_act;
                                outcome
                            },
                        );
                        if handled {
                            redraw = true;
                            redraw |= execute_action(pending_action, &mut state, &mut runner);
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            drop(runner);
                            cleanup_temp_file();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }

                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        let alt = (k.modifiers & MOD_ALT) != 0;
                        let shift = (k.modifiers & MOD_SHIFT) != 0;

                        let action = if ctrl && !alt && k.vk == b'F' as u16 {
                            state.focus_history_filter();
                            Action::Redraw
                        } else if ctrl && !alt && (k.vk == b'S' as u16 || k.vk == b'C' as u16) {
                            Action::ExportReport
                        } else if ctrl && !alt && state.is_filter_focused() && (k.vk == b'A' as u16 || k.vk == b'U' as u16) {
                            if state.clear_history_filter() {
                                Action::Redraw
                            } else {
                                Action::None
                            }
                        } else {
                            match k.vk {
                                VK_ESCAPE => {
                                    if runner.is_some() {
                                        Action::StopBench
                                    } else if state.is_filter_focused() {
                                        if !state.clear_history_filter() {
                                            state.focused_node = None;
                                        }
                                        Action::Redraw
                                    } else if state.tab == Tab::History && state.clear_history_filter() {
                                        Action::Redraw
                                    } else if state.focused_node.take().is_some() {
                                        Action::Redraw
                                    } else {
                                        Action::None
                                    }
                                }
                                VK_TAB => {
                                    let next_tab = if shift {
                                        state.tab.prev()
                                    } else {
                                        state.tab.next()
                                    };
                                    state.switch_tab(next_tab);
                                    Action::Redraw
                                }
                                VK_UP => match state.tab {
                                    Tab::History => {
                                        state.move_history_selection(-1);
                                        Action::Redraw
                                    }
                                    Tab::Benchmark => {
                                        state.move_benchmark_focus(-1);
                                        Action::Redraw
                                    }
                                    Tab::Charts => {
                                        state.cycle_baseline_rev();
                                        Action::Redraw
                                    }
                                },
                                VK_DOWN => match state.tab {
                                    Tab::History => {
                                        state.move_history_selection(1);
                                        Action::Redraw
                                    }
                                    Tab::Benchmark => {
                                        state.move_benchmark_focus(1);
                                        Action::Redraw
                                    }
                                    Tab::Charts => {
                                        state.cycle_baseline();
                                        Action::Redraw
                                    }
                                },
                                VK_LEFT if !state.is_filter_focused() && matches!(state.tab, Tab::Benchmark | Tab::Charts) => {
                                    let prev_u = match state.config.unit {
                                        crate::engine::DisplayUnit::Mbps => crate::engine::DisplayUnit::LatencyUs,
                                        crate::engine::DisplayUnit::Iops => crate::engine::DisplayUnit::Mbps,
                                        crate::engine::DisplayUnit::LatencyUs => crate::engine::DisplayUnit::Iops,
                                    };
                                    state.apply_click(Hit::UnitSeg(prev_u))
                                }
                                VK_RIGHT if !state.is_filter_focused() && matches!(state.tab, Tab::Benchmark | Tab::Charts) => {
                                    let next_u = state.config.unit.next();
                                    state.apply_click(Hit::UnitSeg(next_u))
                                }
                                VK_HOME if state.tab == Tab::History && !state.is_filter_focused() => {
                                    state.move_history_selection(-(state.history.len() as i32));
                                    Action::Redraw
                                }
                                VK_END if state.tab == Tab::History && !state.is_filter_focused() => {
                                    state.move_history_selection(state.history.len() as i32);
                                    Action::Redraw
                                }
                                VK_PRIOR if state.tab == Tab::History => {
                                    state.move_history_selection(-(VISIBLE_HISTORY_ROWS as i32));
                                    Action::Redraw
                                }
                                VK_NEXT if state.tab == Tab::History => {
                                    state.move_history_selection(VISIBLE_HISTORY_ROWS as i32);
                                    Action::Redraw
                                }
                                VK_DELETE if state.tab == Tab::History && !state.is_filter_focused() => {
                                    state.apply_click(Hit::HistoryDelete)
                                }
                                VK_BACK if state.is_filter_focused() => {
                                    state.apply_ascii_key(0x08)
                                }
                                VK_RETURN => state.apply_ascii_key(b'\r'),
                                _ if !ctrl && !alt => {
                                    if let Some(ch) = vk_to_ascii(k.vk, k.modifiers) {
                                        state.apply_ascii_key(ch)
                                    } else {
                                        Action::None
                                    }
                                }
                                _ => Action::None,
                            }
                        };
                        redraw |= execute_action(action, &mut state, &mut runner);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                drop(runner);
                                cleanup_temp_file();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = hit_test(
                                state.tab,
                                p.x,
                                p.y,
                                state.filtered_history_len(),
                                state.history_scroll,
                            );
                            state.hover = hit;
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
                                let hit = hit_test(
                                    state.tab,
                                    p.x,
                                    p.y,
                                    state.filtered_history_len(),
                                    state.history_scroll,
                                );
                                if state.hover != hit {
                                    state.hover = hit;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = pressed.take() {
                                let cur = hit_test(
                                    state.tab,
                                    p.x,
                                    p.y,
                                    state.filtered_history_len(),
                                    state.history_scroll,
                                );
                                state.hover = cur;
                                if cur == Some(target) {
                                    let action = state.apply_click(target);
                                    redraw |= execute_action(action, &mut state, &mut runner);
                                } else {
                                    redraw = true;
                                }
                            }
                            drag = None;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            // Advance incremental benchmark state machine by 1 bounded I/O slice.
            if let Some(r) = runner.as_mut() {
                match r.step(&mut state) {
                    StepOutcome::Running => {
                        let now = syscall::clock_ns();
                        if now.saturating_sub(last_draw_ns) >= REDRAW_INTERVAL_NS {
                            redraw = true;
                        }
                    }
                    StepOutcome::Finished | StepOutcome::Failed => {
                        runner = None;
                        redraw = true;
                    }
                }
            }

            if redraw {
                draw(&mut client, &mut win, &font, &state);
                last_draw_ns = syscall::clock_ns();
                build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            }

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                drop(runner);
                cleanup_temp_file();
                return 0;
            }

            if runner.is_some() {
                // Keep benchmarking fast while letting compositor events arrive cleanly.
                if win.pending_commit {
                    if client.wait_next(&[], 8_000_000).is_err() {
                        drop(runner);
                        cleanup_temp_file();
                        return 0;
                    }
                } else {
                    let _ = syscall::yield_now();
                }
            } else if client.wait_forever().is_err() {
                cleanup_temp_file();
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
