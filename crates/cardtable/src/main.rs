//! CardTable 4-in-1 — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! classic card game suite: Klondike Solitaire, FreeCell, Spider Solitaire, and Blackjack AI.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod blackjack;
mod cards;
mod engine;
mod freecell;
mod klondike;
mod layout;
mod persist;
mod semantic;
mod spider;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::CardTableDoc::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, MAX_NODES, NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::blackjack::{evaluate_hand, BjOutcome, BjPhase, BlackjackState};
    use crate::cards::{Card, GameKind, PileRef, SmartAction, Suit};
    use crate::engine::{CardTableDoc, MAX_UNDO};
    use crate::freecell::{supermove_capacity, FreeCellState};
    use crate::klondike::{KlondikeDraw, KlondikeState};
    use crate::layout::{WIN_H, WIN_W};
    use crate::persist::{load_game_from_fs, load_stats_from_fs, SAVE_PATH, STATS_PATH};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_AUTO, NID_CMD_INPUT,
        NID_FELT_BASE, NID_HINT, NID_LOAD_GAME, NID_LOG_SCROLL, NID_METRIC_2, NID_MODE_BASE,
        NID_NEW_DEAL, NID_QUICK_BASE, NID_SAVE_GAME, NID_SMART_BASE, NID_SMART_SCROLL,
        NID_TABLE_BANNER, NID_TAB_BASE, NID_UNDO,
    };
    use crate::spider::{SpiderMode, SpiderState, SP_TOTAL_CARDS};

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    fn verify_52_unique_cards(cards: &[Card]) {
        assert_eq!(cards.len(), 52, "deck must contain exactly 52 cards");
        let mut seen = BTreeSet::new();
        for c in cards {
            assert!((1..=13).contains(&c.rank), "invalid rank {}", c.rank);
            assert!(
                seen.insert((c.suit.index(), c.rank)),
                "duplicate card {:?}",
                c
            );
        }
    }

    // ========================================================================
    // 1. Klondike Solitaire Tests
    // ========================================================================

    #[test]
    fn klondike_opening_showcase_conserves_52_cards_and_looks_alive() {
        let kl = KlondikeState::new_opening_showcase();
        let mut all = alloc::vec::Vec::new();
        all.extend_from_slice(&kl.stock);
        all.extend_from_slice(&kl.waste);
        for f in &kl.foundations {
            all.extend_from_slice(f);
        }
        for c in &kl.tableau {
            all.extend_from_slice(c);
        }
        verify_52_unique_cards(&all);

        assert!(kl.foundation_count() >= 3, "opening showcase must have cards on foundations");
        assert!(!kl.waste.is_empty(), "opening showcase should have an inviting waste card");
        assert!(kl.score > 0 && kl.moves >= 4);
        assert!(!kl.smart_moves().is_empty(), "opening showcase must have immediate legal moves");
    }

    #[test]
    fn klondike_legal_illegal_moves_draw1_draw3_recycle_and_auto_foundation() {
        let mut kl = KlondikeState::new_opening_showcase();
        // Legal move: 6C (col 5 top) -> 7H (col 3 top)
        assert!(kl.move_col_to_col(5, 5, 3).is_ok());
        // Illegal move: placing non-King onto empty Col 0
        let err = kl.move_col_to_col(1, 0, 0);
        assert!(err.is_err(), "non-King onto empty column must be rejected");
        // Legal move: KD (col 6 top) -> empty Col 0
        assert!(kl.move_col_to_col(6, 6, 0).is_ok());
        // Legal move: Waste QS -> KD on Col 0
        assert!(kl.move_waste_to_col(0).is_ok());

        // Switch to Draw-3, draw through stock and verify recycle preserves 52 cards
        kl.draw_mode = KlondikeDraw::Three;
        let initial_stock = kl.stock.len();
        assert!(kl.draw_stock().is_ok());
        assert_eq!(kl.stock.len(), initial_stock - 3);
        while !kl.stock.is_empty() {
            assert!(kl.draw_stock().is_ok());
        }
        let waste_before_recycle = kl.waste.len();
        assert!(kl.draw_stock().is_ok(), "empty stock must recycle waste");
        assert_eq!(kl.stock.len(), waste_before_recycle);
        assert!(kl.waste.is_empty());

        // Auto-foundation on a constructed state with Aces & 2s
        let mut end = KlondikeState::new_deal(99, KlondikeDraw::One);
        end.stock.clear();
        end.waste.clear();
        for c in &mut end.tableau {
            c.clear();
        }
        for f in &mut end.foundations {
            f.clear();
        }
        for (si, suit) in Suit::ALL.iter().copied().enumerate() {
            for r in 1..=12 {
                end.foundations[si].push(Card::new(suit, r, true));
            }
            end.tableau[si].push(Card::new(suit, 13, true));
        }
        assert!(end.can_auto_complete());
        let first = end.auto_foundation_step();
        assert!(first.is_some());
        assert_eq!(end.foundation_count(), 49);
        let rest = end.auto_complete_all();
        assert_eq!(rest, 3);
        assert!(end.won);
        assert_eq!(end.foundation_count(), 52);
    }

    // ========================================================================
    // 2. FreeCell Tests
    // ========================================================================

    #[test]
    fn freecell_deal_supermove_capacity_legal_moves_and_win_step() {
        // Verify exact classic supermove formula: (1 + empty_free) * 2^(empty_other_cascades)
        assert_eq!(supermove_capacity(0, 0), 1);
        assert_eq!(supermove_capacity(4, 0), 5);
        assert_eq!(supermove_capacity(4, 1), 10);
        assert_eq!(supermove_capacity(2, 2), 12);
        assert_eq!(supermove_capacity(3, 3), 32);

        let fc = FreeCellState::new_deal(3001);
        let mut all = alloc::vec::Vec::new();
        for col in &fc.cascades {
            for &c in col {
                assert!(c.face_up, "all 52 FreeCell cards must be face-up");
                all.push(c);
            }
        }
        verify_52_unique_cards(&all);
        assert_eq!(fc.display_supermove_capacity(), 5);

        // Construct exact supermove test:
        // 1 empty freecell, 1 empty cascade (col 7), 3-card alternating sequence in col 0: 9S, 8H, 7C
        // Moving to NON-empty col 1 (10D): capacity = (1+1)*2^1 = 4 -> 3 cards LEGAL!
        // Moving to EMPTY col 7: destination col excluded! capacity = (1+1)*2^0 = 2 -> 3 cards ILLEGAL!
        let mut st = FreeCellState::new_deal(7);
        for c in &mut st.cascades {
            c.clear();
        }
        st.freecells = [
            Some(Card::new(Suit::Clubs, 2, true)),
            Some(Card::new(Suit::Clubs, 3, true)),
            Some(Card::new(Suit::Clubs, 4, true)),
            None,
        ];
        st.cascades[0] = alloc::vec![
            Card::new(Suit::Spades, 9, true),
            Card::new(Suit::Hearts, 8, true),
            Card::new(Suit::Clubs, 7, true),
        ];
        st.cascades[1] = alloc::vec![Card::new(Suit::Diamonds, 10, true)];
        // Fill cols 2..6 with dummy cards so only col 7 is empty
        for i in 2..7 {
            st.cascades[i].push(Card::new(Suit::Spades, 13, true));
        }
        assert_eq!(st.max_supermove_to(1), 4);
        assert_eq!(st.max_supermove_to(7), 2);
        assert!(
            st.move_col_to_col(0, 0, 7).is_err(),
            "3-card move into the only empty cascade must be blocked by supermove capacity 2"
        );
        assert!(
            st.move_col_to_col(0, 0, 1).is_ok(),
            "3-card move onto 10D with capacity 4 must succeed"
        );
        assert_eq!(st.cascades[1].len(), 4);

        // Win step test: 51 cards on foundations + KD in FreeCell 0
        let mut win_fc = FreeCellState::new_deal(11);
        for c in &mut win_fc.cascades {
            c.clear();
        }
        win_fc.freecells = [None; 4];
        for (si, suit) in Suit::ALL.iter().copied().enumerate() {
            let max_r = if si == 3 { 12 } else { 13 };
            for r in 1..=max_r {
                win_fc.foundations[si].push(Card::new(suit, r, true));
            }
        }
        win_fc.freecells[0] = Some(Card::new(Suit::Diamonds, 13, true));
        assert!(!win_fc.won);
        assert!(win_fc.move_freecell_to_foundation(0, 3).is_ok());
        assert!(win_fc.won);
        assert_eq!(win_fc.foundation_count(), 52);
    }

    // ========================================================================
    // 3. Spider Solitaire Tests
    // ========================================================================

    #[test]
    fn spider_104_card_deal_same_suit_rule_and_ka_run_collapse() {
        let sp1 = SpiderState::new_deal(4001, SpiderMode::OneSuit);
        assert_eq!(sp1.total_cards(), SP_TOTAL_CARDS);
        assert_eq!(sp1.stock.len(), 50);
        assert_eq!(sp1.deals_remaining(), 5);
        assert_eq!(sp1.tableau_card_count(), 54);

        let sp2 = SpiderState::new_deal(4002, SpiderMode::TwoSuit);
        assert_eq!(sp2.total_cards(), SP_TOTAL_CARDS);
        // Verify 52 Spades + 52 Hearts in 2-Suit mode
        let mut spades = 0usize;
        let mut hearts = 0usize;
        for c in sp2.stock.iter().chain(sp2.columns.iter().flatten()) {
            match c.suit {
                Suit::Spades => spades += 1,
                Suit::Hearts => hearts += 1,
                _ => panic!("2-suit Spider must only contain Spades & Hearts"),
            }
        }
        assert_eq!((spades, hearts), (52, 52));

        // Construct K..2 of Spades in Col 0 + Ace of Spades in Col 1; moving AS onto 2S collapses K..A!
        let mut st = SpiderState::new_deal(4003, SpiderMode::TwoSuit);
        for c in &mut st.columns {
            c.clear();
        }
        st.columns[0].push(Card::new(Suit::Hearts, 9, false)); // hidden card under the run
        for r in (2..=13).rev() {
            st.columns[0].push(Card::new(Suit::Spades, r, true));
        }
        st.columns[1].push(Card::new(Suit::Spades, 1, true));
        // Mixed-suit tail test in Col 2: 9S, 8H cannot move together
        st.columns[2].push(Card::new(Suit::Spades, 9, true));
        st.columns[2].push(Card::new(Suit::Hearts, 8, true));
        assert!(!st.is_movable_tail(2, 0), "mixed-suit Spider tail cannot be lifted together");
        assert!(st.is_movable_tail(2, 1), "single top card can move");

        // Complete K..A run!
        let prev_score = st.score;
        let msg = st.move_col_to_col(1, 0, 0).expect("AS onto 2S must be legal");
        assert!(msg.contains("Completed K..A"));
        assert_eq!(st.completed_runs.len(), 1);
        assert_eq!(st.completed_runs[0], Suit::Spades);
        assert_eq!(st.score, prev_score - 1 + 100);
        // Hidden card in col 0 must now be flipped face-up!
        assert_eq!(st.columns[0].len(), 1);
        assert!(st.columns[0][0].face_up);

        // Stock Deal-10 blocked when a column is empty (and tableau has >= 10 cards)
        for i in 0..9 {
            st.columns[i].push(Card::new(Suit::Spades, 5, true));
            st.columns[i].push(Card::new(Suit::Spades, 4, true));
        }
        st.columns[9].clear();
        assert!(st.deal_row().is_err(), "Spider cannot deal with an empty column when >=10 cards on tableau");
        st.columns[9].push(Card::new(Suit::Spades, 6, true));
        let before_stock = st.stock.len();
        assert!(st.deal_row().is_ok());
        assert_eq!(st.stock.len(), before_stock - 10);
    }

    // ========================================================================
    // 4. Blackjack AI Tests
    // ========================================================================

    #[test]
    fn blackjack_soft_ace_math_dealer_soft17_3_to_2_payout_and_double_down() {
        // Soft Ace math checks
        let soft17 = evaluate_hand(&[Card::new(Suit::Spades, 1, true), Card::new(Suit::Hearts, 6, true)]);
        assert_eq!((soft17.total, soft17.soft, soft17.is_blackjack, soft17.is_bust), (17, true, false, false));

        let hard17 = evaluate_hand(&[
            Card::new(Suit::Spades, 1, true),
            Card::new(Suit::Hearts, 6, true),
            Card::new(Suit::Clubs, 10, true),
        ]);
        assert_eq!((hard17.total, hard17.soft, hard17.is_bust), (17, false, false));

        let two_aces = evaluate_hand(&[Card::new(Suit::Spades, 1, true), Card::new(Suit::Diamonds, 1, true)]);
        assert_eq!((two_aces.total, two_aces.soft), (12, true));

        let natural = evaluate_hand(&[Card::new(Suit::Spades, 1, true), Card::new(Suit::Hearts, 13, true)]);
        assert_eq!((natural.total, natural.soft, natural.is_blackjack), (21, true, true));

        // 3:2 Natural Blackjack payout ($100 bet -> +$150 profit -> $1,150 bankroll)
        let mut bj = BlackjackState::new_betting(5001, 1000);
        assert!(bj
            .deal_custom_hand(
                Card::new(Suit::Spades, 1, true),
                Card::new(Suit::Hearts, 13, true),
                Card::new(Suit::Clubs, 9, true),
                Card::new(Suit::Diamonds, 8, false),
                100
            )
            .is_ok());
        assert_eq!(bj.phase, BjPhase::RoundOver);
        assert_eq!(bj.outcome, BjOutcome::PlayerBlackjack);
        assert_eq!(bj.bankroll, 1150, "3:2 Blackjack payout must net +$150 on $100 bet");

        // Casino Dealer HITS Soft 17 (A + 6) and STANDS Hard 17 (10 + 7)
        let mut bj_s17 = BlackjackState::new_betting(5002, 1000);
        // Push deterministic card onto top of shoe (3 -> dealer hits Soft 17 -> 20!)
        bj_s17.shoe.push(Card::new(Suit::Clubs, 3, false));
        assert!(bj_s17
            .deal_custom_hand(
                Card::new(Suit::Spades, 10, true),
                Card::new(Suit::Hearts, 9, true), // Player 19
                Card::new(Suit::Diamonds, 1, true),
                Card::new(Suit::Clubs, 6, false), // Dealer Soft 17
                50
            )
            .is_ok());
        assert!(bj_s17.stand().is_ok());
        assert_eq!(bj_s17.dealer_hand.len(), 3, "Dealer MUST hit Soft 17");
        assert_eq!(bj_s17.dealer_full_value().total, 20);
        assert_eq!(bj_s17.outcome, BjOutcome::DealerWin);
        assert_eq!(bj_s17.bankroll, 950);

        // Dealer STANDS Hard 17 (10 + 7)
        let mut bj_h17 = BlackjackState::new_betting(5003, 1000);
        bj_h17.shoe.push(Card::new(Suit::Clubs, 3, false));
        assert!(bj_h17
            .deal_custom_hand(
                Card::new(Suit::Spades, 10, true),
                Card::new(Suit::Hearts, 8, true), // Player 18
                Card::new(Suit::Diamonds, 10, true),
                Card::new(Suit::Clubs, 7, false), // Dealer Hard 17
                50
            )
            .is_ok());
        assert!(bj_h17.stand().is_ok());
        assert_eq!(bj_h17.dealer_hand.len(), 2, "Dealer MUST stand Hard 17");
        assert_eq!(bj_h17.outcome, BjOutcome::PlayerWin);
        assert_eq!(bj_h17.bankroll, 1050);

        // Double Down: doubles wager ($50 -> $100), takes exactly 1 card, runs Dealer AI
        let mut bj_dbl = BlackjackState::new_betting(5004, 1000);
        // Shoe pops from end: first player gets 10 (total 21), then dealer has 10+8=18 stands!
        bj_dbl.shoe.push(Card::new(Suit::Spades, 10, false));
        assert!(bj_dbl
            .deal_custom_hand(
                Card::new(Suit::Hearts, 6, true),
                Card::new(Suit::Clubs, 5, true), // Player 11
                Card::new(Suit::Diamonds, 10, true),
                Card::new(Suit::Spades, 8, false), // Dealer 18
                50
            )
            .is_ok());
        assert!(bj_dbl.can_double());
        assert!(bj_dbl.double_down().is_ok());
        assert_eq!(bj_dbl.active_wager, 100);
        assert_eq!(bj_dbl.player_hand.len(), 3);
        assert_eq!(bj_dbl.player_value().total, 21);
        assert_eq!(bj_dbl.outcome, BjOutcome::PlayerWin);
        assert_eq!(bj_dbl.bankroll, 1100);
    }

    // ========================================================================
    // 5. Hint, 24-Level Undo & MemoryFs Persistence Tests
    // ========================================================================

    #[test]
    fn hint_24_level_undo_and_memory_fs_stats_save_load_roundtrip() {
        let mut fs = MemoryFs::new();
        let mut doc = CardTableDoc::new();

        // Hint works across all 4 games
        for g in GameKind::ALL {
            doc.switch_game(g);
            doc.compute_hint();
            assert!(doc.hint.is_some(), "expected a valid hint for {:?}", g);
        }

        // 24-level Undo stack cap & exact restoration
        doc.switch_game(GameKind::Klondike);
        let initial_stock = doc.klondike.stock.len();
        for _ in 0..30 {
            assert!(doc.execute_smart_action(SmartAction::KlDraw, &mut fs));
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO, "undo stack must cap at 24");
        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert_ne!(doc.klondike.stock.len(), initial_stock); // 30 - 24 = 6 draws remain

        // Save/Load active game + Stats round-trip via MemoryFs
        doc.stats.klondike.wins = 4;
        doc.stats.klondike.best_score = 785;
        doc.stats.freecell.wins = 2;
        doc.stats.spider.wins = 1;
        doc.blackjack.bankroll = 1350;
        doc.save_stats(&mut fs);
        assert!(doc.save_game(&mut fs).is_ok());

        let loaded_stats = load_stats_from_fs(&fs).expect("stats.json must reload");
        assert_eq!(loaded_stats.klondike.wins, 4);
        assert_eq!(loaded_stats.klondike.best_score, 785);
        assert_eq!(loaded_stats.bj_bankroll, 1350);
        assert!(fs.read_file(STATS_PATH, 4096).is_ok());
        assert!(fs.read_file(SAVE_PATH, 65536).is_ok());

        let snap_kl = doc.klondike.clone();
        let snap_bj = doc.blackjack.clone();
        let bundle = load_game_from_fs(&fs).expect("save.json must reload");
        assert_eq!(bundle.klondike, snap_kl);
        assert_eq!(bundle.blackjack, snap_bj);

        let mut doc2 = CardTableDoc::new();
        doc2.new_deal(&mut fs);
        assert!(doc2.load_game(&fs).is_ok());
        assert_eq!(doc2.klondike, snap_kl);
        assert_eq!(doc2.blackjack, snap_bj);
    }

    // ========================================================================
    // 6. Full Semantic UI & Zero-Overlap Invariants Across All 4 Tabs
    // ========================================================================

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_actions_across_all_4_games() {
        let mut fs = MemoryFs::new();
        let mut doc = CardTableDoc::new();

        for g in GameKind::ALL {
            doc.switch_game(g);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            assert!(tree.len() <= MAX_NODES, "{:?} exceeded MAX_NODES", g);

            let interactive = tree
                .nodes()
                .iter()
                .filter(|n| (n.states & ST_INTERACTIVE) != 0)
                .count();
            std::println!(
                "semantic {:?}: total={} interactive={}",
                g,
                tree.len(),
                interactive
            );
            assert!(
                (35..=80).contains(&interactive),
                "{:?} interactive count {} outside [35, 80] (total {})",
                g,
                interactive,
                tree.len()
            );

            // Strictly verify ZERO pairwise overlap among ALL semantic nodes!
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    assert!(
                        !rects_overlap(nodes[i].rect, nodes[j].rect),
                        "{:?}: semantic nodes {} ('{}' {:?}) and {} ('{}' {:?}) OVERLAP!",
                        g,
                        nodes[i].id,
                        nodes[i].label,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].label,
                        nodes[j].rect,
                    );
                }
            }
        }

        // Verify handle_semantic_act mutates visible state and returns SemanticOutcome::Ok
        doc.switch_game(GameKind::Klondike);
        let fp0 = build_semantic_tree(&doc).fingerprint();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FELT_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let fp1 = build_semantic_tree(&doc).fingerprint();
        assert_ne!(fp0, fp1, "Klondike Stock invoke must mutate semantic tree");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HINT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.hint.is_some());

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch via Tab to FreeCell & run Smart Move 0 + Auto-Foundation
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::FreeCell);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SMART_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUTO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch to Spider, toggle 2-Suit mode & deal 10
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Spider);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.spider.mode, SpiderMode::TwoSuit);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FELT_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.spider.deals_remaining(), 4);

        // Switch to Blackjack, stand hand, set bet $100 via quick strip, deal new hand, save & reload
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Blackjack);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FELT_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.phase, BjPhase::RoundOver);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_BASE + 6, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 100);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE_GAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_NEW_DEAL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD_GAME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 100);

        // Command textbox semantic SetValue
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CMD_INPUT, SemanticAction::SetValue("klondike")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::Klondike);

        // Pile click test
        doc.click_pile(PileRef::Waste, &mut fs);
        assert!(doc.selected == Some(PileRef::Waste) || doc.klondike.waste.is_empty());
    }

    #[test]
    fn double_click_auto_foundation_bet_steppers_and_stack_hit_testing() {
        let mut fs = MemoryFs::new();
        let mut doc = CardTableDoc::new();

        // Klondike double-click sends eligible card straight to foundation
        // Draw next card from stock (opening showcase put 2H next in stock -> Waste!)
        assert!(doc.execute_smart_action(SmartAction::KlDraw, &mut fs));
        let before_fnd = doc.klondike.foundation_count();
        assert!(
            doc.double_click_pile(PileRef::Waste, &mut fs),
            "double-clicking Waste 2H must send it straight onto AH foundation"
        );
        assert_eq!(doc.klondike.foundation_count(), before_fnd + 1);

        // Blackjack bet steppers $25 / $50 / $100 & Rebuy
        doc.switch_game(GameKind::Blackjack);
        // Settle initial live hand so betting is open
        if doc.blackjack.phase == BjPhase::PlayerTurn {
            assert!(doc.execute_smart_action(SmartAction::BjStand, &mut fs));
        }
        assert!(doc.execute_smart_action(SmartAction::BjSetBet(25), &mut fs));
        assert_eq!(doc.blackjack.bet, 25);
        assert!(doc.execute_smart_action(SmartAction::BjSetBet(50), &mut fs));
        assert_eq!(doc.blackjack.bet, 50);
        assert!(doc.execute_smart_action(SmartAction::BjSetBet(100), &mut fs));
        assert_eq!(doc.blackjack.bet, 100);
        assert!(doc.execute_smart_action(SmartAction::BjAdjustBet(25), &mut fs));
        assert_eq!(doc.blackjack.bet, 125);
        assert!(doc.execute_smart_action(SmartAction::BjRebuy, &mut fs));
        assert_eq!(doc.blackjack.bankroll, 1000);

        // Dynamic stack compression keeps even a 19-card Spider cascade inside column bounds
        let col_r = crate::layout::sp_col_rect(0);
        let deep: alloc::vec::Vec<Card> = (0..19)
            .map(|i| Card::new(Suit::Spades, ((i % 13) + 1) as u8, i >= 5))
            .collect();
        let last_r = crate::layout::stack_card_rect(col_r, crate::layout::SP_CARD_H, &deep, 18);
        assert!(last_r.bottom <= col_r.bottom, "compressed card must stay within column rect");
        let hit = crate::layout::hit_stack_card(
            col_r,
            crate::layout::SP_CARD_H,
            &deep,
            last_r.left + 10,
            last_r.bottom - 10,
        );
        assert_eq!(hit, Some(18), "hitting exposed bottom card must return top index 18");
    }

    #[test]
    fn spider_8_run_win_klondike_fnd_rescue_and_command_parser() {
        // Spider 8th completed K..A run triggers win!
        let mut sp = SpiderState::new_deal(4010, SpiderMode::OneSuit);
        sp.completed_runs = alloc::vec![Suit::Spades; 7];
        for c in &mut sp.columns {
            c.clear();
        }
        for r in (2..=13).rev() {
            sp.columns[0].push(Card::new(Suit::Spades, r, true));
        }
        sp.columns[1].push(Card::new(Suit::Spades, 1, true));
        assert!(!sp.won);
        assert!(sp.move_col_to_col(1, 0, 0).is_ok());
        assert!(sp.won);
        assert_eq!(sp.completed_runs.len(), 8);

        // Klondike foundation -> tableau rescue move
        let mut kl = KlondikeState::new_opening_showcase();
        let before_total = kl.total_cards();
        assert_eq!(before_total, 52);
        kl.tableau[1].push(Card::new(Suit::Hearts, 3, true));
        let before_score = kl.score;
        assert!(kl.move_foundation_to_col(0, 1).is_ok(), "2S from Fnd 0 -> 3H on Col 1 must be legal");
        assert_eq!(kl.score, (before_score - 15).max(0));
        assert_eq!(kl.tableau[1].last(), Some(&Card::new(Suit::Spades, 2, true)));
        assert_eq!(kl.total_cards(), before_total + 1);

        // Text command parser across games
        let mut fs = MemoryFs::new();
        let mut doc = CardTableDoc::new();
        assert!(doc.exec_command("draw", &mut fs).is_ok());
        assert!(doc.exec_command("auto", &mut fs).is_ok());
        assert!(doc.exec_command("freecell", &mut fs).is_ok());
        assert_eq!(doc.active_game, GameKind::FreeCell);
        assert_eq!(doc.freecell.total_cards(), 52);
        assert!(doc.exec_command("blackjack", &mut fs).is_ok());
        assert!(doc.exec_command("stand", &mut fs).is_ok());
        assert!(doc.exec_command("bet 100", &mut fs).is_ok());
        assert_eq!(doc.blackjack.bet, 100);
        assert!(doc.exec_command("deal", &mut fs).is_ok());
    }

    // ========================================================================
    // 7. Semantic Control v3 + Bounded Semantic Log v1 + Schema Contract Tests
    // ========================================================================

    #[test]
    fn semantic_v3_commands_all_8_actions_setvalue_fallback_scroll_and_adjust() {
        let mut fs = MemoryFs::new();
        let mut doc = CardTableDoc::new();

        // Startup lifecycle event recorded immediately
        assert!(
            doc.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle event must be logged on startup"
        );

        // Verify NID_APP_CTL, Role::Canvas, Role::ScrollArea, parent_id links
        let tree0 = build_semantic_tree(&doc);
        tree0.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree0.find(NID_APP_CTL).unwrap().label, "CardTable Control");
        assert_eq!(tree0.find(NID_TABLE_BANNER).unwrap().role, Role::Canvas);
        assert_eq!(tree0.find(NID_SMART_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(tree0.find(NID_LOG_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(tree0.find(NID_FELT_BASE).unwrap().parent_id, NID_TABLE_BANNER);
        assert_eq!(tree0.find(NID_SMART_BASE).unwrap().parent_id, NID_SMART_SCROLL);

        // Command & SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Klondike"));

        // Mode, Toggle, Focus, Move, Smart, Hint, Undo, Clear, New with deterministic seed
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.klondike.draw_mode, KlondikeDraw::Three);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HINT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.hint.is_some());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HINT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.hint.is_none());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CMD_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mode draw1")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.klondike.draw_mode, KlondikeDraw::One);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("move c6 c4")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("smart 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("new seed=7777")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.klondike.seed, 7777);

        // Scroll log & smart moves via Scroll action and command
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("up")),
            SemanticOutcome::Ok
        );
        assert!(doc.log_scroll >= 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOG_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.log_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SMART_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("scroll log bottom")),
            SemanticOutcome::Ok
        );

        // Switch to FreeCell & Spider via game command
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TABLE_BANNER, SemanticAction::Command("game freecell")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_game, GameKind::FreeCell);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mode fast")),
            SemanticOutcome::Ok
        );
        assert!(!doc.freecell.safe_auto);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("game spider")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mode 2suit")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.spider.mode, SpiderMode::TwoSuit);

        // Switch to Blackjack: verify Role::Slider on NID_METRIC_2 + Adjust & bet command
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("game blackjack")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("stand")),
            SemanticOutcome::Ok
        );
        let bj_tree = build_semantic_tree(&doc);
        bj_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(bj_tree.find(NID_METRIC_2).unwrap().role, Role::Slider);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_METRIC_2, SemanticAction::Adjust("+25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 75);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_METRIC_2, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 100);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_METRIC_2, SemanticAction::SetValue("125")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 125);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("bet -25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 100);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("rebuy")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bankroll, 1000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("quick 4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.blackjack.bet, 25);

        // Save, Load, Stats Save/Reset commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("load")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("stats.save")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("stats.reset")),
            SemanticOutcome::Ok
        );

        // Malformed commands cleanly return Unsupported
        for bad in ["", "unknown_xyz", "game chess", "mode invalid", "smart 99", "quick 99", "bet bogus"] {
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
        let mut doc = CardTableDoc::new();
        let tree = build_semantic_tree(&doc);
        let mut logger = core::mem::replace(
            &mut doc.sem_log,
            app_semantic::SemanticLogger::new("cardtable"),
        );

        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue("game freecell")),
            &mut logger,
            500,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.active_game, GameKind::FreeCell);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "CardTable Control");

        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_artifact() {
        let doc = CardTableDoc::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "cardtable schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"cardtable\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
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
            "checked-in semantic.schema.json must match schema_json(&CardTableDoc::new())"
        );
    }
}
