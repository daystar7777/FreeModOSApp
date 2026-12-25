//! TreeMap Disk Analyzer — 100% original MIT-licensed native FreeModOS `uitk` Rust app.
//! Interactive directory scanner, extension breakdown, largest-files inspector, and
//! squarified 3D cushion treemap with full OS-native Semantic UI support.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout_tm;
mod scanner;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use crate::engine::{AppAction, AppState, Hit, ViewTab, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::scanner::scan_home;
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui;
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

    fn draw(client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>, state: &AppState) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, state, win.active);
        }
        let _ = client.commit_full(win);
    }

    fn execute_action(action: AppAction, state: &mut AppState) -> bool {
        match action {
            AppAction::None => false,
            AppAction::Redraw => true,
            AppAction::Rescan => {
                let fresh = scan_home();
                state.apply_rescan(fresh);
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
            "TreeMap Disk Analyzer",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let initial_tree = scan_home();
        let mut state = AppState::new(initial_tree);
        let mut drag: Option<(i32, i32)> = None;
        let mut pressed: Option<Hit> = None;
        let mut last_click: Option<(u64, Hit)> = None;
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
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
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
                        let mut pending = AppAction::None;
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, sem_act| {
                                let (outcome, app_act) =
                                    handle_semantic_act(&mut state, nid, sem_act);
                                pending = app_act;
                                outcome
                            },
                        );
                        if handled {
                            redraw = true;
                            redraw |= execute_action(pending, &mut state);
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let ctrl = (k.modifiers & MOD_CTRL) != 0;
                        let alt = (k.modifiers & MOD_ALT) != 0;
                        let shift = (k.modifiers & MOD_SHIFT) != 0;

                        let act = if ctrl && !alt && k.vk == b'R' as u16 {
                            AppAction::Rescan
                        } else if !ctrl && !alt {
                            match k.vk {
                                VK_TAB => {
                                    let next = if shift {
                                        state.view.prev()
                                    } else {
                                        state.view.next()
                                    };
                                    state.set_view(next);
                                    AppAction::Redraw
                                }
                                VK_UP => {
                                    if state.move_selection(-1) {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_DOWN => {
                                    if state.move_selection(1) {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_PRIOR => {
                                    if state.move_selection(-6) {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_NEXT => {
                                    if state.move_selection(6) {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_RETURN => {
                                    if state.view == ViewTab::Extensions {
                                        if state.ext_filter.is_some() {
                                            state.set_view(ViewTab::TreemapTree);
                                            AppAction::Redraw
                                        } else {
                                            AppAction::None
                                        }
                                    } else if state.drill_down(state.selected_id) {
                                        state.set_view(ViewTab::TreemapTree);
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_BACK => {
                                    if state.up_folder() {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_LEFT => {
                                    if state.view == ViewTab::TreemapTree
                                        && state.toggle_expand(state.selected_id)
                                    {
                                        AppAction::Redraw
                                    } else if state.up_folder() {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_RIGHT | VK_SPACE => {
                                    if state.view == ViewTab::TreemapTree
                                        && state.toggle_expand(state.selected_id)
                                    {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                VK_ESCAPE => {
                                    if state.ext_filter.take().is_some()
                                        || state.focused_node.take().is_some()
                                    {
                                        AppAction::Redraw
                                    } else {
                                        AppAction::None
                                    }
                                }
                                _ if k.vk == b'L' as u16 => {
                                    state.toggle_labels();
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'C' as u16 => {
                                    state.toggle_cushion();
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'1' as u16 => {
                                    state.set_view(ViewTab::TreemapTree);
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'2' as u16 => {
                                    state.set_view(ViewTab::LargestFiles);
                                    AppAction::Redraw
                                }
                                _ if k.vk == b'3' as u16 => {
                                    state.set_view(ViewTab::Extensions);
                                    AppAction::Redraw
                                }
                                _ => AppAction::None,
                            }
                        } else {
                            AppAction::None
                        };
                        redraw |= execute_action(act, &mut state);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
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
                                    redraw |= execute_action(act, &mut state);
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

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
