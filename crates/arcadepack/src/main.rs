//! ArcadePack 3-in-1: Native FreeModOS `uitk` Rust classic arcade collection
//! featuring Tetris, 2048, and Gomoku (오목) with AI and persistent high scores.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg(target_os = "none")]
mod render;

#[cfg(target_os = "none")]
mod app {
    use alloc::vec::Vec;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, KEY_FLAG_REPEAT, MK_LBUTTON, MOD_ALT, MOD_CTRL,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        ArcadeState, Dir2048, GameTab, HighScores, HitTarget, Layout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::render::{self, PointerState};

    const APPDATA_ROOT: &[u8] = b"/home/.appdata";
    const APP_DIR: &[u8] = b"/home/.appdata/arcadepack";
    const SCORES_PATH: &[u8] = b"/home/.appdata/arcadepack/scores.txt";

    fn load_scores() -> HighScores {
        let Ok(fd) = syscall::open(SCORES_PATH, abi::O_RDONLY) else {
            return HighScores::default();
        };
        let mut raw = Vec::new();
        let mut chunk = [0u8; 512];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if raw.len().saturating_add(n) > 8192 {
                        break;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                }
                Err(_) => break,
            }
        }
        let _ = syscall::close(fd);
        match core::str::from_utf8(&raw) {
            Ok(text) if !text.trim().is_empty() => HighScores::parse(text),
            _ => HighScores::default(),
        }
    }

    fn save_scores(scores: &HighScores) -> bool {
        let _ = syscall::mkdir(APPDATA_ROOT);
        let _ = syscall::mkdir(APP_DIR);
        let Ok(fd) = syscall::open(
            SCORES_PATH,
            abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
        ) else {
            return false;
        };
        let body = scores.serialize();
        let ok = userlib::io::write_all(fd, body.as_bytes()).is_ok();
        let _ = syscall::close(fd);
        ok
    }

    fn flush_scores(state: &mut ArcadeState) {
        if state.scores_dirty {
            state.saved_ok = save_scores(&state.scores);
            state.scores_dirty = false;
        }
    }

    fn handle_key(state: &mut ArcadeState, vk: u16, mods: u32, repeat: bool) -> (bool, bool) {
        // Returns (changed, reset_tetris_clock)
        if mods & MOD_CTRL != 0 {
            return (false, false);
        }

        // Global game switching (ignore auto-repeat)
        if !repeat && (mods & MOD_ALT != 0 || matches!(vk, 0x31 | 0x32 | 0x33)) {
            match vk {
                0x31 => return (state.switch_tab(GameTab::Tetris), true),
                0x32 => return (state.switch_tab(GameTab::Game2048), false),
                0x33 => return (state.switch_tab(GameTab::Gomoku), false),
                _ => {}
            }
        }
        if !repeat && vk == VK_TAB {
            let next = state.tab.next();
            let changed = state.switch_tab(next);
            return (changed, next == GameTab::Tetris);
        }

        let ascii = vk_to_ascii(vk, mods).map(|b| b.to_ascii_lowercase());

        if !repeat && matches!(ascii, Some(b'n') | Some(b'r')) {
            let changed = state.new_game();
            return (changed, state.tab == GameTab::Tetris);
        }

        match state.tab {
            GameTab::Tetris => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => (state.apply_hit(HitTarget::TetrisLeft), false),
                (VK_RIGHT, _) | (_, Some(b'd')) => (state.apply_hit(HitTarget::TetrisRight), false),
                (VK_DOWN, _) | (_, Some(b's')) => (state.apply_hit(HitTarget::TetrisSoftDrop), true),
                (VK_UP, _) | (_, Some(b'w')) | (_, Some(b'x')) if !repeat => {
                    (state.apply_hit(HitTarget::TetrisRotate), false)
                }
                (_, Some(b'z')) if !repeat => (state.tetris.rotate(false), false),
                (VK_SPACE, _) if !repeat => (state.apply_hit(HitTarget::TetrisHardDrop), true),
                (_, Some(b'c')) if !repeat => (state.apply_hit(HitTarget::TetrisHold), false),
                (VK_ESCAPE, _) | (_, Some(b'p')) if !repeat => {
                    (state.apply_hit(HitTarget::HeaderAction1), true)
                }
                _ => (false, false),
            },
            GameTab::Game2048 => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => {
                    (state.apply_hit(HitTarget::Move2048(Dir2048::Left)), false)
                }
                (VK_RIGHT, _) | (_, Some(b'd')) => {
                    (state.apply_hit(HitTarget::Move2048(Dir2048::Right)), false)
                }
                (VK_UP, _) | (_, Some(b'w')) => {
                    (state.apply_hit(HitTarget::Move2048(Dir2048::Up)), false)
                }
                (VK_DOWN, _) | (_, Some(b's')) => {
                    (state.apply_hit(HitTarget::Move2048(Dir2048::Down)), false)
                }
                (VK_BACK, _) | (_, Some(b'u')) | (_, Some(b'z')) => {
                    (state.apply_hit(HitTarget::HeaderAction1), false)
                }
                _ => (false, false),
            },
            GameTab::Gomoku => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => {
                    state.gomoku.move_cursor(0, -1);
                    (true, false)
                }
                (VK_RIGHT, _) | (_, Some(b'd')) => {
                    state.gomoku.move_cursor(0, 1);
                    (true, false)
                }
                (VK_UP, _) | (_, Some(b'w')) => {
                    state.gomoku.move_cursor(-1, 0);
                    (true, false)
                }
                (VK_DOWN, _) | (_, Some(b's')) => {
                    state.gomoku.move_cursor(1, 0);
                    (true, false)
                }
                (VK_SPACE, _) | (VK_RETURN, _) => {
                    let (r, c) = state.gomoku.cursor;
                    (state.apply_hit(HitTarget::GomokuCell(r, c)), false)
                }
                (_, Some(b'h')) => (state.apply_hit(HitTarget::GomokuHint), false),
                (VK_BACK, _) | (_, Some(b'u')) | (_, Some(b'z')) => {
                    (state.apply_hit(HitTarget::GomokuUndo), false)
                }
                _ => (false, false),
            },
        }
    }

    fn draw(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &ArcadeState,
        ptr: PointerState,
    ) {
        let mut surf = client.surface_mut(win);
        render::paint(&mut surf, font, win.active, state, ptr);
        drop(surf);
        let _ = client.commit_full(win);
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
            "ArcadePack 3-in-1",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let seed = syscall::clock_ns() ^ ((syscall::getpid() as u64).rotate_left(29));
        let scores = load_scores();
        let mut state = ArcadeState::new(seed, scores);
        let mut ptr = PointerState::default();
        let mut drag: Option<(i32, i32)> = None;
        let mut last_drop_ns = syscall::clock_ns();

        draw(&mut client, &mut win, &font, &state, ptr);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        flush_scores(&mut state);
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        flush_scores(&mut state);
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerState::default();
                            drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        let repeat = (k.flags & KEY_FLAG_REPEAT) != 0;
                        let (changed, reset_clk) =
                            handle_key(&mut state, k.vk, k.modifiers, repeat);
                        if reset_clk {
                            last_drop_ns = syscall::clock_ns();
                        }
                        redraw |= changed;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                flush_scores(&mut state);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = Layout::hit_test(state.tab, p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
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
                                let hover = Layout::hit_test(state.tab, p.x, p.y);
                                if ptr.hover != hover {
                                    ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ptr.pressed.take() {
                                let now_hit = Layout::hit_test(state.tab, p.x, p.y);
                                ptr.hover = now_hit;
                                if now_hit == Some(target) {
                                    let prev_tab = state.tab;
                                    let _ = state.apply_hit(target);
                                    if state.tab == GameTab::Tetris
                                        && (prev_tab != GameTab::Tetris
                                            || matches!(
                                                target,
                                                HitTarget::TetrisHardDrop
                                                    | HitTarget::TetrisSoftDrop
                                                    | HitTarget::HeaderNewGame
                                                    | HitTarget::HeaderAction1
                                            ))
                                    {
                                        last_drop_ns = syscall::clock_ns();
                                    }
                                }
                                redraw = true;
                            }
                            drag = None;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            // Tetris gravity tick
            let tetris_live =
                state.tab == GameTab::Tetris && !state.tetris.paused && !state.tetris.game_over;
            if tetris_live {
                let now = syscall::clock_ns();
                let interval_ns = state.tetris.drop_interval_ms().saturating_mul(1_000_000);
                if now.saturating_sub(last_drop_ns) >= interval_ns {
                    redraw |= state.tick_tetris();
                    last_drop_ns = now;
                }
            }

            flush_scores(&mut state);

            if redraw {
                draw(&mut client, &mut win, &font, &state, ptr);
            }

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                return 0;
            }

            let wait_res =
                if state.tab == GameTab::Tetris && !state.tetris.paused && !state.tetris.game_over {
                    let interval_ns = state.tetris.drop_interval_ms().saturating_mul(1_000_000);
                    let elapsed = syscall::clock_ns().saturating_sub(last_drop_ns);
                    let timeout = interval_ns.saturating_sub(elapsed).max(15_000_000);
                    client.wait_next(&[], timeout).map(|_| ())
                } else {
                    client.wait_forever()
                };
            if wait_res.is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
