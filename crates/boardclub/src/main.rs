//! BoardClub 4-in-1 — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! classic strategy board games collection:
//! 1. Go / Baduk (9x9) with flood-fill liberties, capture, suicide, simple Ko, Chinese scoring (+6.5 Komi) & SGF
//! 2. Othello / Reversi (8x8) with 8-direction flipping, auto-pass & positional minimax AI
//! 3. Checkers / Draughts (8x8) with mandatory multi-jump captures, King promotion & alpha-beta AI
//! 4. Connect 4 (7x6) with gravity drop, 4-in-a-row win detection & depth-4 tactical alpha-beta AI

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod checkers;
mod connect4;
mod engine;
mod go;
mod layout;
mod othello;
mod persist;
mod semantic;
mod types;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::BoardClubDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::checkers::{
        chk_idx, is_king, CheckersGame, PIECE_EMPTY, PIECE_P1_MAN, PIECE_P2_MAN,
    };
    use crate::connect4::Connect4Game;
    use crate::engine::BoardClubDoc;
    use crate::go::{
        go_idx, GoAreaScore, GoGame, GoMove, GO_CELLS, KOMI_HALF_POINTS, SHOWCASE_GO_MOVES,
    };
    use crate::layout::{WIN_H, WIN_W};
    use crate::othello::{oth_idx, parse_oth_coord, OthelloGame, OTH_CELLS};
    use crate::persist::{
        deserialize_stats_json, export_go_sgf, import_go_sgf, serialize_stats_json,
        BOARD_JSON_PATH, SGF_PATH, STATS_PATH,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_APP_CTL, NID_BOARD,
        NID_CAND_BASE, NID_CMD_INPUT, NID_DIFF_BASE, NID_EXPORT_SGF, NID_HINT, NID_HIST_LIST,
        NID_HIST_ROW_BASE, NID_IMPORT_SGF, NID_LOAD_JSON, NID_NEW_GAME, NID_PASS, NID_QUICK_BASE,
        NID_SAVE_JSON, NID_TAB_BASE, NID_UNDO,
    };
    use crate::types::{Difficulty, GameKind, GameStatus, Player};

    #[test]
    fn opens_on_rich_tactical_9x9_go_midgame_position() {
        let doc = BoardClubDoc::new();
        assert_eq!(doc.active_game, GameKind::Go);
        assert_eq!(doc.go.turn, Player::P1);
        assert_eq!(doc.go.raw_moves.len(), SHOWCASE_GO_MOVES.len());
        assert_eq!(doc.go.black_captures, 1, "showcase sequence captures F5 on move 19");
        assert!(doc.go.last_move.is_some());
        let sc = doc.go.area_score();
        assert!(sc.black_stones >= 10 && sc.white_stones >= 10);
        assert!(doc.go.liberties_at(4, 4) >= 1, "center group must be alive");
        assert_eq!(doc.go.komi_half, KOMI_HALF_POINTS);
        assert_eq!(GoAreaScore::format_half(KOMI_HALF_POINTS), "6.5");
    }

    #[test]
    fn go_multistone_capture_suicide_ko_and_double_pass_chinese_scoring() {
        // 1. Multi-stone capture (2 white stones captured by black)
        let mut g = GoGame::new_empty();
        // Surround W at (1,0) and (2,0) with B at (0,0), (1,1), (2,1), (3,0)
        g.board[go_idx(1, 0)] = 2;
        g.board[go_idx(2, 0)] = 2;
        g.board[go_idx(0, 0)] = 1;
        g.board[go_idx(1, 1)] = 1;
        g.board[go_idx(2, 1)] = 1;
        g.turn = Player::P1;
        let msg = g.play(GoMove::Place(3, 0)).expect("capturing move must succeed");
        assert!(msg.contains("captured 2"));
        assert_eq!(g.black_captures, 2);
        assert_eq!(g.cell(1, 0), 0);
        assert_eq!(g.cell(2, 0), 0);

        // 2. Suicide prevention
        let mut s = GoGame::new_empty();
        s.board[go_idx(1, 0)] = 1;
        s.board[go_idx(0, 1)] = 1;
        s.turn = Player::P2;
        assert!(s.play(GoMove::Place(0, 0)).is_err(), "corner suicide must be rejected");

        // 3. Simple Ko rule
        let mut ko = GoGame::new_empty();
        // Classic Ko diamond around (2,2) and (3,2):
        // B at (1,2), (2,1), (2,3); W at (2,2), (3,1), (3,3), (4,2)
        ko.board[go_idx(1, 2)] = 1;
        ko.board[go_idx(2, 1)] = 1;
        ko.board[go_idx(2, 3)] = 1;
        ko.board[go_idx(2, 2)] = 2;
        ko.board[go_idx(3, 1)] = 2;
        ko.board[go_idx(3, 3)] = 2;
        ko.board[go_idx(4, 2)] = 2;
        ko.turn = Player::P1;
        ko.play(GoMove::Place(3, 2)).expect("Black captures at (2,2)");
        assert_eq!(ko.cell(2, 2), 0);
        assert_eq!(ko.ko_point, Some((2, 2)));
        assert!(
            ko.play(GoMove::Place(2, 2)).is_err(),
            "Immediate Ko recapture must be forbidden"
        );
        // After a Ko threat elsewhere, recapture becomes legal again
        ko.play(GoMove::Place(8, 8)).unwrap();
        ko.play(GoMove::Place(8, 7)).unwrap();
        assert!(ko.play(GoMove::Place(2, 2)).is_ok());

        // 4. Double-pass Chinese area scoring + Komi 6.5 (13 half-points)
        let mut fin = GoGame::new_empty();
        // Empty board: Black = 0.0, White = 6.5 (Komi) -> White wins by 6.5
        fin.play(GoMove::Pass).unwrap();
        assert!(!fin.status.is_finished());
        fin.play(GoMove::Pass).unwrap();
        assert_eq!(
            fin.status,
            GameStatus::Finished {
                winner: Some(Player::P2),
                reason: String::from("White +6.5 (B 0.0 vs W 6.5)")
            }
        );

        // Board with enclosed Black territory: B stones on row 1 (9 stones) enclose row 0 (9 empty) = 18 pts = 36 half-pts
        let mut terr = GoGame::new_empty();
        for c in 0..9u8 {
            terr.board[go_idx(c, 1)] = 1;
        }
        let sc = terr.area_score();
        assert_eq!(sc.black_stones, 9);
        assert_eq!(sc.black_territory, 9 + 63); // all empty cells touch only Black -> 72
        assert_eq!(sc.black_half, GO_CELLS as i32 * 2);
        assert_eq!(sc.white_half, KOMI_HALF_POINTS);
    }

    #[test]
    fn othello_8dir_flips_legal_moves_and_auto_pass() {
        let mut o = OthelloGame::new();
        assert_eq!(o.counts(), (2, 2));
        let moves = o.legal_moves();
        assert_eq!(moves.len(), 4);
        let (c, r) = parse_oth_coord("D3").unwrap();
        o.play(c, r).expect("D3 is legal opening");
        assert_eq!(o.counts(), (4, 1));
        assert_eq!(o.turn, Player::P2);

        // Force a clean auto-pass scenario where White has 0 legal moves after Black plays,
        // while Black still has a legal move at C3 = (2,2).
        let mut p = OthelloGame::new();
        p.board = [0u8; OTH_CELLS];
        p.board[oth_idx(0, 0)] = 1; // A1 Black
        p.board[oth_idx(1, 0)] = 2; // B1 White
        p.board[oth_idx(0, 2)] = 1; // A3 Black (on left edge)
        p.board[oth_idx(1, 2)] = 2; // B3 White (cannot flank A3 past edge)
        p.turn = Player::P1;
        let msg = p.play(2, 0).expect("Black plays C1");
        assert!(msg.contains("auto-passed"), "expected White auto-pass, got: {msg}");
        assert_eq!(p.turn, Player::P1, "turn must stay with Black after White auto-pass");
        assert!(!p.status.is_finished());

        // Now Black plays C3 = (2,2), wiping White out -> neither side has moves -> game ends
        p.play(2, 2).expect("Black finishes game");
        assert!(p.status.is_finished());
        assert_eq!(p.counts(), (6, 0));
    }

    #[test]
    fn checkers_mandatory_multijump_and_king_promotion() {
        let mut g = CheckersGame::new();
        g.board = [PIECE_EMPTY; 64];
        // Red man at B3 = (1,5). Slate men at C4 = (2,4), E6 = (4,2), plus spectator at A7 = (0,1).
        // Red also has another man at A1 = (0,7) with a quiet move to B2 = (1,6).
        // Mandatory jump MUST forbid A1-B2 and require B3xD5xF7!
        g.board[chk_idx(1, 5)] = PIECE_P1_MAN;
        g.board[chk_idx(0, 7)] = PIECE_P1_MAN;
        g.board[chk_idx(2, 4)] = PIECE_P2_MAN;
        g.board[chk_idx(4, 2)] = PIECE_P2_MAN;
        g.board[chk_idx(0, 1)] = PIECE_P2_MAN;
        g.turn = Player::P1;

        assert!(g.has_mandatory_jump());
        let moves = g.legal_moves();
        assert_eq!(moves.len(), 1, "only double-jump should be legal");
        assert_eq!(moves[0].captured.len(), 2);
        assert_eq!(moves[0].path, alloc::vec![(1, 5), (3, 3), (5, 1)]);
        assert!(g.parse_move("A1-B2").is_none(), "non-jump must be illegal during mandatory jump");

        g.play_move(moves[0].clone()).unwrap();
        assert_eq!(g.cell(2, 4), PIECE_EMPTY);
        assert_eq!(g.cell(4, 2), PIECE_EMPTY);
        assert_eq!(g.cell(5, 1), PIECE_P1_MAN);
        assert!(!g.status.is_finished());

        // Now test King promotion on row 0: move Red man from F7=(5,1) to G8=(6,0)
        g.turn = Player::P1;
        let promo = g.parse_move("F7-G8").expect("F7-G8 reaches king row");
        assert!(promo.promotes);
        g.play_move(promo).unwrap();
        assert!(is_king(g.cell(6, 0)), "piece on row 0 must promote to King");

        // Verify crowned King can move backward diagonally to H7=(7,1) or F7=(5,1)
        g.turn = Player::P1;
        let back = g.parse_move("G8-F7").expect("King must be able to move backward");
        g.play_move(back).unwrap();
        assert!(is_king(g.cell(5, 1)));
    }

    #[test]
    fn checkers_interactive_step_by_step_multijump_and_connect4_tactics() {
        // Step-by-step interactive click_square double-jump
        let mut g = CheckersGame::new();
        g.board = [PIECE_EMPTY; 64];
        g.board[chk_idx(1, 5)] = PIECE_P1_MAN;
        g.board[chk_idx(2, 4)] = PIECE_P2_MAN;
        g.board[chk_idx(4, 2)] = PIECE_P2_MAN;
        g.board[chk_idx(0, 1)] = PIECE_P2_MAN;
        g.turn = Player::P1;

        let (done0, _) = g.click_square(1, 5).expect("select jumping piece");
        assert!(!done0);
        let (done1, msg1) = g.click_square(3, 3).expect("first hop of multi-jump");
        assert!(!done1, "multi-jump should keep turn until chain finishes");
        assert!(msg1.contains("Multi-jump"));
        assert_eq!(g.chain_from, Some((3, 3)));
        let (done2, _) = g.click_square(5, 1).expect("second hop completes multi-jump");
        assert!(done2);
        assert_eq!(g.chain_from, None);
        assert_eq!(g.cell(5, 1), PIECE_P1_MAN);
        assert_eq!(g.history.len(), 1);

        // Connect 4 AI must take an immediate winning drop AND block an immediate threat
        let mut c4 = Connect4Game::new();
        // Red builds 3 in a row on bottom: cols 0, 1, 2
        c4.drop(0).unwrap(); // R
        c4.drop(6).unwrap(); // Y
        c4.drop(1).unwrap(); // R
        c4.drop(6).unwrap(); // Y
        c4.drop(2).unwrap(); // R -> threatens col 3!
        let block = c4.choose_ai_move(Difficulty::Hard).unwrap();
        assert_eq!(block, 3, "Hard AI must block immediate Connect 4 horizontal threat");

        // Now give Gold (P2) an immediate vertical win in col 6
        c4.drop(6).unwrap(); // Y (3 stacked in col 6)
        c4.drop(5).unwrap(); // R misses
        let win_col = c4.choose_ai_move(Difficulty::Hard).unwrap();
        assert_eq!(win_col, 6, "Hard AI must take immediate Connect 4 vertical win");
    }

    #[test]
    fn layout_hit_testing_and_board_coordinate_mapping_all_games() {
        use crate::layout::{
            hit_ui, screen_to_board_cell, C4_CELL_W, C4_ORIGIN_X, C4_ORIGIN_Y, GO_ORIGIN_X,
            GO_ORIGIN_Y, GO_STEP, GRID8_CELL, GRID8_ORIGIN_X, GRID8_ORIGIN_Y, HINT_BTN_RECT,
            UiTarget,
        };
        assert_eq!(
            screen_to_board_cell(GameKind::Go, GO_ORIGIN_X + 4 * GO_STEP, GO_ORIGIN_Y + 4 * GO_STEP),
            Some((4, 4))
        );
        assert_eq!(
            screen_to_board_cell(GameKind::Othello, GRID8_ORIGIN_X + 3 * GRID8_CELL + 10, GRID8_ORIGIN_Y + 2 * GRID8_CELL + 10),
            Some((3, 2))
        );
        assert_eq!(
            screen_to_board_cell(GameKind::Checkers, GRID8_ORIGIN_X + 5, GRID8_ORIGIN_Y + 7 * GRID8_CELL + 5),
            Some((0, 7))
        );
        assert_eq!(
            screen_to_board_cell(GameKind::Connect4, C4_ORIGIN_X + 3 * C4_CELL_W + 20, C4_ORIGIN_Y + 20)
                .map(|x| x.0),
            Some(3)
        );
        assert_eq!(
            hit_ui(HINT_BTN_RECT.left + 4, HINT_BTN_RECT.top + 4, 8, 4),
            Some(UiTarget::Hint)
        );
    }

    #[test]
    fn connect4_gravity_and_diagonal_win_detection() {
        let mut c4 = Connect4Game::new();
        // Build diagonal win for Red at (0,5), (1,4), (2,3), (3,2)
        // Col 0: R
        c4.drop(0).unwrap(); // R (0,5)
        c4.drop(1).unwrap(); // Y (1,5)
        c4.drop(1).unwrap(); // R (1,4)
        c4.drop(2).unwrap(); // Y (2,5)
        c4.drop(2).unwrap(); // R (2,4)
        c4.drop(3).unwrap(); // Y (3,5)
        c4.drop(2).unwrap(); // R (2,3)
        c4.drop(3).unwrap(); // Y (3,4)
        c4.drop(3).unwrap(); // R (3,3)
        c4.drop(6).unwrap(); // Y (6,5)
        let msg = c4.drop(3).unwrap(); // R (3,2) -> DIAGONAL WIN!
        assert!(msg.contains("connects 4"));
        assert!(c4.win_line.is_some());
        assert_eq!(
            c4.status,
            GameStatus::Finished {
                winner: Some(Player::P1),
                reason: String::from("Red connects 4!")
            }
        );
    }

    #[test]
    fn all_four_ai_engines_produce_legal_moves_fast_across_all_levels() {
        for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            // Go AI
            let mut go = GoGame::new_showcase();
            let t0 = std::time::Instant::now();
            let mv = go.choose_ai_move(diff);
            assert!(t0.elapsed().as_millis() < 250, "Go {diff:?} AI too slow");
            go.play(mv).expect("Go AI move must be legal");

            // Othello AI
            let mut oth = OthelloGame::new_showcase();
            let t0 = std::time::Instant::now();
            let (oc, or) = oth.choose_ai_move(diff).expect("Othello AI move");
            assert!(t0.elapsed().as_millis() < 250, "Othello {diff:?} AI too slow");
            oth.play(oc, or).expect("Othello AI move must be legal");

            // Checkers AI
            let mut chk = CheckersGame::new_showcase();
            let t0 = std::time::Instant::now();
            let cmv = chk.choose_ai_move(diff).expect("Checkers AI move");
            assert!(t0.elapsed().as_millis() < 250, "Checkers {diff:?} AI too slow");
            chk.play_move(cmv).expect("Checkers AI move must be legal");

            // Connect 4 AI
            let mut c4 = Connect4Game::new_showcase();
            let t0 = std::time::Instant::now();
            let col = c4.choose_ai_move(diff).expect("Connect4 AI move");
            assert!(t0.elapsed().as_millis() < 250, "Connect4 {diff:?} AI too slow");
            c4.drop(col).expect("Connect4 AI move must be legal");
        }
    }

    #[test]
    fn sgf_board_json_and_stats_roundtrip_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut doc = BoardClubDoc::new();

        // Play a move in Connect 4 & Othello too so all 4 games have state
        doc.switch_game(GameKind::Othello);
        doc.set_difficulty(Difficulty::TwoPlayer);
        doc.exec_board_command("play D3", &mut fs).unwrap();
        doc.switch_game(GameKind::Connect4);
        doc.exec_board_command("drop 4", &mut fs).unwrap();
        doc.switch_game(GameKind::Go);

        // 1. SGF export & import round-trip
        doc.export_sgf_to_fs(&mut fs).unwrap();
        let sgf_bytes = fs.read_file(SGF_PATH, 65_536).unwrap();
        let sgf_str = core::str::from_utf8(&sgf_bytes).unwrap();
        assert!(sgf_str.starts_with("(;GM[1]FF[4]"));
        assert!(sgf_str.contains("SZ[9]"));
        assert!(sgf_str.contains("KM[6.5]"));

        let direct = import_go_sgf(sgf_str).unwrap();
        assert_eq!(direct.board, doc.go.board);
        assert_eq!(direct.black_captures, doc.go.black_captures);

        let saved_board = doc.go.board;
        doc.new_game();
        assert_ne!(doc.go.board, saved_board);
        doc.import_sgf_from_fs(&fs).unwrap();
        assert_eq!(doc.go.board, saved_board);

        // Export direct SGF check
        let sgf2 = export_go_sgf(&doc.go, doc.difficulty);
        assert_eq!(sgf2, sgf_str);

        // 2. .board.json round-trip
        doc.save_board_json_to_fs(&mut fs).unwrap();
        assert!(fs.read_file(BOARD_JSON_PATH, 65_536).is_ok());

        let mut restored = BoardClubDoc::new();
        restored.go = GoGame::new_empty();
        restored.load_board_json_from_fs(&fs).unwrap();
        assert_eq!(restored.go.board, saved_board);
        assert_eq!(restored.othello.history.len(), 1);
        assert_eq!(restored.connect4.history.len(), 1);

        // 3. Persistent stats round-trip
        doc.stats.record_outcome(GameKind::Go, Some(Player::P1));
        doc.stats.record_outcome(GameKind::Othello, Some(Player::P2));
        doc.stats.record_outcome(GameKind::Connect4, None);
        doc.save_stats(&mut fs);
        let raw_stats = fs.read_file(STATS_PATH, 16_384).unwrap();
        let parsed = deserialize_stats_json(core::str::from_utf8(&raw_stats).unwrap());
        assert_eq!(parsed, doc.stats);
        assert_eq!(serialize_stats_json(&parsed), core::str::from_utf8(&raw_stats).unwrap());
    }

    #[test]
    fn undo_restores_human_turn_in_ai_mode_and_single_ply_in_2p() {
        let mut fs = MemoryFs::new();
        let mut doc = BoardClubDoc::new();
        assert_eq!(doc.difficulty, Difficulty::Normal);
        let before = doc.go.board;
        let before_len = doc.go.history.len();

        doc.exec_board_command("play F5", &mut fs).unwrap();
        assert_eq!(doc.go.history.len(), before_len + 2, "human + AI reply");
        assert!(doc.undo());
        assert_eq!(doc.go.board, before);
        assert_eq!(doc.go.turn, Player::P1);

        // 2P mode undoes 1 ply
        doc.set_difficulty(Difficulty::TwoPlayer);
        doc.exec_board_command("play F5", &mut fs).unwrap();
        assert_eq!(doc.go.history.len(), before_len + 1);
        assert!(doc.undo());
        assert_eq!(doc.go.history.len(), before_len);
    }

    #[test]
    fn semantic_tree_invariants_non_overlapping_and_llm_commands() {
        let mut fs = MemoryFs::new();
        let mut doc = BoardClubDoc::new();

        // Verify semantic v3 invariants across ALL 4 games (both initial and empty states)
        for kind in GameKind::ALL {
            doc.switch_game(kind);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);

            let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
            assert_eq!(ctl.role, Role::Command);
            assert_ne!(ctl.states & CAP_COMMAND, 0);
            assert_eq!(tree.find(NID_BOARD).unwrap().role, Role::Canvas);
            let hist_area = tree.find(NID_HIST_LIST).expect("NID_HIST_LIST missing");
            assert_eq!(hist_area.role, Role::ScrollArea);
            assert_ne!(hist_area.states & CAP_SCROLL, 0);

            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (35..=85).contains(&interactive),
                "{kind:?} interactive count {interactive} out of [35..85] (total {})",
                tree.len()
            );

            // Assert strict pairwise non-overlapping rects across all unrelated nodes,
            // and strict containment for parent-child nodes!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    if nodes[i].parent_id == nodes[j].id || nodes[j].parent_id == nodes[i].id {
                        let (child, parent) = if nodes[i].parent_id == nodes[j].id {
                            (&nodes[i], &nodes[j])
                        } else {
                            (&nodes[j], &nodes[i])
                        };
                        assert!(
                            child.rect.left >= parent.rect.left
                                && child.rect.top >= parent.rect.top
                                && child.rect.right <= parent.rect.right
                                && child.rect.bottom <= parent.rect.bottom,
                            "{kind:?}: child {} {:?} not inside parent {} {:?}",
                            child.id,
                            child.rect,
                            parent.id,
                            parent.rect
                        );
                        continue;
                    }
                    let inter = nodes[i].rect.intersect(nodes[j].rect);
                    assert!(
                        inter.is_empty(),
                        "{kind:?}: semantic nodes {} ('{}') {:?} and {} ('{}') {:?} overlap by {:?}",
                        nodes[i].id,
                        nodes[i].label,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].label,
                        nodes[j].rect,
                        inter
                    );
                }
            }
        }

        // Verify direct semantic actions & LLM commands mutate visible state
        doc.switch_game(GameKind::Go);
        let h0 = build_semantic_tree(&doc).fingerprint();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HINT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.hint.is_some());
        assert_ne!(build_semantic_tree(&doc).fingerprint(), h0);

        // Direct LLM command on board: `play F5`
        let len_before = doc.go.history.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("play F5")),
            SemanticOutcome::Ok
        );
        assert!(doc.go.history.len() > len_before);

        // Candidate button invocation
        let len2 = doc.go.history.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CAND_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.go.history.len() > len2);

        // Undo & Pass via semantic IDs
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PASS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch to Connect 4 via tab & drop column 3 via NID_BOARD + quick strip
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Connect4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("drop 3")),
            SemanticOutcome::Ok
        );
        assert!(doc.connect4.history.len() >= 2);

        // Quick drop col 4 via quick strip button
        let c4_len = doc.connect4.history.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.connect4.history.len() > c4_len);

        // Command textbox `SetValue` + SGF/JSON actions + Difficulty + New Game
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DIFF_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.difficulty, Difficulty::Hard);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CMD_INPUT, SemanticAction::SetValue("switch othello")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Othello);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SGF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_SGF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Go);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEW_GAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.go.history.len(), 0);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut fs = MemoryFs::new();
        let mut doc = BoardClubDoc::new();

        // NID_APP_CTL Command + SetValue fallback across features
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("game") && doc.status.contains("sgf.export"));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Go 9x9"));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("coords off")
            ),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_coords);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("guides toggle")
            ),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_guides);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("filter D")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_col_filter, Some(3));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("filter clear")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_col_filter, None);

        // Scroll & Adjust on NID_HIST_LIST and NID_BOARD + Adjust on difficulty
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HIST_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.history_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HIST_LIST, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.history_scroll, 4);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.history_scroll, doc.max_history_scroll());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Adjust("=2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_col_filter, Some(2));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DIFF_BASE, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.difficulty, Difficulty::TwoPlayer);

        // Command execution on NID_APP_CTL: game switch, play, candidate, demo, file I/O, stats
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("game checkers")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Checkers);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("demo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("candidate 0")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("game connect4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("drop 4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("save")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("sgf.export")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("stats.save")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("stats.reset")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("resign")),
            SemanticOutcome::Ok
        );
        assert!(doc.active_status().is_finished());

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_verb", "game chess", "difficulty impossible", "filter Z9", "history sideways"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        // Verify history row parent_id points to NID_HIST_LIST
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        if let Some(row0) = tree.find(NID_HIST_ROW_BASE) {
            assert_eq!(row0.parent_id, NID_HIST_LIST);
        }
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut fs = MemoryFs::new();
        let mut doc = BoardClubDoc::new();
        assert!(!doc.sem_log.is_empty(), "startup should log app.start");
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&doc);
        let mut log = core::mem::replace(
            &mut doc.sem_log,
            app_semantic::SemanticLogger::new("boardclub"),
        );
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("difficulty hard")),
            &mut log,
            500,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.difficulty, Difficulty::Hard);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().verb, "command");
        assert_eq!(log.last().unwrap().target, "BoardClub Control");

        assert_logger_bounded_and_redacted(&mut log);
        doc.sem_log = log;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let doc = BoardClubDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"boardclub\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "boardclub/semantic.schema.json must match schema_json(&BoardClubDoc::new())"
        );
    }
}
