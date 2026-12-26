//! CardTable 4-in-1 — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//!
//! Guarantees across ALL 4 games:
//! - `<= 96` total nodes (`35..=80` labeled interactive controls)
//! - Unique non-zero IDs, strictly in-bounds and strictly pairwise non-overlapping `Rect`s
//! - Smart legal-move, Draw, Auto-Foundation, Hit/Stand/Double, and direct pile controls
//!   so both human players and LLM agents can play all 4 games smoothly!

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::blackjack::BjPhase;
use crate::cards::{FocusField, GameKind, PileRef};
use crate::engine::CardTableDoc;
use crate::freecell::{FC_CASCADES, FC_CELLS, FC_FOUNDATIONS};
use crate::klondike::{KlondikeDraw, KL_COLS, KL_FOUNDATIONS};
use crate::layout::{
    self, AUTO_BTN_RECT, BJ_DEALER_RECT, BJ_PLAYER_RECT, BJ_POT_RECT, CMD_INPUT_RECT,
    CMD_RUN_RECT, HINT_BTN_RECT, LOAD_BTN_RECT, MAX_SMART_MOVES, METRIC_1_RECT, METRIC_2_RECT,
    NEW_BTN_RECT, QUICK_STRIP_COUNT, RESET_STATS_RECT, SAVE_BTN_RECT, SAVE_STATS_RECT,
    STATS_LINE1_RECT, STATS_LINE2_RECT, STATUS_RECT, TABLE_AUX1_RECT, TABLE_AUX2_RECT,
    TABLE_BANNER_RECT, UNDO_BTN_RECT, VISIBLE_LOG_ROWS,
};
use crate::spider::{SpiderMode, SP_COLS};

// Stable unique non-zero semantic node IDs
pub const NID_TAB_BASE: u32 = 10; // 10..=13 (Klondike, FreeCell, Spider, Blackjack)
pub const NID_MODE_BASE: u32 = 14; // 14..=15
pub const NID_AUTO: u32 = 16;
pub const NID_HINT: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_NEW_DEAL: u32 = 19;

pub const NID_TABLE_BANNER: u32 = 20;
pub const NID_TABLE_AUX1: u32 = 21;
pub const NID_TABLE_AUX2: u32 = 22;

// Active felt nodes (30..=45)
pub const NID_FELT_BASE: u32 = 30;
// Klondike: 30=Stock, 31=Waste, 32..=35=Fnd 0..3, 36..=42=Col 0..6
// FreeCell: 30..=33=FreeCell 0..3, 34..=37=Fnd 0..3, 38..=45=Cascade 0..7
// Spider:   30=Stock Deal-10, 31=Runs Label, 32..=41=Col 0..9
// Blackjack: 30=Dealer Label, 31=Pot Label, 32=Player Label, 33..=36=Deal/Hit/Stand/Double

pub const NID_QUICK_BASE: u32 = 50; // 50..=59 (10 below-felt quick buttons)

pub const NID_METRIC_1: u32 = 60;
pub const NID_METRIC_2: u32 = 61;
pub const NID_PRIMARY_BASE: u32 = 62; // 62..=64 (3 sidebar primary action buttons)

pub const NID_SMART_BASE: u32 = 65; // 65..=74 (up to 10 smart legal-move buttons)

pub const NID_LOG_BASE: u32 = 76; // 76..=77 (up to 2 recent log entries)
pub const NID_CMD_INPUT: u32 = 78;
pub const NID_CMD_RUN: u32 = 79;
pub const NID_SAVE_GAME: u32 = 80;
pub const NID_LOAD_GAME: u32 = 81;

pub const NID_SAVE_STATS: u32 = 82;
pub const NID_RESET_STATS: u32 = 83;
pub const NID_STATS_1: u32 = 84;
pub const NID_STATS_2: u32 = 85;
pub const NID_STATUS: u32 = 86;

