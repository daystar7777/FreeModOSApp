//! LogicGrid 3-in-1 — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! brain-puzzle studio uniting Nonogram (Picross 10x10), Sudoku (9x9), and Minesweeper Pro (12x10).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod minesweeper;
mod nonogram;
mod semantic;
mod sudoku;
mod types;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        NID_APP_CTL, SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::LogicGridDoc;
    use crate::layout::{self, WIN_H, WIN_W};
    use crate::minesweeper::{CellCover, MineDensity, MinesweeperGame, MINE_CELLS};
    use crate::nonogram::{
        compute_line_clues, evaluate_line_clues, preset_solution_and_colors, NonoCell,
        NONO_PUZZLE_COUNT, NONO_SIZE,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_BOARD, NID_CHECK, NID_DIGIT_BASE, NID_DPAD_RIGHT, NID_HINT, NID_LOAD, NID_PRESET_BASE,
        NID_SAVE, NID_STAGE_TOGGLE_A, NID_STAGE_TOGGLE_B, NID_TAB_BASE, NID_UNDO,
    };
    use crate::sudoku::{
        count_solutions, is_valid_complete_grid, SudokuDiff, SUDOKU_PRESETS, SUDO_CELLS, SUDO_SIZE,
    };
    use crate::types::{GameKind, PuzzleOutcome, MAX_UNDO, RECORDS_PATH, SESSION_PATH};

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    #[test]
    fn showcase_opens_on_half_solved_pixel_rocket_zero_mistakes() {
        let mut doc = LogicGridDoc::new();
        assert_eq!(doc.active_game, GameKind::Nonogram);
        assert_eq!(doc.nono.puzzle_idx, 0);
        assert_eq!(doc.nono.title(), "Pixel Rocket");
        assert_eq!(doc.nono.outcome, PuzzleOutcome::Playing);
        let pct = doc.nono.progress_pct();
        assert!((45..=70).contains(&pct), "showcase should be half-solved, got {pct}%");
        assert_eq!(doc.nono.check_mistakes(), 0, "showcase must have zero mistakes");

        // Satisfied rows & columns must already turn emerald
        assert!(doc.nono.row_status(0).line_satisfied);
        assert!(doc.nono.row_status(1).line_satisfied);
        assert!(doc.nono.row_status(2).line_satisfied);
        assert!(doc.nono.row_status(5).line_satisfied);
        assert!(doc.nono.col_status(0).line_satisfied);
        assert!(doc.nono.col_status(1).line_satisfied);
        assert!(doc.nono.col_status(2).line_satisfied);
        // Partial row 3 has left run `2` satisfied and right run `2` pending
        let r3 = doc.nono.row_status(3);
        assert!(!r3.line_satisfied);
        assert_eq!(r3.runs.len(), 2);
        assert!(r3.runs[0].satisfied);
        assert!(!r3.runs[1].satisfied);
    }

    #[test]
    fn nonogram_all_6_puzzles_clues_validation_and_win_detection() {
        // Test run-length edge cases
        assert_eq!(compute_line_clues(&[false; NONO_SIZE]), vec![0]);
        assert_eq!(compute_line_clues(&[true; NONO_SIZE]), vec![10]);
        let alt = [true, false, true, false, true, false, true, false, true, false];
        assert_eq!(compute_line_clues(&alt), vec![1, 1, 1, 1, 1]);

        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();

        for pid in 0..NONO_PUZZLE_COUNT {
            doc.select_nono_preset(pid);
            let (sol, _colors) = preset_solution_and_colors(pid);
            assert_eq!(doc.nono.solution, sol);

            // Every curated puzzle must have non-empty art in every row & col
            for r in 0..NONO_SIZE {
                assert_ne!(doc.nono.row_clues(r), vec![0], "puzzle {pid} row {r} empty");
            }
            for c in 0..NONO_SIZE {
                assert_ne!(doc.nono.col_clues(c), vec![0], "puzzle {pid} col {c} empty");
            }

            // Fill every solution cell and verify automatic completion & record mask
            for r in 0..NONO_SIZE {
                for c in 0..NONO_SIZE {
                    if sol[r * NONO_SIZE + c] {
                        doc.nono_set(c, r, NonoCell::Filled, &mut fs);
                    }
                }
            }
            assert_eq!(doc.nono.outcome, PuzzleOutcome::Won, "puzzle {pid} did not win");
            assert_eq!(doc.nono.progress_pct(), 100);
            assert!(
                (doc.records.nonogram_mask & (1u32 << pid)) != 0,
                "puzzle {pid} bit not set in records"
            );
        }
        assert_eq!(doc.records.unique_nonograms_solved(), 6);
        assert_eq!(doc.records.nonogram_solved, 6);
    }

    #[test]
    fn nonogram_custom_edit_mode_hints_and_mistake_checking() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.select_nono_preset(1);

        // Place a deliberate mistake on an empty solution cell
        let (bad_c, bad_r) = (0, 0);
        assert!(!doc.nono.target(bad_c, bad_r));
        doc.nono_set(bad_c, bad_r, NonoCell::Filled, &mut fs);
        assert_eq!(doc.nono.check_mistakes(), 1);
        assert!(doc.nono.mistakes[bad_r * NONO_SIZE + bad_c]);

        // Hint should repair the mistake first
        assert!(doc.apply_hint(&mut fs));
        assert_eq!(doc.nono.get(bad_c, bad_r), NonoCell::Cross);
        assert_eq!(doc.nono.check_mistakes(), 0);

        // Toggle Custom Nonogram Edit Solution -> paint a 2x2 block -> Play -> Solve!
        doc.toggle_nono_custom_edit();
        assert!(doc.nono.custom_mode);
        assert!(doc.nono.editing_solution);
        doc.nono_set(2, 2, NonoCell::Filled, &mut fs);
        doc.nono_set(3, 2, NonoCell::Filled, &mut fs);
        doc.nono_set(2, 3, NonoCell::Filled, &mut fs);
        doc.nono_set(3, 3, NonoCell::Filled, &mut fs);

        doc.toggle_nono_custom_edit();
        assert!(!doc.nono.editing_solution);
        assert_eq!(doc.nono.row_clues(2), vec![2]);
        assert_eq!(doc.nono.row_clues(3), vec![2]);
        assert_eq!(doc.nono.col_clues(2), vec![2]);
        assert_eq!(doc.nono.col_clues(3), vec![2]);
        assert_eq!(doc.nono.outcome, PuzzleOutcome::Playing);

        doc.nono_set(2, 2, NonoCell::Filled, &mut fs);
        doc.nono_set(3, 2, NonoCell::Filled, &mut fs);
        doc.nono_set(2, 3, NonoCell::Filled, &mut fs);
        doc.nono_set(3, 3, NonoCell::Filled, &mut fs);
        assert_eq!(doc.nono.outcome, PuzzleOutcome::Won);
    }

    #[test]
    fn nonogram_clue_satisfaction_prefix_suffix_and_overfill() {
        let target = [2u8, 2u8];
        let mut line = [NonoCell::Empty; NONO_SIZE];
        // Left run bounded by Cross -> first clue satisfied
        line[0] = NonoCell::Filled;
        line[1] = NonoCell::Filled;
        line[2] = NonoCell::Cross;
        let st = evaluate_line_clues(&target, &line);
        assert!(!st.line_satisfied);
        assert!(st.runs[0].satisfied);
        assert!(!st.runs[1].satisfied);

        // Suffix run bounded by Cross -> both satisfied -> exact match!
        line[7] = NonoCell::Cross;
        line[8] = NonoCell::Filled;
        line[9] = NonoCell::Filled;
        let st2 = evaluate_line_clues(&target, &line);
        assert!(st2.line_satisfied);
        assert!(st2.runs[0].satisfied && st2.runs[1].satisfied);

        // Overfill detection
        line[5] = NonoCell::Filled;
        let st3 = evaluate_line_clues(&target, &line);
        assert!(!st3.line_satisfied);
        assert!(st3.over_filled);
    }

    #[test]
    fn sudoku_all_3_presets_have_verified_unique_valid_solutions() {
        for preset in &SUDOKU_PRESETS {
            assert!(
                is_valid_complete_grid(&preset.solution),
                "Sudoku {:?} embedded solution invalid",
                preset.diff
            );
            for i in 0..SUDO_CELLS {
                if preset.givens[i] != 0 {
                    assert_eq!(
                        preset.givens[i], preset.solution[i],
                        "Sudoku {:?} given mismatch at {i}",
                        preset.diff
                    );
                }
            }
            let (cnt, solved) = count_solutions(&preset.givens, 2);
            assert_eq!(
                cnt, 1,
                "Sudoku {:?} must have strictly 1 unique solution, found {cnt}",
                preset.diff
            );
            assert_eq!(solved.unwrap(), preset.solution);
        }
    }

    #[test]
    fn sudoku_conflicts_pencil_notes_autonotes_hint_and_win() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.select_sudoku_diff(SudokuDiff::Easy);

        // Find first empty cell
        let (ec, er) = (3, 0);
        assert!(!doc.sudo.is_given(ec, er));
        let sol_d = doc.sudo.solution[er * SUDO_SIZE + ec];
        assert_eq!(sol_d, 6);

        // Pencil notes toggle & Auto-Notes
        doc.sudo.pencil_mode = true;
        assert!(doc.sudo_input_digit(ec, er, 6, None, &mut fs));
        assert_eq!(doc.sudo.value(ec, er), 0);
        assert_ne!(doc.sudo.cell_notes(ec, er) & (1u16 << 6), 0);
        assert!(doc.sudo_auto_notes());
        assert_ne!(doc.sudo.cell_notes(ec, er) & (1u16 << 6), 0);

        // Conflict detection: row 0 already has a `5` at (0,0) -> placing `5` at (3,0) must flag both!
        assert!(doc.sudo_input_digit(ec, er, 5, Some(false), &mut fs));
        let confs = doc.sudo.conflicts();
        assert!(confs[0], "given 5 at (0,0) must show conflict");
        assert!(confs[er * SUDO_SIZE + ec], "placed 5 at (3,0) must show conflict");
        assert_eq!(doc.sudo.check_mistakes(), 1);

        // Hint fixes (3,0) to `6` and prunes `6` from peer notes!
        doc.set_cursor(ec, er);
        assert!(doc.apply_hint(&mut fs));
        assert_eq!(doc.sudo.value(ec, er), 6);
        assert_eq!(doc.sudo.conflict_count(), 0);
        assert_eq!(doc.sudo.cell_notes(5, 0) & (1u16 << 6), 0, "peer note 6 must be pruned");

        // Complete the board and verify victory
        for r in 0..SUDO_SIZE {
            for c in 0..SUDO_SIZE {
                if !doc.sudo.is_given(c, r) {
                    let d = doc.sudo.solution[r * SUDO_SIZE + c];
                    doc.sudo_input_digit(c, r, d, Some(false), &mut fs);
                }
            }
        }
        assert_eq!(doc.sudo.outcome, PuzzleOutcome::Won);
        assert_eq!(doc.records.sudoku_solved, 1);
        assert_eq!(doc.records.sudoku_easy_solved, 1);
    }

    #[test]
    fn minesweeper_safe_first_click_bfs_flood_flag_chord_win_and_loss() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();

        // 1. Guaranteed safe first click across all 3 densities & corners/centers
        for &density in &MineDensity::ALL {
            for &(sc, sr) in &[(0, 0), (5, 4), (11, 9)] {
                let mut m = MinesweeperGame::new(density, 0x1234_5678);
                assert!(m.reveal(sc, sr));
                assert!(m.mines_placed);
                assert_eq!(m.mine_count(), density.count());
                assert_eq!(m.outcome, PuzzleOutcome::Playing);
                assert!(!m.mines[MinesweeperGame::idx(sc, sr)]);
                for (nc, nr) in MinesweeperGame::neighbors(sc, sr) {
                    assert!(
                        !m.mines[MinesweeperGame::idx(nc, nr)],
                        "neighbor ({nc},{nr}) of first click ({sc},{sr}) must not have a mine!"
                    );
                }
                // Because first click has 0 adjacent mines, BFS must flood-open > 1 cell
                assert!(m.revealed_safe_count() >= 4, "BFS flood should open region around safe first click");
            }
        }

        // 2. Deterministic Chording + Win test on custom-arranged 12x10 minefield
        doc.select_mine_density(MineDensity::Mines15);
        let mut m = MinesweeperGame::new(MineDensity::Mines15, 77);
        m.mines = [false; MINE_CELLS];
        // Place a single mine at (0, 0)
        m.mines[MinesweeperGame::idx(0, 0)] = true;
        m.recompute_adjacent();
        m.mines_placed = true;
        doc.mines = m;

        // Reveal (1, 1) -> adjacent == 1
        assert!(doc.mines_reveal(1, 1, &mut fs));
        assert_eq!(doc.mines.adjacent[MinesweeperGame::idx(1, 1)], 1);
        // Chording before flagging does nothing
        assert!(!doc.mines_chord(1, 1, &mut fs));
        // Flag (0, 0) -> now chording (1, 1) opens (1, 0), (0, 1), and cascades BFS to clear the entire board -> WIN!
        assert!(doc.mines_flag(0, 0));
        assert_eq!(doc.mines.check_flags(), (1, 0));
        assert!(doc.mines_chord(1, 1, &mut fs));
        assert_eq!(doc.mines.outcome, PuzzleOutcome::Won);
        assert_eq!(doc.mines.clear_pct(), 100);
        assert_eq!(doc.records.mines_solved, 1);

        // 3. Loss test (clicking a mine)
        doc.select_mine_density(MineDensity::Mines15);
        let mut m2 = MinesweeperGame::new(MineDensity::Mines15, 88);
        m2.mines = [false; MINE_CELLS];
        m2.mines[MinesweeperGame::idx(3, 3)] = true;
        m2.recompute_adjacent();
        m2.mines_placed = true;
        doc.mines = m2;
        assert!(doc.mines_reveal(3, 3, &mut fs));
        assert_eq!(doc.mines.outcome, PuzzleOutcome::Lost);
        assert_eq!(doc.mines.exploded_cell, Some((3, 3)));
        assert_eq!(doc.records.mines_lost, 1);
    }

    #[test]
    fn undo_24_levels_and_memoryfs_persistence_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.select_nono_preset(0);

        // Push 30 distinct single-cell edits -> undo stack must cap strictly at MAX_UNDO (24)
        for i in 0..30usize {
            let c = i % NONO_SIZE;
            let r = i / NONO_SIZE;
            assert!(doc.nono_set(c, r, NonoCell::Filled, &mut fs));
        }
        assert_eq!(doc.undo_depth(), MAX_UNDO);
        for _ in 0..MAX_UNDO {
            assert!(doc.undo());
        }
        assert!(!doc.undo(), "25th undo must fail when stack empty");
        // First 6 fills (30 - 24 = 6) remain on the board!
        assert_eq!(doc.nono.filled_counts().0, 6);

        // Modify all 3 games + records and round-trip via MemoryFs!
        doc.nono_set(4, 4, NonoCell::Cross, &mut fs);
        doc.switch_game(GameKind::Sudoku);
        doc.select_sudoku_diff(SudokuDiff::Medium);
        doc.sudo_input_digit(0, 0, 4, Some(false), &mut fs);
        doc.sudo_input_digit(1, 0, 3, Some(true), &mut fs);
        doc.switch_game(GameKind::Minesweeper);
        doc.select_mine_density(MineDensity::Mines26);
        doc.mines_reveal(6, 5, &mut fs);
        doc.mines_flag(0, 0);
        doc.records.nonogram_solved = 4;
        doc.records.nonogram_mask = 0b00_1111;
        doc.records.sudoku_solved = 3;
        doc.records.mines_solved = 2;

        doc.save_session(&mut fs).expect("save session");
        assert!(fs.read_file(SESSION_PATH, 65536).is_ok());
        assert!(fs.read_file(RECORDS_PATH, 16384).is_ok());

        let mut loaded = LogicGridDoc::new();
        loaded.load_records(&fs);
        assert_eq!(loaded.records.nonogram_solved, 4);
        assert_eq!(loaded.records.sudoku_solved, 3);

        loaded.load_session(&fs).expect("load session");
        assert_eq!(loaded.active_game, GameKind::Minesweeper);
        assert_eq!(loaded.nono.get(4, 4), NonoCell::Cross);
        assert_eq!(loaded.sudo.diff, SudokuDiff::Medium);
        assert_eq!(loaded.sudo.value(0, 0), 4);
        assert_ne!(loaded.sudo.cell_notes(1, 0) & (1u16 << 3), 0);
        assert_eq!(loaded.mines.density, MineDensity::Mines26);
        assert!(loaded.mines.mines_placed);
        assert_eq!(loaded.mines.cover[MinesweeperGame::idx(0, 0)], CellCover::Flagged);
        assert_eq!(loaded.records.mines_solved, 2);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_direct_commands_across_all_3_games() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();

        for &kind in &GameKind::ALL {
            doc.switch_game(kind);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);

            let total = tree.len();
            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            assert!(
                (45..=65).contains(&total),
                "{kind:?} semantic tree node count {total} must be in 45..=65"
            );
            assert!(
                (35..=80).contains(&interactive),
                "{kind:?} interactive count {interactive} must be in 35..=80"
            );

            // Verify Role::Canvas board and NID_APP_CTL exist with v3 capabilities
            let ctl_node = tree.find(NID_APP_CTL).expect("NID_APP_CTL present");
            assert_eq!(ctl_node.role, Role::Command);
            assert_ne!(ctl_node.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
            let board_node = tree.find(NID_BOARD).expect("NID_BOARD present");
            assert_eq!(board_node.role, Role::Canvas);
            assert_ne!(
                board_node.states & (CAP_COMMAND | CAP_SCROLL | CAP_ADJUST),
                0
            );

            // Strict pairwise non-overlap across EVERY pair of semantic nodes!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    assert!(
                        !rects_overlap(nodes[i].rect, nodes[j].rect),
                        "{kind:?}: semantic nodes {} ('{}', {:?}) and {} ('{}', {:?}) overlap!",
                        nodes[i].id,
                        nodes[i].label,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].label,
                        nodes[j].rect
                    );
                }
            }
        }

        // Test semantic action routing across all 3 games!
        // 1. Nonogram direct commands (`fill 3 4`, `mark 3 4`)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("fill 6 3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nono.get(6, 3), NonoCell::Filled);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("mark 9 9")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nono.get(9, 9), NonoCell::Cross);

        // 2. Sudoku tab + Pencil Notes toggle + digit pad + direct `set 3 0 6`
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Sudoku);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE_TOGGLE_A, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        let t_sudo = build_semantic_tree(&doc);
        assert_ne!(
            t_sudo.find(NID_STAGE_TOGGLE_A).unwrap().states & ST_CHECKED,
            0,
            "Pencil Notes checkbox must reflect checked state"
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DIGIT_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("set 3 0 6")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sudo.value(3, 0), 6);

        // 3. Minesweeper tab + direct `reveal 5 5` & `flag 2 3` + Hint + Verify + Undo + Save/Load
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Minesweeper);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("reveal 5 5")),
            SemanticOutcome::Ok
        );
        assert!(doc.mines.mines_placed);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::SetValue("flag 0 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DPAD_RIGHT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HINT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CHECK, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        // Stage B (Chord) and Preset slot
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE_TOGGLE_B, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mines.density, MineDensity::Mines15);

        // Layout hit-test sanity
        assert!(layout::screen_to_nono(layout::NONO_GRID_X + 5, layout::NONO_GRID_Y + 5) == Some((0, 0)));
        assert!(layout::screen_to_sudo(layout::SUDO_ORIGIN_X + 5, layout::SUDO_ORIGIN_Y + 5) == Some((0, 0)));
        assert!(layout::screen_to_mine(layout::MINE_ORIGIN_X + 5, layout::MINE_ORIGIN_Y + 5) == Some((0, 0)));
    }

    #[test]
    fn nonogram_drag_paint_and_command_error_handling() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.select_nono_preset(0);

        // Drag paint fills a whole row in one undoable stroke
        assert!(doc.begin_nono_click(2, 2, false, &mut fs));
        assert!(doc.drag_nono_cell(3, 2, &mut fs));
        assert!(doc.drag_nono_cell(4, 2, &mut fs));
        doc.end_drag();
        assert_eq!(doc.nono.get(2, 2), NonoCell::Filled);
        assert_eq!(doc.nono.get(3, 2), NonoCell::Filled);
        assert_eq!(doc.nono.get(4, 2), NonoCell::Filled);
        assert_eq!(doc.undo_depth(), 1, "entire drag stroke must be 1 undo step");
        assert!(doc.undo());
        assert_eq!(doc.nono.get(4, 2), NonoCell::Empty);

        // Out-of-bounds and unknown commands return clean Err without panicking
        assert!(doc.exec_command("fill 10 0", &mut fs).is_err());
        assert!(doc.exec_command("set 0 9 5", &mut fs).is_err());
        assert!(doc.exec_command("reveal 12 0", &mut fs).is_err());
        assert!(doc.exec_command("bogus 1 2", &mut fs).is_err());
        assert!(doc.exec_command("", &mut fs).is_err());
    }

    #[test]
    fn minesweeper_wrong_flag_chord_triggers_loss_and_undo_recovers() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.switch_game(GameKind::Minesweeper);

        let mut m = MinesweeperGame::new(MineDensity::Mines15, 99);
        m.mines = [false; MINE_CELLS];
        m.mines[MinesweeperGame::idx(0, 0)] = true;
        m.recompute_adjacent();
        m.mines_placed = true;
        doc.mines = m;

        // Open (1, 1) which has adj == 1, place WRONG flag at (1, 0), then chord -> hits (0, 0) mine!
        assert!(doc.mines_reveal(1, 1, &mut fs));
        assert!(doc.mines_flag(1, 0));
        assert_eq!(doc.mines.check_flags(), (0, 1));
        assert!(doc.mines_chord(1, 1, &mut fs));
        assert_eq!(doc.mines.outcome, PuzzleOutcome::Lost);
        assert_eq!(doc.mines.exploded_cell, Some((0, 0)));

        // Undo recovers cleanly from accidental mine hit
        assert!(doc.undo());
        assert_eq!(doc.mines.outcome, PuzzleOutcome::Playing);
    }

    #[test]
    fn sudoku_given_protection_erase_and_clear_notes() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        doc.select_sudoku_diff(SudokuDiff::Hard);

        // (3, 0) is given `6` in Hard preset -> cannot overwrite or erase
        assert!(doc.sudo.is_given(3, 0));
        assert!(!doc.sudo_input_digit(3, 0, 1, Some(false), &mut fs));
        assert!(!doc.sudo_erase(3, 0));
        assert_eq!(doc.sudo.value(3, 0), 6);

        // Auto-Notes -> Clear Notes round-trip
        assert!(doc.sudo_auto_notes());
        assert_ne!(doc.sudo.cell_notes(0, 0), 0);
        assert!(doc.sudo_clear_notes());
        assert_eq!(doc.sudo.cell_notes(0, 0), 0);
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_and_all_8_actions() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();

        // Board Scroll (cursor move) & Adjust (preset/difficulty cycle)
        doc.set_cursor(2, 2);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cursor(), (2, 3));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.cursor(), (3, 3));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Adjust("+1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nono.puzzle_idx, 1);

        // SetValue fallback on NID_APP_CTL + Focus
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("puzzle 2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.nono.puzzle_idx, 2);

        // Full command surface across Nonogram, Sudoku, Minesweeper, session & records
        for cmd in [
            "puzzle next",
            "puzzle prev",
            "fill 1 1",
            "mark 0 0",
            "clear 0 0",
            "markx on",
            "markx off",
            "custom",
            "custom",
            "game sudoku",
            "difficulty medium",
            "set 0 0 4",
            "note 1 0 3",
            "erase 0 0",
            "notes on",
            "notes off",
            "autonotes",
            "clearnotes",
            "new sudoku easy",
            "game mines",
            "difficulty 15",
            "reveal 5 5",
            "flag 0 0",
            "chord 5 5",
            "flagmode on",
            "flagmode off",
            "new mines 20",
            "cursor 4 4",
            "cursor up",
            "act",
            "digit 3",
            "hint",
            "verify",
            "undo",
            "reset",
            "save",
            "load",
            "records.save",
            "records.reset",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // Board Adjust on Sudoku and Minesweeper
        doc.switch_game(GameKind::Sudoku);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sudo.diff, SudokuDiff::Hard);
        doc.switch_game(GameKind::Minesweeper);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BOARD, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mines.density, MineDensity::Mines26);

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_verb",
            "game chess",
            "puzzle 99",
            "difficulty impossible",
            "fill 99 99",
            "set 0 0 12",
            "reveal 50 50",
            "digit 99",
            "markx maybe",
            "notes maybe",
            "flagmode maybe",
            "act sideways",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut fs = MemoryFs::new();
        let mut doc = LogicGridDoc::new();
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "LogicGridDoc::new() must log app.start"
        );

        let tree = build_semantic_tree(&doc);
        let mut dispatch_log = SemanticLogger::new("logicgrid");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            88,
            Some(SemanticAction::SetValue("game sudoku")),
            &mut dispatch_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.active_game, GameKind::Sudoku);
        assert_eq!(dispatch_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(dispatch_log.last().unwrap().verb, "command");
        assert_eq!(dispatch_log.last().unwrap().target, "LogicGrid Control");

        merge_semantic_log(&mut doc.sem_log, &dispatch_log);
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = LogicGridDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"logicgrid\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&LogicGridDoc::new())"
        );
    }
}
