//! FreeModOS Chess — Native `uitk` desktop chess application with complete rules,
//! alpha-beta minimax AI, opening detector, built-in tactical presets, PGN export,
//! and full OS-native Semantic UI + `OP_SEMANTIC_ACT` support.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod semantic;
mod sprites;
mod ui_state;

#[cfg(target_os = "none")]
mod render;

#[cfg(target_os = "none")]
mod app {
    use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{ChessGame, PieceKind, PresetKind};
    use crate::layout::{self, Hit, InspectorTab, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::render::{self, ViewState};
    use crate::semantic;
    use crate::ui_state::{FocusArea, UiState};

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn hit_log_info(hit: Hit) -> (u32, &'static str, &'static str) {
        match hit {
            Hit::Square(sq) => (semantic::NODE_SQUARE_BASE + sq.0 as u32, "click", "square"),
            Hit::PromoteChoice(_) => (semantic::NODE_PROMO_BASE, "promote", "pawn"),
            Hit::PromoteCancel => (semantic::NODE_PROMO_DIALOG, "cancel", "promotion"),
            Hit::ModeAiBlack => (semantic::NODE_BTN_MODE_AI_W, "mode", "ai_black"),
            Hit::ModeAiWhite => (semantic::NODE_BTN_MODE_AI_B, "mode", "ai_white"),
            Hit::ModeTwoPlayer => (semantic::NODE_BTN_MODE_2P, "mode", "two_player"),
            Hit::Depth(d) => (
                semantic::NODE_BTN_DEPTH_1 + d.saturating_sub(1) as u32,
                "depth",
                "ai_depth",
            ),
            Hit::Tab(InspectorTab::Moves) => (semantic::NODE_TAB_MOVES, "tab", "Moves"),
            Hit::Tab(InspectorTab::Openings) => (semantic::NODE_TAB_OPENINGS, "tab", "Openings"),
            Hit::Tab(InspectorTab::Pgn) => (semantic::NODE_TAB_PGN, "tab", "PGN"),
            Hit::ScrollUp => (semantic::NODE_BTN_SCROLL_UP, "scroll", "moves_up"),
            Hit::ScrollDown => (semantic::NODE_BTN_SCROLL_DOWN, "scroll", "moves_down"),
            Hit::Preset(p) => (semantic::NODE_PRESET_BASE, "preset", p.id()),
            Hit::MoveInput => (semantic::NODE_INPUT_MOVE, "focus", "move_input"),
            Hit::BtnPlayMove => (semantic::NODE_BTN_PLAY_MOVE, "play_move", "move_input"),
            Hit::BtnNew => (semantic::NODE_BTN_NEW, "new", "game"),
            Hit::BtnUndo => (semantic::NODE_BTN_UNDO, "undo", "move"),
            Hit::BtnHint => (semantic::NODE_BTN_HINT, "hint", "ai"),
            Hit::BtnFlip => (semantic::NODE_BTN_FLIP, "flip", "board"),
            Hit::BtnAiMove => (semantic::NODE_BTN_AI_MOVE, "ai_move", "ai"),
            Hit::BtnPgn => (semantic::NODE_BTN_PGN, "export_pgn", "pgn"),
            Hit::BtnSave => (semantic::NODE_BTN_SAVE, "save", "state"),
            Hit::BtnTheme => (semantic::NODE_BTN_THEME, "theme", "board"),
        }
    }

    const APP_ROOT_DIR: &str = "/home/.appdata";
    const APP_DATA_DIR: &str = "/home/.appdata/chess";
    const STATE_PATH: &str = "/home/.appdata/chess/state.txt";
    const PGN_PATH: &str = "/home/.appdata/chess/export.pgn";

    fn ensure_dir(path: &str) {
        match syscall::mkdir(path.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => {}
            Err(_) => {}
        }
    }

    fn read_text_file(path: &str, max_bytes: usize) -> Option<String> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len() + n > max_bytes {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    out.extend_from_slice(&buf[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        String::from_utf8(out).ok()
    }

    fn write_text_file(path: &str, data: &str) -> bool {
        ensure_dir(APP_ROOT_DIR);
        ensure_dir(APP_DATA_DIR);
        let Ok(fd) = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) else {
            return false;
        };
        let ok = io::write_all(fd, data.as_bytes()).is_ok();
        let closed = syscall::close(fd).is_ok();
        ok && closed
    }

    struct App {
        ui: UiState,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn load_or_new() -> Self {
            let ts = now_ms();
            let mut ui = if let Some(raw) = read_text_file(STATE_PATH, 32_768) {
                if let Some(restored) = ChessGame::deserialize_state(&raw) {
                    let mut u = UiState::from_game(
                        restored,
                        String::from("Restored saved game from /home/.appdata/chess"),
                    );
                    u.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "state.load",
                        STATE_PATH,
                        &format!("{} plies", u.game.history.len()),
                    );
                    u
                } else {
                    let mut u = UiState::new_default();
                    u.sem_log
                        .log_error(ts, 0, "state.load", STATE_PATH, "corrupt saved state");
                    u
                }
            } else {
                UiState::new_default()
            };
            ui.sem_log.record(
                ts,
                semantic::NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "chess",
                &format!("preset={} D{}", ui.game.preset.id(), ui.game.ai_depth),
            );

            Self {
                ui,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.ui.sem_log.record(
                now_ms(),
                semantic::NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "chess",
                reason,
            );
            let _ = self.ui.sem_log.flush_to_os(client, wid);
        }

        fn save_state_silent(&mut self, actor: LogActor) -> bool {
            let ts = now_ms();
            let data = self.ui.game.serialize_state();
            let ok = write_text_file(STATE_PATH, &data);
            if ok {
                self.ui.dirty = false;
                self.ui.sem_log.log_file(
                    ts,
                    actor,
                    "state.save",
                    STATE_PATH,
                    &format!("{}B {} plies", data.len(), self.ui.game.history.len()),
                );
            } else {
                self.ui.sem_log.log_error(
                    ts,
                    semantic::NODE_BTN_SAVE,
                    "state.save",
                    STATE_PATH,
                    "write failed",
                );
            }
            ok
        }

        fn flush_side_effects(&mut self, actor: LogActor) {
            let ts = now_ms();
            if self.ui.pending_export_pgn {
                self.ui.pending_export_pgn = false;
                let pgn = self.ui.game.export_pgn();
                let file_ok = write_text_file(PGN_PATH, &pgn);
                let clip_ok =
                    uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, pgn.as_bytes()).is_ok();
                self.ui.tab = InspectorTab::Pgn;
                if file_ok {
                    self.ui.sem_log.log_file(
                        ts,
                        actor,
                        "pgn.export",
                        PGN_PATH,
                        &format!("{}B clip={}", pgn.len(), clip_ok),
                    );
                } else {
                    self.ui.sem_log.log_error(
                        ts,
                        semantic::NODE_BTN_PGN,
                        "pgn.export",
                        PGN_PATH,
                        "write failed",
                    );
                }
                self.ui.status_msg = match (file_ok, clip_ok) {
                    (true, true) => String::from("PGN saved to export.pgn & copied to clipboard"),
                    (true, false) => String::from("PGN saved to /home/.appdata/chess/export.pgn"),
                    (false, true) => String::from("PGN copied to clipboard"),
                    (false, false) => String::from("PGN ready in Inspector panel"),
                };
            }
            if self.ui.pending_save {
                self.ui.pending_save = false;
                if self.save_state_silent(actor) {
                    self.ui.status_msg =
                        String::from("Saved game to /home/.appdata/chess/state.txt");
                } else {
                    self.ui.status_msg =
                        String::from("Could not write /home/.appdata/chess/state.txt");
                }
            } else if self.ui.dirty {
                let _ = self.save_state_silent(actor);
            }
        }

        fn publish_semantics(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.ui);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn maybe_ai_reply(
            &mut self,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            if self.ui.take_pending_ai_reply() {
                // Show human's move immediately before AI thinks
                self.draw(client, win, font);
                if self.ui.perform_ai_move("AI replied") {
                    self.ui.sem_log.log_state(
                        now_ms(),
                        "ai.reply",
                        "board",
                        &self.ui.status_msg,
                    );
                    self.flush_side_effects(LogActor::App);
                }
            }
        }

        fn handle_hit(
            &mut self,
            hit: Hit,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            let (nid, verb, target) = hit_log_info(hit);
            let _ = self.ui.apply_hit(hit);
            self.ui
                .sem_log
                .log_human(now_ms(), nid, verb, target, &self.ui.status_msg);
            self.flush_side_effects(LogActor::Human);
            self.maybe_ai_reply(client, win, font);
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) -> bool {
            // Promotion modal shortcuts take highest priority
            if self.ui.pending_promo.is_some() {
                if vk == VK_ESCAPE {
                    self.handle_hit(Hit::PromoteCancel, client, win, font);
                    return true;
                }
                if vk == VK_RETURN || vk == VK_SPACE {
                    self.handle_hit(Hit::PromoteChoice(PieceKind::Queen), client, win, font);
                    return true;
                }
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    let choice = match ch.to_ascii_lowercase() {
                        b'q' => Some(PieceKind::Queen),
                        b'r' => Some(PieceKind::Rook),
                        b'b' => Some(PieceKind::Bishop),
                        b'n' => Some(PieceKind::Knight),
                        _ => None,
                    };
                    if let Some(kind) = choice {
                        self.handle_hit(Hit::PromoteChoice(kind), client, win, font);
                        return true;
                    }
                }
                return false;
            }

            // Global Ctrl shortcuts work regardless of focus area
            if mods & MOD_CTRL != 0 {
                match vk {
                    0x5A => {
                        // Ctrl+Z -> Undo
                        self.handle_hit(Hit::BtnUndo, client, win, font);
                        return true;
                    }
                    0x53 => {
                        // Ctrl+S -> Save
                        self.handle_hit(Hit::BtnSave, client, win, font);
                        return true;
                    }
                    0x46 | 0x4C => {
                        // Ctrl+F / Ctrl+L -> Focus Move Input
                        self.handle_hit(Hit::MoveInput, client, win, font);
                        return true;
                    }
                    0x55 if self.ui.focus == FocusArea::MoveInput => {
                        // Ctrl+U -> Clear Move Input
                        self.ui.move_input.clear();
                        self.ui.status_msg = String::from("Move input cleared");
                        return true;
                    }
                    _ => return false,
                }
            }

            // Tab / Shift+Tab focus switching across Board -> MoveInput -> Inspector
            if vk == VK_TAB {
                let reverse = (mods & MOD_SHIFT) != 0;
                self.ui.cycle_focus(reverse);
                self.ui.sem_log.log_human(
                    now_ms(),
                    semantic::NID_APP_CTL,
                    "focus_cycle",
                    "tab",
                    &self.ui.status_msg,
                );
                return true;
            }

            // Dedicated text-editing handling while Move Input is focused
            if self.ui.focus == FocusArea::MoveInput {
                match vk {
                    VK_ESCAPE => {
                        if !self.ui.move_input.is_empty() {
                            self.ui.move_input.clear();
                            self.ui.status_msg = String::from("Move input cleared");
                        } else {
                            self.ui.focus = FocusArea::Board;
                            self.ui.status_msg = String::from("Returned focus to chessboard");
                        }
                        self.ui.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_INPUT_MOVE,
                            "edit",
                            "move_input",
                            &self.ui.status_msg,
                        );
                        return true;
                    }
                    VK_RETURN => {
                        self.handle_hit(Hit::BtnPlayMove, client, win, font);
                        return true;
                    }
                    VK_BACK | VK_DELETE => {
                        if self.ui.pop_move_input_char() {
                            self.ui.sem_log.log_human(
                                now_ms(),
                                semantic::NODE_INPUT_MOVE,
                                "edit",
                                "move_input",
                                &self.ui.move_input,
                            );
                            return true;
                        }
                        return false;
                    }
                    _ => {
                        if let Some(ch) = vk_to_ascii(vk, mods) {
                            let c = ch as char;
                            if c.is_ascii_alphanumeric()
                                || matches!(c, '-' | '=' | '+' | '#' | '/' | ' ')
                            {
                                self.ui.push_move_input_char(c);
                                self.ui.sem_log.log_human(
                                    now_ms(),
                                    semantic::NODE_INPUT_MOVE,
                                    "edit",
                                    "move_input",
                                    &self.ui.move_input,
                                );
                                return true;
                            }
                        }
                        return false;
                    }
                }
            }

            // Inspector keyboard navigation (Left/Right tabs, Up/Down scroll/preset, Enter load)
            if self.ui.focus == FocusArea::Inspector {
                match vk {
                    VK_ESCAPE => {
                        self.ui.focus = FocusArea::Board;
                        self.ui.status_msg = String::from("Returned focus to chessboard");
                        return true;
                    }
                    VK_LEFT => {
                        let prev = match self.ui.tab {
                            InspectorTab::Moves => InspectorTab::Pgn,
                            InspectorTab::Openings => InspectorTab::Moves,
                            InspectorTab::Pgn => InspectorTab::Openings,
                        };
                        self.handle_hit(Hit::Tab(prev), client, win, font);
                        return true;
                    }
                    VK_RIGHT => {
                        let next = match self.ui.tab {
                            InspectorTab::Moves => InspectorTab::Openings,
                            InspectorTab::Openings => InspectorTab::Pgn,
                            InspectorTab::Pgn => InspectorTab::Moves,
                        };
                        self.handle_hit(Hit::Tab(next), client, win, font);
                        return true;
                    }
                    VK_UP => {
                        match self.ui.tab {
                            InspectorTab::Moves => self.handle_hit(Hit::ScrollUp, client, win, font),
                            InspectorTab::Openings => {
                                let len = PresetKind::ALL.len();
                                self.ui.preset_cursor = (self.ui.preset_cursor + len - 1) % len;
                                let p = PresetKind::ALL[self.ui.preset_cursor];
                                self.ui.status_msg = format!("Selected preset: {} (Enter to load)", p.title());
                            }
                            InspectorTab::Pgn => {}
                        }
                        return true;
                    }
                    VK_DOWN => {
                        match self.ui.tab {
                            InspectorTab::Moves => {
                                self.handle_hit(Hit::ScrollDown, client, win, font)
                            }
                            InspectorTab::Openings => {
                                self.ui.preset_cursor =
                                    (self.ui.preset_cursor + 1) % PresetKind::ALL.len();
                                let p = PresetKind::ALL[self.ui.preset_cursor];
                                self.ui.status_msg = format!("Selected preset: {} (Enter to load)", p.title());
                            }
                            InspectorTab::Pgn => {}
                        }
                        return true;
                    }
                    VK_RETURN | VK_SPACE => {
                        match self.ui.tab {
                            InspectorTab::Openings => {
                                let preset = PresetKind::ALL
                                    .get(self.ui.preset_cursor)
                                    .copied()
                                    .unwrap_or(PresetKind::Standard);
                                self.handle_hit(Hit::Preset(preset), client, win, font);
                            }
                            InspectorTab::Pgn => {
                                self.handle_hit(Hit::BtnPgn, client, win, font);
                            }
                            InspectorTab::Moves => {}
                        }
                        return true;
                    }
                    _ => {}
                }
            }

            // Board navigation keys
            match vk {
                VK_ESCAPE => {
                    self.ui.clear_selection();
                    self.ui.hint = None;
                    self.ui.cursor = None;
                    self.ui.status_msg = String::from("Cleared selection");
                    return true;
                }
                VK_LEFT => {
                    self.ui.move_cursor(-1, 0);
                    self.ui.sem_log.log_human(
                        now_ms(),
                        semantic::NODE_BOARD_FEN,
                        "cursor",
                        "left",
                        &self.ui.status_msg,
                    );
                    return true;
                }
                VK_RIGHT => {
                    self.ui.move_cursor(1, 0);
                    self.ui.sem_log.log_human(
                        now_ms(),
                        semantic::NODE_BOARD_FEN,
                        "cursor",
                        "right",
                        &self.ui.status_msg,
                    );
                    return true;
                }
                VK_UP => {
                    self.ui.move_cursor(0, 1);
                    self.ui.sem_log.log_human(
                        now_ms(),
                        semantic::NODE_BOARD_FEN,
                        "cursor",
                        "up",
                        &self.ui.status_msg,
                    );
                    return true;
                }
                VK_DOWN => {
                    self.ui.move_cursor(0, -1);
                    self.ui.sem_log.log_human(
                        now_ms(),
                        semantic::NODE_BOARD_FEN,
                        "cursor",
                        "down",
                        &self.ui.status_msg,
                    );
                    return true;
                }
                VK_RETURN | VK_SPACE => {
                    if let Some(sq) = self.ui.cursor {
                        if self.ui.click_square(sq) {
                            self.ui.pending_ai_reply = true;
                        }
                        self.ui.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_SQUARE_BASE + sq.0 as u32,
                            "key_select",
                            "square",
                            &self.ui.status_msg,
                        );
                        self.flush_side_effects(LogActor::Human);
                        self.maybe_ai_reply(client, win, font);
                        return true;
                    }
                    return false;
                }
                _ => {}
            }