pub fn build_semantic_tree(doc: &CardTableDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Bar (10 interactive controls)
    for (i, kind) in GameKind::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_TAB_BASE + i as u32,
            layout::game_tab_rect(i),
            kind.title(),
            doc.active_game == kind,
            false,
        );
    }

    let (m0_lbl, m0_sel, m1_lbl, m1_sel) = match doc.active_game {
        GameKind::Klondike => (
            "Klondike Draw-1 Mode",
            doc.klondike.draw_mode == KlondikeDraw::One,
            "Klondike Draw-3 Mode",
            doc.klondike.draw_mode == KlondikeDraw::Three,
        ),
        GameKind::FreeCell => (
            "FreeCell Safe Auto-Foundation",
            doc.freecell.safe_auto,
            "FreeCell Fast Auto-Foundation",
            !doc.freecell.safe_auto,
        ),
        GameKind::Spider => (
            "Spider 1-Suit Beginner",
            doc.spider.mode == SpiderMode::OneSuit,
            "Spider 2-Suit Classic",
            doc.spider.mode == SpiderMode::TwoSuit,
        ),
        GameKind::Blackjack => (
            "Decrease Bet $25",
            false,
            "Increase Bet $25",
            false,
        ),
    };
    tree.button(NID_MODE_BASE, layout::mode_btn_rect(0), m0_lbl, true, m0_sel);
    tree.button(NID_MODE_BASE + 1, layout::mode_btn_rect(1), m1_lbl, true, m1_sel);

    let auto_lbl = match doc.active_game {
        GameKind::Klondike | GameKind::FreeCell => "Auto-Foundation (A)",
        GameKind::Spider => "Auto Best Move (A)",
        GameKind::Blackjack => "Strategy Advice (A)",
    };
    tree.button(NID_AUTO, AUTO_BTN_RECT, auto_lbl, true, false);
    tree.button(NID_HINT, HINT_BTN_RECT, "Hint Best Legal Move (H)", true, doc.hint.is_some());
    tree.button(NID_UNDO, UNDO_BTN_RECT, "Undo Last Move (U)", doc.can_undo(), false);
    tree.button(NID_NEW_DEAL, NEW_BTN_RECT, "New Deal (N)", true, false);

    // 2. Felt Header (1 label + 2 interactive)
    let banner = doc.banner_text();
    tree.label_val(NID_TABLE_BANNER, TABLE_BANNER_RECT, doc.active_game.tab_label(), &banner);
    let (aux1_lbl, aux2_lbl) = match doc.active_game {
        GameKind::Klondike => (
            format!("Draw Stock ({})", doc.klondike.stock.len()),
            String::from("Auto-Complete Klondike"),
        ),
        GameKind::FreeCell => (
            format!("Auto-Fnd (Super x{})", doc.freecell.display_supermove_capacity()),
            String::from("Auto-Complete FreeCell"),
        ),
        GameKind::Spider => (
            format!("Deal 10 Cards ({})", doc.spider.deals_remaining()),
            String::from("Play Best Spider Move"),
        ),
        GameKind::Blackjack => (
            format!("Deal Hand (${})", doc.blackjack.bet),
            String::from("Rebuy $1,000 Chips"),
        ),
    };
    tree.button(NID_TABLE_AUX1, TABLE_AUX1_RECT, &aux1_lbl, true, false);
    tree.button(NID_TABLE_AUX2, TABLE_AUX2_RECT, &aux2_lbl, true, false);

    // 3. Active Emerald Felt Controls (strictly pairwise non-overlapping!)
    match doc.active_game {
        GameKind::Klondike => {
            let stock_lbl = if doc.klondike.stock.is_empty() {
                String::from("Stock: Recycle Waste")
            } else {
                format!("Stock: Draw ({} cards)", doc.klondike.stock.len())
            };
            tree.button(NID_FELT_BASE, layout::kl_stock_rect(), &stock_lbl, true, false);

            let waste_lbl = match doc.klondike.waste.last() {
                Some(c) => format!("Waste: {} ({} cards)", c.code(), doc.klondike.waste.len()),
                None => String::from("Waste: Empty"),
            };
            tree.button(
                NID_FELT_BASE + 1,
                layout::kl_waste_rect(),
                &waste_lbl,
                !doc.klondike.waste.is_empty(),
                doc.selected == Some(PileRef::Waste),
            );

            for f in 0..KL_FOUNDATIONS {
                let lbl = match doc.klondike.foundations[f].last() {
                    Some(c) => format!("Foundation {}: {} ({})", f + 1, c.code(), doc.klondike.foundations[f].len()),
                    None => format!("Foundation {}: Empty (Ace)", f + 1),
                };
                tree.button(
                    NID_FELT_BASE + 2 + f as u32,
                    layout::kl_foundation_rect(f),
                    &lbl,
                    true,
                    doc.selected == Some(PileRef::Foundation(f)),
                );
            }
            for c in 0..KL_COLS {
                let lbl = match doc.klondike.tableau[c].last() {
                    Some(top) => format!("Col {}: {} ({} cards)", c + 1, top.code(), doc.klondike.tableau[c].len()),
                    None => format!("Col {}: Empty (King)", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                tree.button(NID_FELT_BASE + 6 + c as u32, layout::kl_col_rect(c), &lbl, true, sel);
            }
        }
        GameKind::FreeCell => {
            for cell in 0..FC_CELLS {
                let lbl = match doc.freecell.freecells[cell] {
                    Some(c) => format!("FreeCell {}: {}", cell + 1, c.code()),
                    None => format!("FreeCell {}: Empty", cell + 1),
                };
                tree.button(
                    NID_FELT_BASE + cell as u32,
                    layout::fc_cell_rect(cell),
                    &lbl,
                    true,
                    doc.selected == Some(PileRef::FreeCell(cell)),
                );
            }
            for f in 0..FC_FOUNDATIONS {
                let lbl = match doc.freecell.foundations[f].last() {
                    Some(c) => format!("Foundation {}: {} ({})", f + 1, c.code(), doc.freecell.foundations[f].len()),
                    None => format!("Foundation {}: Empty", f + 1),
                };
                tree.button(
                    NID_FELT_BASE + 4 + f as u32,
                    layout::fc_foundation_rect(f),
                    &lbl,
                    true,
                    false,
                );
            }
            for c in 0..FC_CASCADES {
                let lbl = match doc.freecell.cascades[c].last() {
                    Some(top) => format!("Cascade {}: {} ({})", c + 1, top.code(), doc.freecell.cascades[c].len()),
                    None => format!("Cascade {}: Empty", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                tree.button(NID_FELT_BASE + 8 + c as u32, layout::fc_col_rect(c), &lbl, true, sel);
            }
        }
        GameKind::Spider => {
            let stk_lbl = format!(
                "Spider Stock: Deal 10 ({} deals left)",
                doc.spider.deals_remaining()
            );
            tree.button(
                NID_FELT_BASE,
                layout::sp_stock_rect(),
                &stk_lbl,
                doc.spider.can_deal_row().is_ok(),
                false,
            );
            let runs_val = format!(
                "{}/8 K..A runs completed | Mode {}",
                doc.spider.completed_runs.len(),
                doc.spider.mode.label()
            );
            tree.label_val(NID_FELT_BASE + 1, layout::sp_runs_rect(), "Completed Runs", &runs_val);
            for c in 0..SP_COLS {
                let lbl = match doc.spider.columns[c].last() {
                    Some(top) => format!("Spider Col {}: {} ({})", c + 1, top.code(), doc.spider.columns[c].len()),
                    None => format!("Spider Col {}: Empty", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                tree.button(NID_FELT_BASE + 2 + c as u32, layout::sp_col_rect(c), &lbl, true, sel);
            }
        }
        GameKind::Blackjack => {
            tree.label_val(NID_FELT_BASE, BJ_DEALER_RECT, "Dealer Hand", &doc.bj_dealer_summary());
            let pot_val = format!(
                "{} | Bet ${} | Bankroll ${}",
                doc.blackjack.outcome.label(),
                if doc.blackjack.phase == BjPhase::PlayerTurn {
                    doc.blackjack.active_wager
                } else {
                    doc.blackjack.bet
                },
                doc.blackjack.bankroll
            );
            tree.label_val(NID_FELT_BASE + 1, BJ_POT_RECT, "Blackjack Table", &pot_val);
            tree.label_val(NID_FELT_BASE + 2, BJ_PLAYER_RECT, "Player Hand", &doc.bj_player_summary());

            tree.button(
                NID_FELT_BASE + 3,
                layout::bj_action_rect(0),
                &format!("Deal Hand (${})", doc.blackjack.bet),
                doc.blackjack.can_deal(),
                doc.blackjack.phase != BjPhase::PlayerTurn,
            );
            tree.button(
                NID_FELT_BASE + 4,
                layout::bj_action_rect(1),
                "Hit (Draw Card)",
                doc.blackjack.can_hit(),
                false,
            );
            tree.button(
                NID_FELT_BASE + 5,
                layout::bj_action_rect(2),
                "Stand (Hold Hand)",
                doc.blackjack.can_stand(),
                false,
            );
            tree.button(
                NID_FELT_BASE + 6,
                layout::bj_action_rect(3),
                "Double Down (2x Bet)",
                doc.blackjack.can_double(),
                false,
            );
        }
    }

    // 4. Below-Felt Quick Strip (10 interactive controls)
    let quick = doc.quick_strip_labels();
    for (i, &lbl) in quick.iter().enumerate().take(QUICK_STRIP_COUNT) {
        let full = format!("{}: {lbl}", doc.active_game.tab_label());
        tree.button(NID_QUICK_BASE + i as u32, layout::quick_strip_rect(i), &full, true, false);
    }

    // 5. Sidebar Card 1: Table HUD Metrics & 3 Primary Actions
    let (m1_k, m1_v) = doc.metric_1();
    let (m2_k, m2_v) = doc.metric_2();
    tree.label_val(NID_METRIC_1, METRIC_1_RECT, m1_k, &m1_v);
    tree.label_val(NID_METRIC_2, METRIC_2_RECT, m2_k, &m2_v);

    let prim_labels: [&str; 3] = match doc.active_game {
        GameKind::Klondike => ["Draw Stock", "Auto-Foundation", "Auto-Complete"],
        GameKind::FreeCell => ["Park in FreeCell", "Auto-Foundation", "Auto-Complete"],
        GameKind::Spider => ["Deal 10 Cards", "Play Best Move", "New Spider Deal"],
        GameKind::Blackjack => [
            if doc.blackjack.phase == BjPhase::PlayerTurn { "Hit Card" } else { "Deal Hand" },
            "Stand Hand",
            "Double Down",
        ],
    };
    for (i, &lbl) in prim_labels.iter().enumerate() {
        tree.button(NID_PRIMARY_BASE + i as u32, layout::primary_act_rect(i), lbl, true, false);
    }

    // 6. Sidebar Card 2: Smart Legal Moves (up to 10 interactive controls)
    let smart = doc.smart_moves();
    for (i, mv) in smart.iter().enumerate().take(MAX_SMART_MOVES) {
        let lbl = format!("Move: {}", mv.label);
        tree.button(NID_SMART_BASE + i as u32, layout::smart_move_rect(i), &lbl, true, i == 0);
    }

    // 7. Sidebar Card 3: Log, Command Input & Save/Load (5-6 interactive controls)
    let logs = doc.recent_logs();
    for (i, entry) in logs.iter().enumerate().take(VISIBLE_LOG_ROWS) {
        let lbl = format!("Log #{}", entry.seq);
        tree.list_item(NID_LOG_BASE + i as u32, layout::log_row_rect(i), &lbl, &entry.text, i == 0);
    }
    tree.textbox(
        NID_CMD_INPUT,
        CMD_INPUT_RECT,
        "Card Command (draw/hit/stand/double/bet 50/c2 c5)",
        &doc.command_input,
        doc.focus == FocusField::CommandInput,
    );
    tree.button(NID_CMD_RUN, CMD_RUN_RECT, "Run Command", true, false);
    tree.button(NID_SAVE_GAME, SAVE_BTN_RECT, "Save Active Game (.json)", true, false);
    tree.button(NID_LOAD_GAME, LOAD_BTN_RECT, "Load Saved Game (.json)", true, false);

    // 8. Sidebar Card 4: Career Stats (2 interactive + 2 labels)
    tree.button(NID_SAVE_STATS, SAVE_STATS_RECT, "Save Career Stats", true, false);
    tree.button(NID_RESET_STATS, RESET_STATS_RECT, "Reset Career Stats", true, false);
    tree.label(NID_STATS_1, STATS_LINE1_RECT, &doc.stats_line_1());
    tree.label(NID_STATS_2, STATS_LINE2_RECT, &doc.stats_line_2());

    // 9. Bottom Status Bar
    tree.label(NID_STATUS, STATUS_RECT, &doc.status);

    tree
}

/// Handle an OS-Native `OP_SEMANTIC_ACT` request, mutating state cleanly.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CardTableDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        id if (NID_TAB_BASE..NID_TAB_BASE + 4).contains(&id) => {
            doc.switch_game(GameKind::from_index((id - NID_TAB_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_MODE_BASE..NID_MODE_BASE + 2).contains(&id) => {
            doc.set_mode((id - NID_MODE_BASE) as usize, fs);
            SemanticOutcome::Ok
        }
        NID_AUTO => {
            doc.auto_foundation(fs);
            SemanticOutcome::Ok
        }
        NID_HINT => {
            doc.compute_hint();
            SemanticOutcome::Ok
        }
        NID_UNDO => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_NEW_DEAL => {
            doc.new_deal(fs);
            SemanticOutcome::Ok
        }
        NID_TABLE_AUX1 => {
            doc.handle_table_aux(0, fs);
            SemanticOutcome::Ok
        }
        NID_TABLE_AUX2 => {
            doc.handle_table_aux(1, fs);
            SemanticOutcome::Ok
        }
        // Active Felt Interactive Nodes
        id if (NID_FELT_BASE..NID_FELT_BASE + 16).contains(&id) => {
            let off = (id - NID_FELT_BASE) as usize;
            match doc.active_game {
                GameKind::Klondike => {
                    let pile = match off {
                        0 => Some(PileRef::Stock),
                        1 => Some(PileRef::Waste),
                        2..=5 => Some(PileRef::Foundation(off - 2)),
                        6..=12 => Some(PileRef::Column(off - 6)),
                        _ => None,
                    };
                    if let Some(p) = pile {
                        doc.click_pile(p, fs);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                GameKind::FreeCell => {
                    let pile = match off {
                        0..=3 => Some(PileRef::FreeCell(off)),
                        4..=7 => Some(PileRef::Foundation(off - 4)),
                        8..=15 => Some(PileRef::Column(off - 8)),
                        _ => None,
                    };
                    if let Some(p) = pile {
                        doc.click_pile(p, fs);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                GameKind::Spider => {
                    let pile = match off {
                        0 => Some(PileRef::Stock),
                        2..=11 => Some(PileRef::Column(off - 2)),
                        _ => None,
                    };
                    if let Some(p) = pile {
                        doc.click_pile(p, fs);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                GameKind::Blackjack => match off {
                    3..=6 => {
                        doc.click_pile(PileRef::BjAction(off - 3), fs);
                        SemanticOutcome::Ok
                    }
                    0..=2 => SemanticOutcome::Unsupported,
                    _ => SemanticOutcome::NotFound,
                },
            }
        }
        id if (NID_QUICK_BASE..NID_QUICK_BASE + QUICK_STRIP_COUNT as u32).contains(&id) => {
            doc.handle_quick_strip((id - NID_QUICK_BASE) as usize, fs);
            SemanticOutcome::Ok
        }
        id if (NID_PRIMARY_BASE..NID_PRIMARY_BASE + 3).contains(&id) => {
            doc.handle_primary_act((id - NID_PRIMARY_BASE) as usize, fs);
            SemanticOutcome::Ok
        }
        id if (NID_SMART_BASE..NID_SMART_BASE + MAX_SMART_MOVES as u32).contains(&id) => {
            let idx = (id - NID_SMART_BASE) as usize;
            if doc.invoke_smart_move(idx, fs) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LOG_BASE..NID_LOG_BASE + VISIBLE_LOG_ROWS as u32).contains(&id) => {
            let idx = (id - NID_LOG_BASE) as usize;
            let logs = doc.recent_logs();
            if let Some(entry) = logs.get(idx) {
                doc.status = format!("Log #{}: {}", entry.seq, entry.text);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CMD_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::CommandInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.command_input = String::from(val);
                doc.focus = FocusField::CommandInput;
                if let Err(e) = doc.exec_command(val, fs) {
                    doc.status = format!("Command error: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                let cmd = doc.command_input.clone();
                if let Err(e) = doc.exec_command(&cmd, fs) {
                    doc.status = format!("Command error: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_RUN => {
            let cmd = doc.command_input.clone();
            if let Err(e) = doc.exec_command(&cmd, fs) {
                doc.status = format!("Command error: {e}");
            } else {
                doc.command_input.clear();
            }
            doc.focus = FocusField::None;
            SemanticOutcome::Ok
        }
        NID_SAVE_GAME => {
            if let Err(e) = doc.save_game(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_GAME => {
            if let Err(e) = doc.load_game(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_STATS => {
            doc.save_stats(fs);
            SemanticOutcome::Ok
        }
        NID_RESET_STATS => {
            doc.reset_stats(fs);
            SemanticOutcome::Ok
        }
        NID_TABLE_BANNER | NID_METRIC_1 | NID_METRIC_2 | NID_STATS_1 | NID_STATS_2 | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
