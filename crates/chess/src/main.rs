//! FreeModOS Chess — Native `uitk` desktop chess application with complete rules,
//! alpha-beta minimax AI, opening detector, built-in tactical presets, and PGN export.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod sprites;

#[cfg(target_os = "none")]
mod render;

#[cfg(target_os = "none")]
mod app {
    use abi::{Errno, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
    use alloc::format;
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_DOWN, VK_ESCAPE, VK_LEFT,
        VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };
    const VK_F4: u16 = 0x73;

    use crate::engine::{
        format_eval_cp, ChessGame, ChessMove, GameOutcome, OpponentMode, PieceKind, PresetKind,
        Square,
    };
    use crate::layout::{self, Hit, InspectorTab, HEIGHT, WIDTH, WIN_X, WIN_Y};
    use crate::render::{self, ViewState};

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
        game: ChessGame,
        selected: Option<Square>,
        legal_targets: Vec<ChessMove>,
        hint: Option<ChessMove>,
        cursor: Option<Square>,
        pending_promo: Option<(Square, Square)>,
        tab: InspectorTab,
        move_scroll: usize,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        status_msg: String,
    }

    impl App {
        fn load_or_new() -> Self {
            let (game, status_msg) = if let Some(raw) = read_text_file(STATE_PATH, 32_768) {
                if let Some(restored) = ChessGame::deserialize_state(&raw) {
                    (
                        restored,
                        String::from("Restored saved game from /home/.appdata/chess"),
                    )
                } else {
                    (
                        ChessGame::from_preset(PresetKind::Italian),
                        String::from("Italian Game ready — click a piece or press AI Move"),
                    )
                }
            } else {
                (
                    ChessGame::from_preset(PresetKind::Italian),
                    String::from("Italian Game ready — click a piece or press AI Move"),
                )
            };

            let mut app = Self {
                game,
                selected: None,
                legal_targets: Vec::new(),
                hint: None,
                cursor: None,
                pending_promo: None,
                tab: InspectorTab::Moves,
                move_scroll: 0,
                hover: None,
                pressed: None,
                drag: None,
                status_msg,
            };
            app.scroll_moves_to_end();
            app
        }

        fn save_state_silent(&self) -> bool {
            let data = self.game.serialize_state();
            write_text_file(STATE_PATH, &data)
        }

        fn export_pgn(&mut self) {
            let pgn = self.game.export_pgn();
            let file_ok = write_text_file(PGN_PATH, &pgn);
            let clip_ok = uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, pgn.as_bytes()).is_ok();
            self.tab = InspectorTab::Pgn;
            self.status_msg = match (file_ok, clip_ok) {
                (true, true) => String::from("PGN saved to export.pgn & copied to clipboard"),
                (true, false) => String::from("PGN saved to /home/.appdata/chess/export.pgn"),
                (false, true) => String::from("PGN copied to clipboard"),
                (false, false) => String::from("PGN ready in Inspector panel"),
            };
        }

        fn clear_selection(&mut self) {
            self.selected = None;
            self.legal_targets.clear();
            self.pending_promo = None;
        }

        fn scroll_moves_to_end(&mut self) {
            let rows = (self.game.history.len() + 1) / 2;
            self.move_scroll = rows.saturating_sub(layout::MOVE_ROWS_VISIBLE);
        }

        fn select_square(&mut self, sq: Square) {
            if self.game.outcome().is_over() {
                self.clear_selection();
                return;
            }
            if let Some(piece) = self.game.position.piece_at(sq) {
                if piece.side == self.game.position.side_to_move {
                    let targets = self.game.legal_moves_from(sq);
                    if !targets.is_empty() {
                        self.selected = Some(sq);
                        self.legal_targets = targets;
                        self.status_msg = format!(
                            "Selected {} ({} legal moves)",
                            sq.to_string_alg(),
                            self.legal_targets.len()
                        );
                        return;
                    }
                }
            }
            self.clear_selection();
        }

        /// Attempts a human move or square selection. Returns `true` if a move was committed.
        fn click_square(&mut self, sq: Square) -> bool {
            if self.game.outcome().is_over() {
                self.status_msg = String::from("Game over — press New or pick an Opening");
                return false;
            }

            // If we already have a selected piece and clicked a legal target square
            if let Some(from) = self.selected {
                if from == sq {
                    self.clear_selection();
                    self.status_msg = String::from("Selection cleared");
                    return false;
                }
                let matching: Vec<ChessMove> = self
                    .legal_targets
                    .iter()
                    .copied()
                    .filter(|m| m.to == sq)
                    .collect();
                if matching.len() > 1 && matching[0].promotion.is_some() {
                    self.pending_promo = Some((from, sq));
                    self.status_msg = String::from("Choose promotion piece (Q / R / B / N)");
                    return false;
                } else if let Some(&mv) = matching.first() {
                    return self.commit_move(mv, "Played");
                }
            }

            // Otherwise try selecting this square
            self.select_square(sq);
            false
        }

        fn commit_move(&mut self, mv: ChessMove, prefix: &str) -> bool {
            match self.game.play_move(mv) {
                Ok(san) => {
                    self.clear_selection();
                    self.hint = None;
                    self.scroll_moves_to_end();
                    self.save_state_silent();
                    self.status_msg = match self.game.outcome() {
                        GameOutcome::Checkmate(w) => format!("{prefix} {san} — Checkmate! {} wins", w.name()),
                        GameOutcome::DrawStalemate => format!("{prefix} {san} — Stalemate"),
                        GameOutcome::DrawFiftyMove => format!("{prefix} {san} — Draw (50-move rule)"),
                        GameOutcome::DrawRepetition => format!("{prefix} {san} — Draw (3x repetition)"),
                        GameOutcome::DrawInsufficientMaterial => {
                            format!("{prefix} {san} — Draw (insufficient material)")
                        }
                        GameOutcome::Ongoing => format!(
                            "{prefix} {san}  •  Eval {}",
                            format_eval_cp(self.game.last_eval_cp)
                        ),
                    };
                    true
                }
                Err(e) => {
                    self.status_msg = e.to_string();
                    false
                }
            }
        }

        fn perform_ai_move(&mut self, label: &str) -> bool {
            if self.game.outcome().is_over() {
                return false;
            }
            let res = self.game.run_ai_search();
            if let Some(mv) = res.best_move {
                if self.commit_move(mv, label) {
                    if !self.game.outcome().is_over() {
                        if let Some(last) = self.game.history.last() {
                            self.status_msg = format!(
                                "{label} {} (D{}, {} nodes, Eval {})",
                                last.san,
                                res.depth,
                                res.nodes,
                                format_eval_cp(res.white_cp)
                            );
                        }
                    }
                    return true;
                }
            }
            false
        }

        fn maybe_ai_reply(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            if !self.game.outcome().is_over()
                && self.game.mode.is_ai_side(self.game.position.side_to_move)
            {
                // Show human's move immediately before AI thinks
                self.draw(client, win, font);
                self.perform_ai_move("AI replied");
            }
        }

        fn compute_hint(&mut self) {
            if self.game.outcome().is_over() {
                self.status_msg = String::from("Game over — no hints available");
                return;
            }
            let res = self.game.run_ai_search();
            if let Some(mv) = res.best_move {
                let legal = self.game.position.legal_moves();
                let san = self.game.position.move_to_san(mv, &legal);
                self.hint = Some(mv);
                self.status_msg = format!(
                    "Hint: {} ({} -> {}, Eval {})",
                    san,
                    mv.from.to_string_alg(),
                    mv.to.to_string_alg(),
                    format_eval_cp(res.white_cp)
                );
            }
        }

        fn handle_hit(
            &mut self,
            hit: Hit,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) {
            match hit {
                Hit::PromoteChoice(kind) => {
                    if let Some((from, to)) = self.pending_promo.take() {
                        let mv = ChessMove {
                            from,
                            to,
                            promotion: Some(kind),
                            is_en_passant: false,
                            is_castle: false,
                        };
                        if self.commit_move(mv, "Promoted") {
                            self.maybe_ai_reply(client, win, font);
                        }
                    }
                }
                Hit::PromoteCancel => {
                    self.pending_promo = None;
                    self.status_msg = String::from("Promotion cancelled");
                }
                Hit::Square(sq) => {
                    self.cursor = None;
                    if self.click_square(sq) {
                        self.maybe_ai_reply(client, win, font);
                    }
                }
                Hit::ModeAiBlack => {
                    self.game.mode = OpponentMode::AiPlaysBlack;
                    self.game.flipped = false;
                    self.clear_selection();
                    self.save_state_silent();
                    self.status_msg = String::from("Mode: You play White vs Minimax AI");
                    self.maybe_ai_reply(client, win, font);
                }
                Hit::ModeAiWhite => {
                    self.game.mode = OpponentMode::AiPlaysWhite;
                    self.game.flipped = true;
                    self.clear_selection();
                    self.save_state_silent();
                    self.status_msg = String::from("Mode: You play Black vs Minimax AI");
                    self.maybe_ai_reply(client, win, font);
                }
                Hit::ModeTwoPlayer => {
                    self.game.mode = OpponentMode::TwoPlayer;
                    self.clear_selection();
                    self.save_state_silent();
                    self.status_msg = String::from("Mode: Local 2-Player pass & play");
                }
                Hit::Depth(d) => {
                    self.game.ai_depth = d.clamp(1, 3);
                    self.save_state_silent();
                    self.status_msg = format!("AI search depth set to Depth {}", self.game.ai_depth);
                }
                Hit::Tab(tab) => {
                    self.tab = tab;
                }
                Hit::ScrollUp => {
                    self.move_scroll = self.move_scroll.saturating_sub(2);
                }
                Hit::ScrollDown => {
                    let max_scroll = ((self.game.history.len() + 1) / 2)
                        .saturating_sub(layout::MOVE_ROWS_VISIBLE);
                    self.move_scroll = (self.move_scroll + 2).min(max_scroll);
                }
                Hit::Preset(preset) => {
                    self.game.load_preset(preset);
                    self.clear_selection();
                    self.hint = None;
                    self.scroll_moves_to_end();
                    self.tab = InspectorTab::Moves;
                    self.save_state_silent();
                    self.status_msg = format!("Loaded: {}", preset.title());
                    self.maybe_ai_reply(client, win, font);
                }
                Hit::BtnNew => {
                    self.game.load_preset(PresetKind::Standard);
                    self.clear_selection();
                    self.hint = None;
                    self.scroll_moves_to_end();
                    self.save_state_silent();
                    self.status_msg = String::from("Started new standard chess game");
                    self.maybe_ai_reply(client, win, font);
                }
                Hit::BtnUndo => {
                    let n = self.game.undo_turn();
                    self.clear_selection();
                    self.hint = None;
                    self.scroll_moves_to_end();
                    if n > 0 {
                        self.save_state_silent();
                        self.status_msg = format!("Undid {n} ply(s)");
                    } else {
                        self.status_msg = String::from("No moves to undo");
                    }
                }
                Hit::BtnHint => {
                    self.compute_hint();
                }
                Hit::BtnFlip => {
                    self.game.flipped = !self.game.flipped;
                    self.save_state_silent();
                    self.status_msg = if self.game.flipped {
                        String::from("Board flipped — Black at bottom")
                    } else {
                        String::from("Board flipped — White at bottom")
                    };
                }
                Hit::BtnAiMove => {
                    if self.perform_ai_move("AI played") {
                        self.maybe_ai_reply(client, win, font);
                    } else {
                        self.status_msg = String::from("Game is already over — press New");
                    }
                }
                Hit::BtnPgn => {
                    self.export_pgn();
                }
                Hit::BtnSave => {
                    if self.save_state_silent() {
                        self.status_msg = String::from("Saved game to /home/.appdata/chess/state.txt");
                    } else {
                        self.status_msg = String::from("Could not write /home/.appdata/chess/state.txt");
                    }
                }
                Hit::BtnTheme => {
                    self.game.board_theme = (self.game.board_theme + 1) % 3;
                    self.save_state_silent();
                    self.status_msg = format!("Board theme: {}", render::board_theme_name(self.game.board_theme));
                }
            }
        }

        fn move_cursor(&mut self, df: i32, dr: i32) {
            let cur = self.cursor.unwrap_or_else(|| {
                self.selected
                    .unwrap_or_else(|| Square::from_algebraic("e4").unwrap_or(Square(28)))
            });
            let (adj_df, adj_dr) = if self.game.flipped { (-df, -dr) } else { (df, dr) };
            let nf = (cur.file() as i32 + adj_df).clamp(0, 7) as u8;
            let nr = (cur.rank() as i32 + adj_dr).clamp(0, 7) as u8;
            if let Some(sq) = Square::from_coords(nf, nr) {
                self.cursor = Some(sq);
            }
        }

        fn handle_key(
            &mut self,
            vk: u16,
            mods: u32,
            client: &mut GuiClient,
            win: &mut ShmWindow,
            font: &Font8x16<'_>,
        ) -> bool {
            // Promotion modal shortcuts
            if self.pending_promo.is_some() {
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

            // Ctrl shortcuts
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
                    _ => return false,
                }
            }

            match vk {
                VK_ESCAPE => {
                    self.clear_selection();
                    self.hint = None;
                    self.cursor = None;
                    self.status_msg = String::from("Cleared selection");
                    return true;
                }
                VK_LEFT => {
                    self.move_cursor(-1, 0);
                    return true;
                }
                VK_RIGHT => {
                    self.move_cursor(1, 0);
                    return true;
                }
                VK_UP => {
                    self.move_cursor(0, 1);
                    return true;
                }
                VK_DOWN => {
                    self.move_cursor(0, -1);
                    return true;
                }
                VK_RETURN | VK_SPACE => {
                    if let Some(sq) = self.cursor {
                        if self.click_square(sq) {
                            self.maybe_ai_reply(client, win, font);
                        }
                        return true;
                    }
                    return false;
                }
                VK_TAB => {
                    self.tab = match self.tab {
                        InspectorTab::Moves => InspectorTab::Openings,
                        InspectorTab::Openings => InspectorTab::Pgn,
                        InspectorTab::Pgn => InspectorTab::Moves,
                    };
                    return true;
                }
                _ => {}
            }

            let Some(ch) = vk_to_ascii(vk, mods) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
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

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            let vs = ViewState {
                game: &self.game,
                selected: self.selected,
                legal_targets: &self.legal_targets,
                hint: self.hint,
                cursor: self.cursor,
                pending_promo: self.pending_promo,
                tab: self.tab,
                move_scroll: self.move_scroll,
                hover: self.hover,
                status_msg: &self.status_msg,
                window_active: win.active,
            };
            render::paint(&mut surf, font, &vs);
            drop(surf);
            let _ = client.commit_full(win);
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
        let _ = app.game.run_ai_search();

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
                        app.save_state_silent();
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
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if k.modifiers & MOD_ALT != 0 && k.vk == VK_F4 {
                            app.save_state_silent();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, &mut client, &mut win, &font);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.save_state_silent();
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
                                app.game.flipped,
                                app.tab,
                                app.pending_promo.is_some(),
                            );
                            app.hover = hit;
                            app.pressed = hit;
                            // Respond immediately on press for snappy chess board clicks & buttons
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
                                }
                            } else {
                                let hit = layout::hit_test(
                                    p.x,
                                    p.y,
                                    app.game.flipped,
                                    app.tab,
                                    app.pending_promo.is_some(),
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
                            if app.tab == InspectorTab::Moves
                                && layout::INSPECTOR_BODY.contains_point(p.x, p.y)
                            {
                                if p.wheel > 0 {
                                    app.move_scroll = app.move_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    let max_scroll = ((app.game.history.len() + 1) / 2)
                                        .saturating_sub(layout::MOVE_ROWS_VISIBLE);
                                    app.move_scroll = (app.move_scroll + 1).min(max_scroll);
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