            // Quick single-key shortcuts when not typing in Move Input
            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'/' | b'm' => self.handle_hit(Hit::MoveInput, client, win, font),
                b'n' => self.handle_hit(Hit::BtnNew, client, win, font),
                b'u' => self.handle_hit(Hit::BtnUndo, client, win, font),
                b'h' => self.handle_hit(Hit::BtnHint, client, win, font),
                b'f' => self.handle_hit(Hit::BtnFlip, client, win, font),
                b'a' => self.handle_hit(Hit::BtnAiMove, client, win, font),
                b'p' => self.handle_hit(Hit::BtnPgn, client, win, font),
                b's' => self.handle_hit(Hit::BtnSave, client, win, font),
                b't' => self.handle_hit(Hit::BtnTheme, client, win, font),
                b'1' => self.handle_hit(Hit::Depth(1), client, win, font),
                b'2' => self.handle_hit(Hit::Depth(2), client, win, font),
                b'3' => self.handle_hit(Hit::Depth(3), client, win, font),
                _ => return false,
            }
            true
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            let vs = ViewState {
                game: &self.ui.game,
                selected: self.ui.selected,
                legal_targets: &self.ui.legal_targets,
                hint: self.ui.hint,
                cursor: self.ui.cursor,
                pending_promo: self.ui.pending_promo,
                tab: self.ui.tab,
                move_scroll: self.ui.move_scroll,
                preset_cursor: self.ui.preset_cursor,
                focus: self.ui.focus,
                move_input: &self.ui.move_input,
                hover: self.hover,
                status_msg: &self.ui.status_msg,
                window_active: win.active,
            };
            render::paint(&mut surf, font, &vs);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantics(client, win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = syscall::clock_ns();
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let font = Font8x16::embedded();
        let mut app = App::load_or_new();
        // Run initial opening evaluation so the eval bar & telemetry are immediately populated
        let _ = app.ui.game.run_ai_search();

        // Allow launcher terminal command echo to settle cleanly before opening the window
        if start_ns > 0 {
            let target_ns = start_ns.saturating_add(1_500_000_000);
            for _ in 0..80 {
                if syscall::clock_ns() >= target_ns {
                    break;
                }
                let _ = syscall::sleep_ticks(2);
            }
        }

        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "FreeModOS Chess",
        ) else {
            return 2;
        };
        app.draw(&mut client, &mut win, &font);
        let _ = app.ui.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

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
                        app.save_state_silent(LogActor::Human);
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.hover = None;
                            app.pressed = None;
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.ui);
                        let mut log = core::mem::replace(
                            &mut app.ui.sem_log,
                            SemanticLogger::new("chess"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| semantic::handle_semantic_act(&mut app.ui, nid, action),
                        );
                        let domain_log = core::mem::replace(&mut app.ui.sem_log, log);
                        semantic::merge_semantic_log(&mut app.ui.sem_log, &domain_log);
                        if handled {
                            app.flush_side_effects(LogActor::Agent);
                            app.maybe_ai_reply(&mut client, &mut win, &font);
                            redraw = true;
                        }
                        let _ = app.ui.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.save_state_silent(LogActor::Human);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, &mut client, &mut win, &font);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.save_state_silent(LogActor::Human);
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                                continue;
                            }
                            let hit = layout::hit_test(
                                p.x,
                                p.y,
                                app.ui.game.flipped,
                                app.ui.tab,
                                app.ui.pending_promo.is_some(),
                            );
                            app.hover = hit;
                            app.pressed = hit;
                            if let Some(target) = hit {
                                app.handle_hit(target, &mut client, &mut win, &font);
                                app.pressed = None;
                                redraw = true;
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    app.publish_semantics(&mut client, &win);
                                    last_win_pos = (win.x, win.y);
                                }
                            } else {
                                let hit = layout::hit_test(
                                    p.x,
                                    p.y,
                                    app.ui.game.flipped,
                                    app.ui.tab,
                                    app.ui.pending_promo.is_some(),
                                );
                                if app.hover != hit {
                                    app.hover = hit;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag = None;
                            app.pressed = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if app.ui.tab == InspectorTab::Moves
                                && layout::INSPECTOR_BODY.contains_point(p.x, p.y)
                            {
                                if p.wheel > 0 {
                                    app.ui.scroll_up(1);
                                    app.ui.sem_log.log_human(
                                        now_ms(),
                                        semantic::NODE_MOVES_SCROLL,
                                        "scroll",
                                        "Move History",
                                        "up",
                                    );
                                } else if p.wheel < 0 {
                                    app.ui.scroll_down(1);
                                    app.ui.sem_log.log_human(
                                        now_ms(),
                                        semantic::NODE_MOVES_SCROLL,
                                        "scroll",
                                        "Move History",
                                        "down",
                                    );
                                }
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                app.publish_semantics(&mut client, &win);
                last_win_pos = (win.x, win.y);
            }
            let _ = app.ui.sem_log.flush_to_os(&mut client, win.wid);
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
