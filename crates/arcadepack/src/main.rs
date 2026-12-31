//! ArcadePack 3-in-1: Native FreeModOS `uitk` Rust classic arcade collection
//! featuring Tetris, 2048, and Gomoku (오목) with AI and persistent high scores.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod render;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticAction, SemanticLogger, SemanticOutcome};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, KEY_FLAG_REPEAT, MK_LBUTTON, MOD_ALT, MOD_CTRL,
        MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DOWN,
        VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        ArcadeState, Dir2048, GameTab, GomokuGame, GomokuOutcome, HighScores, HitTarget, Layout,
        WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::render::{self, PointerState};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act_with_clock, handle_semantic_act_with_meta,
        NID_APP_CTL, NODE_2048_BOARD, NODE_BTN_2048_DOWN, NODE_BTN_2048_LEFT, NODE_BTN_2048_RIGHT,
        NODE_BTN_2048_UP, NODE_BTN_G_2P, NODE_BTN_G_AI, NODE_BTN_G_EASY, NODE_BTN_G_HARD,
        NODE_BTN_G_HINT, NODE_BTN_G_NORM, NODE_BTN_G_UNDO, NODE_BTN_HEADER_ACT1, NODE_BTN_NEW_GAME,
        NODE_BTN_T_HARD, NODE_BTN_T_HOLD, NODE_BTN_T_LEFT, NODE_BTN_T_RIGHT, NODE_BTN_T_ROTATE,
        NODE_BTN_T_SOFT, NODE_GOMOKU_BOARD, NODE_TAB_2048, NODE_TAB_GOMOKU, NODE_TAB_TETRIS,
        NODE_TETRIS_BOARD,
    };

    const APPDATA_ROOT: &[u8] = b"/home/.appdata";
    const APP_DIR: &[u8] = b"/home/.appdata/arcadepack";
    const SCORES_PATH: &[u8] = b"/home/.appdata/arcadepack/scores.txt";
    const SCORES_PATH_STR: &str = "/home/.appdata/arcadepack/scores.txt";

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn load_scores() -> (HighScores, bool) {
        let Ok(fd) = syscall::open(SCORES_PATH, abi::O_RDONLY) else {
            return (HighScores::default(), false);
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
            Ok(text) if !text.trim().is_empty() => (HighScores::parse(text), true),
            _ => (HighScores::default(), false),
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

    fn flush_scores(state: &mut ArcadeState, actor: LogActor) {
        if state.scores_dirty {
            let ts = now_ms();
            let ok = save_scores(&state.scores);
            state.saved_ok = ok;
            state.scores_dirty = false;
            if ok {
                state.sem_log.log_file(
                    ts,
                    actor,
                    "scores.save",
                    SCORES_PATH_STR,
                    &format!(
                        "T:{} 2048:{} G:{}-{}",
                        state.scores.tetris_top[0],
                        state.scores.g2048_top[0],
                        state.scores.gomoku_wins,
                        state.scores.gomoku_losses
                    ),
                );
            } else {
                state.sem_log.log_error(
                    ts,
                    NID_APP_CTL,
                    "scores.save",
                    SCORES_PATH_STR,
                    "write failed",
                );
            }
        }
    }

    fn log_exit(state: &mut ArcadeState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "arcadepack",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn log_human_hit(state: &mut ArcadeState, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::TabTetris => state.sem_log.log_human(ts, NODE_TAB_TETRIS, "game", "tetris", "tab"),
            HitTarget::Tab2048 => state.sem_log.log_human(ts, NODE_TAB_2048, "game", "2048", "tab"),
            HitTarget::TabGomoku => state.sem_log.log_human(ts, NODE_TAB_GOMOKU, "game", "gomoku", "tab"),
            HitTarget::HeaderAction1 => state.sem_log.log_human(ts, NODE_BTN_HEADER_ACT1, "header.act1", state.tab.slug(), "click"),
            HitTarget::HeaderNewGame => state.sem_log.log_human(ts, NODE_BTN_NEW_GAME, "new", state.tab.slug(), "click"),
            HitTarget::TetrisLeft => state.sem_log.log_human(ts, NODE_BTN_T_LEFT, "tetris.move", "left", "click"),
            HitTarget::TetrisRotate => state.sem_log.log_human(ts, NODE_BTN_T_ROTATE, "tetris.rotate", "cw", "click"),
            HitTarget::TetrisRight => state.sem_log.log_human(ts, NODE_BTN_T_RIGHT, "tetris.move", "right", "click"),
            HitTarget::TetrisSoftDrop => state.sem_log.log_human(ts, NODE_BTN_T_SOFT, "tetris.soft", "drop", "click"),
            HitTarget::TetrisHardDrop => state.sem_log.log_human(ts, NODE_BTN_T_HARD, "tetris.drop", "hard", &format!("score={}", state.tetris.score)),
            HitTarget::TetrisHold => state.sem_log.log_human(ts, NODE_BTN_T_HOLD, "tetris.hold", "piece", "click"),
            HitTarget::Move2048(dir) => {
                let (nid, d) = match dir {
                    Dir2048::Up => (NODE_BTN_2048_UP, "up"),
                    Dir2048::Left => (NODE_BTN_2048_LEFT, "left"),
                    Dir2048::Down => (NODE_BTN_2048_DOWN, "down"),
                    Dir2048::Right => (NODE_BTN_2048_RIGHT, "right"),
                };
                state.sem_log.log_human(ts, nid, "2048.move", d, &format!("score={}", state.g2048.score));
            }
            HitTarget::GomokuModeAi => state.sem_log.log_human(ts, NODE_BTN_G_AI, "gomoku.mode", "ai", "click"),
            HitTarget::GomokuMode2P => state.sem_log.log_human(ts, NODE_BTN_G_2P, "gomoku.mode", "2p", "click"),
            HitTarget::GomokuDiff(d) => {
                let nid = match d {
                    crate::engine::AiDifficulty::Easy => NODE_BTN_G_EASY,
                    crate::engine::AiDifficulty::Normal => NODE_BTN_G_NORM,
                    crate::engine::AiDifficulty::Hard => NODE_BTN_G_HARD,
                };
                state.sem_log.log_human(ts, nid, "gomoku.diff", d.label(), "click");
            }
            HitTarget::GomokuHint => state.sem_log.log_human(ts, NODE_BTN_G_HINT, "gomoku.hint", "board", "click"),
            HitTarget::GomokuUndo => state.sem_log.log_human(ts, NODE_BTN_G_UNDO, "gomoku.undo", "board", "click"),
            HitTarget::GomokuCell(r, c) => {
                let coord = GomokuGame::coord_label(r, c);
                state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.play", &coord, "click");
            }
        }
    }

    fn handle_key(state: &mut ArcadeState, vk: u16, mods: u32, repeat: bool) -> (bool, bool) {
        let ts = now_ms();
        let ascii = vk_to_ascii(vk, mods & !MOD_CTRL).map(|b| b.to_ascii_lowercase());

        if mods & MOD_CTRL != 0 {
            if repeat {
                return (false, false);
            }
            return match ascii {
                Some(b's') => {
                    state.scores_dirty = true;
                    flush_scores(state, LogActor::Human);
                    state.status_dyn = None;
                    state.status_override = Some(if state.saved_ok {
                        "High Scores Saved"
                    } else {
                        "Save Failed (Mem Only)"
                    });
                    (true, false)
                }
                Some(b'n') => {
                    let changed = state.new_game();
                    state.sem_log.log_human(ts, NODE_BTN_NEW_GAME, "shortcut", "Ctrl+N", state.tab.slug());
                    (changed, state.tab == GameTab::Tetris)
                }
                Some(b'z') => match state.tab {
                    GameTab::Game2048 => {
                        let c = state.apply_hit(HitTarget::HeaderAction1);
                        if c {
                            state.sem_log.log_human(ts, NODE_BTN_HEADER_ACT1, "shortcut", "Ctrl+Z", "2048 undo");
                        }
                        (c, false)
                    }
                    GameTab::Gomoku => {
                        let c = state.apply_hit(HitTarget::GomokuUndo);
                        if c {
                            state.sem_log.log_human(ts, NODE_BTN_G_UNDO, "shortcut", "Ctrl+Z", "gomoku undo");
                        }
                        (c, false)
                    }
                    GameTab::Tetris => (false, false),
                },
                _ => (false, false),
            };
        }

        // Global game switching (ignore auto-repeat)
        if !repeat && (mods & MOD_ALT != 0 || matches!(vk, 0x31 | 0x32 | 0x33)) {
            match vk {
                0x31 => {
                    let c = state.switch_tab(GameTab::Tetris);
                    if c {
                        state.sem_log.log_human(ts, NODE_TAB_TETRIS, "game", "tetris", "key");
                    }
                    return (c, true);
                }
                0x32 => {
                    let c = state.switch_tab(GameTab::Game2048);
                    if c {
                        state.sem_log.log_human(ts, NODE_TAB_2048, "game", "2048", "key");
                    }
                    return (c, false);
                }
                0x33 => {
                    let c = state.switch_tab(GameTab::Gomoku);
                    if c {
                        state.sem_log.log_human(ts, NODE_TAB_GOMOKU, "game", "gomoku", "key");
                    }
                    return (c, false);
                }
                _ => {}
            }
        }
        if !repeat && vk == VK_TAB {
            let next = if mods & MOD_SHIFT != 0 {
                state.tab.prev()
            } else {
                state.tab.next()
            };
            let changed = state.switch_tab(next);
            if changed {
                state.sem_log.log_human(ts, NID_APP_CTL, "game", next.slug(), "Tab");
            }
            return (changed, next == GameTab::Tetris);
        }

        if !repeat && vk == VK_RETURN && state.focused_node != ArcadeState::default_board_node(state.tab) {
            let (out, rclk) =
                handle_semantic_act_with_clock(state, state.focused_node, SemanticAction::Invoke);
            if out == SemanticOutcome::Ok {
                state.sem_log.log_human(ts, state.focused_node, "key.invoke", state.tab.slug(), "Enter");
                return (true, rclk);
            }
        }

        if !repeat && ascii == Some(b'n') {
            let changed = state.new_game();
            state.sem_log.log_human(ts, NODE_BTN_NEW_GAME, "new", state.tab.slug(), "key N");
            return (changed, state.tab == GameTab::Tetris);
        }

        match state.tab {
            GameTab::Tetris => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => {
                    let c = state.apply_hit(HitTarget::TetrisLeft);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.move", "left", "key");
                    }
                    (c, false)
                }
                (VK_RIGHT, _) | (_, Some(b'd')) => {
                    let c = state.apply_hit(HitTarget::TetrisRight);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.move", "right", "key");
                    }
                    (c, false)
                }
                (VK_DOWN, _) | (_, Some(b's')) => {
                    let c = state.apply_hit(HitTarget::TetrisSoftDrop);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.soft", "down", "key");
                    }
                    (c, true)
                }
                (VK_UP, _) | (_, Some(b'w')) | (_, Some(b'x')) | (_, Some(b'r')) if !repeat => {
                    let c = state.apply_hit(HitTarget::TetrisRotate);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.rotate", "cw", "key");
                    }
                    (c, false)
                }
                (_, Some(b'z')) if !repeat => {
                    state.clear_status_overrides();
                    let c = state.tetris.rotate(false);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.rotate", "ccw", "key");
                    }
                    (c, false)
                }
                (VK_SPACE, _) if !repeat => {
                    let c = state.apply_hit(HitTarget::TetrisHardDrop);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.drop", "hard", &format!("score={}", state.tetris.score));
                    }
                    (c, true)
                }
                (_, Some(b'c')) if !repeat => {
                    let c = state.apply_hit(HitTarget::TetrisHold);
                    if c {
                        state.sem_log.log_human(ts, NODE_TETRIS_BOARD, "tetris.hold", "piece", "key");
                    }
                    (c, false)
                }
                (VK_RETURN, _) if !repeat => {
                    if state.tetris.game_over {
                        (state.new_game(), true)
                    } else if state.tetris.paused {
                        (state.apply_hit(HitTarget::HeaderAction1), true)
                    } else {
                        (false, false)
                    }
                }
                (VK_ESCAPE, _) | (_, Some(b'p')) if !repeat => {
                    state.focused_node = ArcadeState::default_board_node(GameTab::Tetris);
                    let c = state.apply_hit(HitTarget::HeaderAction1);
                    if c {
                        state.sem_log.log_human(ts, NODE_BTN_HEADER_ACT1, "pause", "tetris", if state.tetris.paused { "paused" } else { "resumed" });
                    }
                    (c, true)
                }
                _ => (false, false),
            },
            GameTab::Game2048 => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => {
                    let c = state.apply_hit(HitTarget::Move2048(Dir2048::Left));
                    if c {
                        state.sem_log.log_human(ts, NODE_2048_BOARD, "2048.move", "left", &format!("score={}", state.g2048.score));
                    }
                    (c, false)
                }
                (VK_RIGHT, _) | (_, Some(b'd')) => {
                    let c = state.apply_hit(HitTarget::Move2048(Dir2048::Right));
                    if c {
                        state.sem_log.log_human(ts, NODE_2048_BOARD, "2048.move", "right", &format!("score={}", state.g2048.score));
                    }
                    (c, false)
                }
                (VK_UP, _) | (_, Some(b'w')) => {
                    let c = state.apply_hit(HitTarget::Move2048(Dir2048::Up));
                    if c {
                        state.sem_log.log_human(ts, NODE_2048_BOARD, "2048.move", "up", &format!("score={}", state.g2048.score));
                    }
                    (c, false)
                }
                (VK_DOWN, _) | (_, Some(b's')) => {
                    let c = state.apply_hit(HitTarget::Move2048(Dir2048::Down));
                    if c {
                        state.sem_log.log_human(ts, NODE_2048_BOARD, "2048.move", "down", &format!("score={}", state.g2048.score));
                    }
                    (c, false)
                }
                (VK_BACK, _) | (_, Some(b'u')) | (_, Some(b'z')) => {
                    let c = state.apply_hit(HitTarget::HeaderAction1);
                    if c {
                        state.sem_log.log_human(ts, NODE_BTN_HEADER_ACT1, "2048.undo", "board", "key");
                    }
                    (c, false)
                }
                (VK_RETURN, _) if !repeat && state.g2048.game_over => (state.new_game(), false),
                (VK_ESCAPE, _) if !repeat => {
                    let def = ArcadeState::default_board_node(GameTab::Game2048);
                    if state.focused_node != def {
                        state.focused_node = def;
                        (true, false)
                    } else {
                        (false, false)
                    }
                }
                _ => (false, false),
            },
            GameTab::Gomoku => match (vk, ascii) {
                (VK_LEFT, _) | (_, Some(b'a')) => {
                    state.gomoku.move_cursor(0, -1);
                    state.focused_node = ArcadeState::default_board_node(GameTab::Gomoku);
                    state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.cursor", "left", "key");
                    (true, false)
                }
                (VK_RIGHT, _) | (_, Some(b'd')) => {
                    state.gomoku.move_cursor(0, 1);
                    state.focused_node = ArcadeState::default_board_node(GameTab::Gomoku);
                    state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.cursor", "right", "key");
                    (true, false)
                }
                (VK_UP, _) | (_, Some(b'w')) => {
                    state.gomoku.move_cursor(-1, 0);
                    state.focused_node = ArcadeState::default_board_node(GameTab::Gomoku);
                    state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.cursor", "up", "key");
                    (true, false)
                }
                (VK_DOWN, _) | (_, Some(b's')) => {
                    state.gomoku.move_cursor(1, 0);
                    state.focused_node = ArcadeState::default_board_node(GameTab::Gomoku);
                    state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.cursor", "down", "key");
                    (true, false)
                }
                (VK_SPACE, _) | (VK_RETURN, _) => {
                    if state.gomoku.outcome != GomokuOutcome::Ongoing {
                        (state.new_game(), false)
                    } else {
                        let (r, c) = state.gomoku.cursor;
                        let coord = GomokuGame::coord_label(r, c);
                        let moved = state.apply_hit(HitTarget::GomokuCell(r, c));
                        if moved {
                            state.sem_log.log_human(ts, NODE_GOMOKU_BOARD, "gomoku.play", &coord, "key");
                        }
                        (moved, false)
                    }
                }
                (_, Some(b'h')) => {
                    let c = state.apply_hit(HitTarget::GomokuHint);
                    if c {
                        state.sem_log.log_human(ts, NODE_BTN_G_HINT, "gomoku.hint", "board", "key");
                    }
                    (c, false)
                }
                (VK_BACK, _) | (_, Some(b'u')) | (_, Some(b'z')) => {
                    let c = state.apply_hit(HitTarget::GomokuUndo);
                    if c {
                        state.sem_log.log_human(ts, NODE_BTN_G_UNDO, "gomoku.undo", "board", "key");
                    }
                    (c, false)
                }
                (VK_ESCAPE, _) if !repeat => {
                    if state.gomoku.clear_hint() {
                        (true, false)
                    } else {
                        let def = ArcadeState::default_board_node(GameTab::Gomoku);
                        if state.focused_node != def {
                            state.focused_node = def;
                            (true, false)
                        } else {
                            (false, false)
                        }
                    }
                }
                _ => (false, false),
            },
        }
    }

    fn sync_semantic(
        client: &mut GuiClient,
        win: &ShmWindow,
        state: &ArcadeState,
        semantic_hash: &mut u64,
    ) {
        build_semantic_tree(state, win.active).commit_if_changed(client, win, semantic_hash);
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
        let (scores, loaded_disk) = load_scores();
        let mut state = ArcadeState::new(seed, scores);
        if loaded_disk {
            state.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "scores.load",
                SCORES_PATH_STR,
                "restored",
            );
        }
        let mut ptr = PointerState::default();
        let mut drag: Option<(i32, i32)> = None;
        let mut last_drop_ns = syscall::clock_ns();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw(&mut client, &mut win, &font, &state, ptr);
        sync_semantic(&mut client, &win, &state, &mut semantic_hash);
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        flush_scores(&mut state, LogActor::App);
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        flush_scores(&mut state, LogActor::Human);
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&state, win.active);
                        let act_id = act.act_id;
                        let mut meta = crate::semantic::SemanticActionMeta::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("arcadepack"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, m) =
                                    handle_semantic_act_with_meta(&mut state, nid, action);
                                meta = m;
                                outcome
                            },
                        );
                        let inner_logs = core::mem::replace(&mut state.sem_log, log_for_dispatch);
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
                            if meta.reset_tetris_clock {
                                last_drop_ns = syscall::clock_ns();
                            }
                            if meta.save_scores_now {
                                flush_scores(&mut state, LogActor::Agent);
                            }
                            redraw = true;
                        }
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
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            flush_scores(&mut state, LogActor::Human);
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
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
                                flush_scores(&mut state, LogActor::Human);
                                log_exit(&mut state, &mut client, win.wid, "close_button");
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
                                    let changed = state.apply_hit(target);
                                    if changed {
                                        log_human_hit(&mut state, target);
                                    }
                                    state.focused_node = ArcadeState::default_board_node(state.tab);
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

            flush_scores(&mut state, LogActor::App);

            if redraw {
                draw(&mut client, &mut win, &font, &state, ptr);
                sync_semantic(&mut client, &win, &state, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                sync_semantic(&mut client, &win, &state, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            }

            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::ArcadeState::new(
            semantic::SCHEMA_DEFAULT_SEED,
            engine::HighScores::default(),
        );
        println!("{}", semantic::schema_json(&st, true));
    }
}
