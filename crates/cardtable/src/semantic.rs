//! CardTable 4-in-1 — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router.
//!
//! Guarantees across ALL 4 games:
//! - Reserved `NID_APP_CTL` (`id=1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - `<= 96` total nodes (`35..=80` labeled interactive controls), every interactive node carries
//!   `CAP_*` capability bits, hierarchical `parent_id` links (`Role::Canvas` & `Role::ScrollArea`)
//! - Unique non-zero IDs, strictly in-bounds and strictly pairwise non-overlapping `Rect`s
//! - Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`,
//!   `Scroll`, `Adjust`, `Command`) + `SetValue` fallback on `NID_APP_CTL`!

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SELECT,
    CAP_TOGGLE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::blackjack::BjPhase;
use crate::cards::{FocusField, GameKind, PileRef, SmartAction};
use crate::engine::{now_ms, CardTableDoc};
use crate::freecell::{FC_CASCADES, FC_CELLS, FC_FOUNDATIONS};
use crate::klondike::{KlondikeDraw, KL_COLS, KL_FOUNDATIONS};
use crate::layout::{
    self, APP_CTL_RECT, AUTO_BTN_RECT, BJ_DEALER_RECT, BJ_PLAYER_RECT, BJ_POT_RECT, CMD_INPUT_RECT,
    CMD_RUN_RECT, HINT_BTN_RECT, LOAD_BTN_RECT, LOG_HDR_RECT, MAX_SMART_MOVES, METRIC_1_RECT,
    METRIC_2_RECT, NEW_BTN_RECT, QUICK_STRIP_COUNT, RESET_STATS_RECT, SAVE_BTN_RECT,
    SAVE_STATS_RECT, SMART_HDR_RECT, STATS_LINE1_RECT, STATS_LINE2_RECT, STATUS_RECT,
    TABLE_AUX1_RECT, TABLE_AUX2_RECT, TABLE_BANNER_RECT, UNDO_BTN_RECT, VISIBLE_LOG_ROWS,
};
use crate::spider::{SpiderMode, SP_COLS};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved!)
pub const NID_TAB_BASE: u32 = 10; // 10..=13 (Klondike, FreeCell, Spider, Blackjack)
pub const NID_MODE_BASE: u32 = 14; // 14..=15
pub const NID_AUTO: u32 = 16;
pub const NID_HINT: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_NEW_DEAL: u32 = 19;

pub const NID_TABLE_BANNER: u32 = 20; // Role::Canvas parent for active felt controls
pub const NID_TABLE_AUX1: u32 = 21;
pub const NID_TABLE_AUX2: u32 = 22;

// Active felt nodes (30..=45, children of NID_TABLE_BANNER)
pub const NID_FELT_BASE: u32 = 30;
// Klondike: 30=Stock, 31=Waste, 32..=35=Fnd 0..3, 36..=42=Col 0..6
// FreeCell: 30..=33=FreeCell 0..3, 34..=37=Fnd 0..3, 38..=45=Cascade 0..7
// Spider:   30=Stock Deal-10, 31=Runs Label, 32..=41=Col 0..9
// Blackjack: 30=Dealer Label, 31=Pot Label, 32=Player Label, 33..=36=Deal/Hit/Stand/Double

pub const NID_QUICK_BASE: u32 = 50; // 50..=59 (10 below-felt quick buttons)

pub const NID_METRIC_1: u32 = 60;
pub const NID_METRIC_2: u32 = 61; // Role::Slider (Blackjack wager) or Role::Label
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

pub const NID_SMART_SCROLL: u32 = 87; // Role::ScrollArea parent for NID_SMART_BASE..
pub const NID_LOG_SCROLL: u32 = 88; // Role::ScrollArea parent for NID_LOG_BASE..

/// Complete declarative Semantic Control v3 command surface for CardTable 4-in-1.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "game",
        args: "<klondike|freecell|spider|blackjack>",
        summary: "Switch active card game",
    },
    CommandSpec {
        verb: "mode",
        args: "<draw1|draw3|safe|fast|1suit|2suit>",
        summary: "Change active game rule mode",
    },
    CommandSpec {
        verb: "new",
        args: "[seed=<N>]",
        summary: "Deal a fresh game or shoe",
    },
    CommandSpec {
        verb: "draw",
        args: "",
        summary: "Draw stock or deal Spider row",
    },
    CommandSpec {
        verb: "deal",
        args: "",
        summary: "Deal Blackjack hand or draw stock",
    },
    CommandSpec {
        verb: "move",
        args: "<src> <dst>",
        summary: "Move cards (w/c1..c10/f1..f4/fc1..fc4)",
    },
    CommandSpec {
        verb: "smart",
        args: "<0..9>",
        summary: "Execute smart legal move by index",
    },
    CommandSpec {
        verb: "auto",
        args: "",
        summary: "Run auto-foundation or best move",
    },
    CommandSpec {
        verb: "complete",
        args: "",
        summary: "Auto-complete Klondike or FreeCell",
    },
    CommandSpec {
        verb: "hint",
        args: "",
        summary: "Compute and highlight best legal move",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last move (up to 24 levels)",
    },
    CommandSpec {
        verb: "hit",
        args: "",
        summary: "Blackjack: draw another card",
    },
    CommandSpec {
        verb: "stand",
        args: "",
        summary: "Blackjack: hold hand and run dealer",
    },
    CommandSpec {
        verb: "double",
        args: "",
        summary: "Blackjack: double down 2x wager",
    },
    CommandSpec {
        verb: "bet",
        args: "<amt|+N|-N|inc|dec|min|max>",
        summary: "Blackjack: set or adjust wager",
    },
    CommandSpec {
        verb: "rebuy",
        args: "",
        summary: "Blackjack: reset bankroll to $1,000",
    },
    CommandSpec {
        verb: "quick",
        args: "<0..9>",
        summary: "Invoke below-felt quick strip slot",
    },
    CommandSpec {
        verb: "scroll",
        args: "<log|moves> <up|down|top|bottom>",
        summary: "Scroll move log or smart moves",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save active game snapshot (.json)",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load saved game snapshot (.json)",
    },
    CommandSpec {
        verb: "stats.save",
        args: "",
        summary: "Save career statistics to disk",
    },
    CommandSpec {
        verb: "stats.reset",
        args: "",
        summary: "Reset career stats and bankroll",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear active pile selection and hint",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active card table status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CardTable.
pub fn schema_json(doc: &CardTableDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("cardtable", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_felt_btn(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push_child(id, NID_TABLE_BANNER, Role::Button, st, rect, label, "");
}

pub fn build_semantic_tree(doc: &CardTableDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!("{} | {}", doc.banner_text(), doc.status);
    tree.app_control(APP_CTL_RECT, "CardTable Control", &ctl_summary);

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
        GameKind::Blackjack => ("Decrease Bet $25", false, "Increase Bet $25", false),
    };
    let mode_caps = if doc.active_game == GameKind::Blackjack {
        CAP_INVOKE | CAP_ADJUST
    } else {
        CAP_INVOKE | CAP_TOGGLE
    };
    let mut m0_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | mode_caps;
    if m0_sel {
        m0_st |= ST_SELECTED;
    }
    let mut m1_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | mode_caps;
    if m1_sel {
        m1_st |= ST_SELECTED;
    }
    tree.push(NID_MODE_BASE, Role::Button, m0_st, layout::mode_btn_rect(0), m0_lbl, "");
    tree.push(NID_MODE_BASE + 1, Role::Button, m1_st, layout::mode_btn_rect(1), m1_lbl, "");

    let auto_lbl = match doc.active_game {
        GameKind::Klondike | GameKind::FreeCell => "Auto-Foundation (A)",
        GameKind::Spider => "Auto Best Move (A)",
        GameKind::Blackjack => "Strategy Advice (A)",
    };
    tree.button(NID_AUTO, AUTO_BTN_RECT, auto_lbl, true, false);
    let mut hint_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if doc.hint.is_some() {
        hint_st |= ST_SELECTED;
    }
    tree.push(
        NID_HINT,
        Role::Button,
        hint_st,
        HINT_BTN_RECT,
        "Hint Best Legal Move (H)",
        "",
    );
    tree.button(NID_UNDO, UNDO_BTN_RECT, "Undo Last Move (U)", doc.can_undo(), false);
    tree.button(NID_NEW_DEAL, NEW_BTN_RECT, "New Deal (N)", true, false);

    // 2. Felt Header Canvas (Role::Canvas parent for felt piles) + 2 Aux Buttons
    let banner = doc.banner_text();
    let canvas_lbl = format!("Card Table Canvas ({})", doc.active_game.tab_label());
    tree.canvas(
        NID_TABLE_BANNER,
        TABLE_BANNER_RECT,
        &canvas_lbl,
        &banner,
        doc.focus == FocusField::None,
    );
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

    // 3. Active Emerald Felt Controls (children of NID_TABLE_BANNER, pairwise non-overlapping!)
    match doc.active_game {
        GameKind::Klondike => {
            let stock_lbl = if doc.klondike.stock.is_empty() {
                String::from("Stock: Recycle Waste")
            } else {
                format!("Stock: Draw ({} cards)", doc.klondike.stock.len())
            };
            push_felt_btn(&mut tree, NID_FELT_BASE, layout::kl_stock_rect(), &stock_lbl, true, false);

            let waste_lbl = match doc.klondike.waste.last() {
                Some(c) => format!("Waste: {} ({} cards)", c.code(), doc.klondike.waste.len()),
                None => String::from("Waste: Empty"),
            };
            push_felt_btn(
                &mut tree,
                NID_FELT_BASE + 1,
                layout::kl_waste_rect(),
                &waste_lbl,
                !doc.klondike.waste.is_empty(),
                doc.selected == Some(PileRef::Waste),
            );

            for f in 0..KL_FOUNDATIONS {
                let lbl = match doc.klondike.foundations[f].last() {
                    Some(c) => format!(
                        "Foundation {}: {} ({})",
                        f + 1,
                        c.code(),
                        doc.klondike.foundations[f].len()
                    ),
                    None => format!("Foundation {}: Empty (Ace)", f + 1),
                };
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + 2 + f as u32,
                    layout::kl_foundation_rect(f),
                    &lbl,
                    true,
                    doc.selected == Some(PileRef::Foundation(f)),
                );
            }
            for c in 0..KL_COLS {
                let lbl = match doc.klondike.tableau[c].last() {
                    Some(top) => format!(
                        "Col {}: {} ({} cards)",
                        c + 1,
                        top.code(),
                        doc.klondike.tableau[c].len()
                    ),
                    None => format!("Col {}: Empty (King)", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + 6 + c as u32,
                    layout::kl_col_rect(c),
                    &lbl,
                    true,
                    sel,
                );
            }
        }
        GameKind::FreeCell => {
            for cell in 0..FC_CELLS {
                let lbl = match doc.freecell.freecells[cell] {
                    Some(c) => format!("FreeCell {}: {}", cell + 1, c.code()),
                    None => format!("FreeCell {}: Empty", cell + 1),
                };
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + cell as u32,
                    layout::fc_cell_rect(cell),
                    &lbl,
                    true,
                    doc.selected == Some(PileRef::FreeCell(cell)),
                );
            }
            for f in 0..FC_FOUNDATIONS {
                let lbl = match doc.freecell.foundations[f].last() {
                    Some(c) => format!(
                        "Foundation {}: {} ({})",
                        f + 1,
                        c.code(),
                        doc.freecell.foundations[f].len()
                    ),
                    None => format!("Foundation {}: Empty", f + 1),
                };
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + 4 + f as u32,
                    layout::fc_foundation_rect(f),
                    &lbl,
                    true,
                    false,
                );
            }
            for c in 0..FC_CASCADES {
                let lbl = match doc.freecell.cascades[c].last() {
                    Some(top) => format!(
                        "Cascade {}: {} ({})",
                        c + 1,
                        top.code(),
                        doc.freecell.cascades[c].len()
                    ),
                    None => format!("Cascade {}: Empty", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + 8 + c as u32,
                    layout::fc_col_rect(c),
                    &lbl,
                    true,
                    sel,
                );
            }
        }
        GameKind::Spider => {
            let stk_lbl = format!(
                "Spider Stock: Deal 10 ({} deals left)",
                doc.spider.deals_remaining()
            );
            push_felt_btn(
                &mut tree,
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
            tree.push_child(
                NID_FELT_BASE + 1,
                NID_TABLE_BANNER,
                Role::Label,
                ST_VISIBLE,
                layout::sp_runs_rect(),
                "Completed Runs",
                &runs_val,
            );
            for c in 0..SP_COLS {
                let lbl = match doc.spider.columns[c].last() {
                    Some(top) => format!(
                        "Spider Col {}: {} ({})",
                        c + 1,
                        top.code(),
                        doc.spider.columns[c].len()
                    ),
                    None => format!("Spider Col {}: Empty", c + 1),
                };
                let sel = matches!(
                    doc.selected,
                    Some(PileRef::Column(sc)) | Some(PileRef::ColumnCard(sc, _)) if sc == c
                );
                push_felt_btn(
                    &mut tree,
                    NID_FELT_BASE + 2 + c as u32,
                    layout::sp_col_rect(c),
                    &lbl,
                    true,
                    sel,
                );
            }
        }
        GameKind::Blackjack => {
            tree.push_child(
                NID_FELT_BASE,
                NID_TABLE_BANNER,
                Role::Label,
                ST_VISIBLE,
                BJ_DEALER_RECT,
                "Dealer Hand",
                &doc.bj_dealer_summary(),
            );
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
            tree.push_child(
                NID_FELT_BASE + 1,
                NID_TABLE_BANNER,
                Role::Label,
                ST_VISIBLE,
                BJ_POT_RECT,
                "Blackjack Table",
                &pot_val,
            );
            tree.push_child(
                NID_FELT_BASE + 2,
                NID_TABLE_BANNER,
                Role::Label,
                ST_VISIBLE,
                BJ_PLAYER_RECT,
                "Player Hand",
                &doc.bj_player_summary(),
            );

            push_felt_btn(
                &mut tree,
                NID_FELT_BASE + 3,
                layout::bj_action_rect(0),
                &format!("Deal Hand (${})", doc.blackjack.bet),
                doc.blackjack.can_deal(),
                doc.blackjack.phase != BjPhase::PlayerTurn,
            );
            push_felt_btn(
                &mut tree,
                NID_FELT_BASE + 4,
                layout::bj_action_rect(1),
                "Hit (Draw Card)",
                doc.blackjack.can_hit(),
                false,
            );
            push_felt_btn(
                &mut tree,
                NID_FELT_BASE + 5,
                layout::bj_action_rect(2),
                "Stand (Hold Hand)",
                doc.blackjack.can_stand(),
                false,
            );
            push_felt_btn(
                &mut tree,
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

    // 5. Sidebar Card 1: Table HUD Metrics (Blackjack Wager = Role::Slider) & 3 Primary Actions
    let (m1_k, m1_v) = doc.metric_1();
    let (m2_k, m2_v) = doc.metric_2();
    tree.label_val(NID_METRIC_1, METRIC_1_RECT, m1_k, &m1_v);
    if doc.active_game == GameKind::Blackjack {
        tree.slider(
            NID_METRIC_2,
            METRIC_2_RECT,
            "Blackjack Wager",
            &m2_v,
            doc.blackjack.phase != BjPhase::PlayerTurn,
            false,
        );
    } else {
        tree.label_val(NID_METRIC_2, METRIC_2_RECT, m2_k, &m2_v);
    }

    let prim_labels: [&str; 3] = match doc.active_game {
        GameKind::Klondike => ["Draw Stock", "Auto-Foundation", "Auto-Complete"],
        GameKind::FreeCell => ["Park in FreeCell", "Auto-Foundation", "Auto-Complete"],
        GameKind::Spider => ["Deal 10 Cards", "Play Best Move", "New Spider Deal"],
        GameKind::Blackjack => [
            if doc.blackjack.phase == BjPhase::PlayerTurn {
                "Hit Card"
            } else {
                "Deal Hand"
            },
            "Stand Hand",
            "Double Down",
        ],
    };
    for (i, &lbl) in prim_labels.iter().enumerate() {
        tree.button(NID_PRIMARY_BASE + i as u32, layout::primary_act_rect(i), lbl, true, false);
    }

    // 6. Sidebar Card 2: Smart Legal Moves ScrollArea + visible children (parent_id = NID_SMART_SCROLL)
    let all_smart = doc.smart_moves();
    let vis_smart = doc.visible_smart_moves();
    let smart_summary = format!(
        "{} moves (offset {})",
        all_smart.len(),
        doc.smart_scroll.min(all_smart.len().saturating_sub(MAX_SMART_MOVES))
    );
    tree.scrollarea(NID_SMART_SCROLL, SMART_HDR_RECT, "Smart Legal Moves", &smart_summary);
    for (i, mv) in vis_smart.iter().enumerate().take(MAX_SMART_MOVES) {
        let lbl = format!("Move: {}", mv.label);
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
        if i == 0 {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_SMART_BASE + i as u32,
            NID_SMART_SCROLL,
            Role::Button,
            st,
            layout::smart_move_rect(i),
            &lbl,
            "",
        );
    }

    // 7. Sidebar Card 3: Move Log ScrollArea + visible log rows, Command Input & Save/Load
    let logs = doc.recent_logs();
    let max_log_scroll = doc.move_log.len().saturating_sub(VISIBLE_LOG_ROWS);
    let log_val = format!(
        "{} entries (offset {}/{})",
        doc.move_log.len(),
        doc.log_scroll.min(max_log_scroll),
        max_log_scroll
    );
    tree.scrollarea(NID_LOG_SCROLL, LOG_HDR_RECT, "Move Log", &log_val);
    for (i, entry) in logs.iter().enumerate().take(VISIBLE_LOG_ROWS) {
        let lbl = format!("Log #{}", entry.seq);
        tree.list_item_in(
            NID_LOG_BASE + i as u32,
            NID_LOG_SCROLL,
            layout::log_row_rect(i),
            &lbl,
            &entry.text,
            i == 0,
        );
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

fn adjust_blackjack_bet<F: FsBackend>(doc: &mut CardTableDoc, fs: &mut F, raw: &str) -> SemanticOutcome {
    let s = raw.trim().trim_start_matches('$');
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_bet = doc.blackjack.bankroll.clamp(25, 500);
    let Some(next) = parse_adjust_delta(s, doc.blackjack.bet, 25, 25, max_bet) else {
        doc.sem_log
            .log_error(now_ms(), NID_METRIC_2, "bet.adjust", "blackjack", raw);
        return SemanticOutcome::Unsupported;
    };
    doc.switch_game(GameKind::Blackjack);
    let ok = doc.execute_smart_action(SmartAction::BjSetBet(next), fs);
    if ok {
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "bet",
            "blackjack",
            &format!("${}", doc.blackjack.bet),
        );
        SemanticOutcome::Ok
    } else {
        doc.sem_log.log_error(
            now_ms(),
            NID_METRIC_2,
            "bet.adjust",
            "blackjack",
            &doc.status.clone(),
        );
        SemanticOutcome::Unsupported
    }
}

/// Execute a Semantic Control v3 command string against CardTable state.
pub fn execute_command<F: FsBackend>(
    doc: &mut CardTableDoc,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "cardtable", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let verbs: alloc::vec::Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "cardtable", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: cardtable v{} | {} cmds | {}B",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "schema",
            "cardtable",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let banner = doc.banner_text();
        doc.status = format!("{} | {}", banner, doc.stats_line_1());
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "cardtable", &banner);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "game") {
        let (tok, _) = parse_command_line(args);
        let Some(g) = GameKind::from_key(tok) else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "game", tok, "unknown game");
            return SemanticOutcome::Unsupported;
        };
        doc.switch_game(g);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "game", g.tab_label(), "switched");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mode") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "draw1") || verb_eq(tok, "1") && doc.active_game == GameKind::Klondike {
            doc.switch_game(GameKind::Klondike);
            doc.set_mode(0, fs);
        } else if verb_eq(tok, "draw3") || verb_eq(tok, "3") && doc.active_game == GameKind::Klondike {
            doc.switch_game(GameKind::Klondike);
            doc.set_mode(1, fs);
        } else if verb_eq(tok, "safe") {
            doc.switch_game(GameKind::FreeCell);
            doc.set_mode(0, fs);
        } else if verb_eq(tok, "fast") {
            doc.switch_game(GameKind::FreeCell);
            doc.set_mode(1, fs);
        } else if verb_eq(tok, "1suit") || verb_eq(tok, "1-suit") {
            doc.switch_game(GameKind::Spider);
            doc.set_mode(0, fs);
        } else if verb_eq(tok, "2suit") || verb_eq(tok, "2-suit") {
            doc.switch_game(GameKind::Spider);
            doc.set_mode(1, fs);
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "mode", tok, "unknown mode");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "mode", tok, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        if let Some(seed_s) = parse_kv_arg(args, "seed") {
            let Ok(seed) = seed_s.parse::<u64>() else {
                doc.sem_log
                    .log_error(now_ms(), NID_APP_CTL, "new", seed_s, "invalid seed");
                return SemanticOutcome::Unsupported;
            };
            doc.new_deal_with_seed(seed, fs);
        } else if !args.is_empty() {
            let (tok, _) = parse_command_line(args);
            if let Ok(seed) = tok.parse::<u64>() {
                doc.new_deal_with_seed(seed, fs);
            } else {
                doc.sem_log
                    .log_error(now_ms(), NID_APP_CTL, "new", tok, "invalid seed");
                return SemanticOutcome::Unsupported;
            }
        } else {
            doc.new_deal(fs);
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "new",
            doc.active_game.tab_label(),
            &doc.status.clone(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "move", "args", "missing src dst");
            return SemanticOutcome::Unsupported;
        }
        return match doc.exec_command(trimmed, fs) {
            Ok(()) => {
                doc.sem_log
                    .log_cmd(now_ms(), LogActor::Agent, 0, "move", trimmed, &doc.status.clone());
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Move error: {e}");
                doc.sem_log.log_error(now_ms(), NID_APP_CTL, "move", trimmed, &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "smart") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "smart", tok, "invalid index");
            return SemanticOutcome::Unsupported;
        };
        if doc.invoke_smart_move(idx, fs) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "smart", tok, &doc.status.clone());
            return SemanticOutcome::Ok;
        }
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "smart", tok, "index out of range");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "bet") {
        return adjust_blackjack_bet(doc, fs, args);
    }

    if verb_eq(verb, "quick") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "quick", tok, "invalid slot");
            return SemanticOutcome::Unsupported;
        };
        if idx >= QUICK_STRIP_COUNT {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "quick", tok, "slot out of range");
            return SemanticOutcome::Unsupported;
        }
        doc.handle_quick_strip(idx, fs);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "quick", tok, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        let ok = if verb_eq(target, "log") {
            doc.scroll_log(dir)
        } else if verb_eq(target, "moves") || verb_eq(target, "smart") {
            doc.scroll_smart(dir)
        } else {
            doc.scroll_log(args)
        };
        if ok {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "scroll", target, dir);
            return SemanticOutcome::Ok;
        }
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "scroll", args, "invalid scroll direction");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "stats.save") {
        doc.save_stats(fs);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "stats.save", "stats", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stats.reset") {
        doc.reset_stats(fs);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "stats.reset", "stats", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        doc.selected = None;
        doc.hint = None;
        doc.focus = FocusField::None;
        doc.status = String::from("Selection cleared");
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "clear", "cardtable", "ok");
        return SemanticOutcome::Ok;
    }

    // Fallback to CardTableDoc's concise text commands (draw, deal, auto, complete/win, hint,
    // undo, hit, stand, double/dbl, rebuy, save, load, klondike/freecell/spider/blackjack, <src> <dst>)
    match doc.exec_command(raw, fs) {
        Ok(()) => {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, verb, doc.active_game.tab_label(), &doc.status.clone());
            SemanticOutcome::Ok
        }
        Err(e) => {
            doc.status = format!("Command error: {e}");
            doc.sem_log.log_error(now_ms(), NID_APP_CTL, verb, raw, &e);
            SemanticOutcome::Unsupported
        }
    }
}

/// Handle an OS-Native Semantic Control v3 `OP_SEMANTIC_ACT` request, supporting ALL 8
/// `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`, `Scroll`,
/// `Adjust`, `Command`) + `SetValue` fallback on `NID_APP_CTL`.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CardTableDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => {
                if doc.scroll_log(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(delta) => {
                if doc.active_game == GameKind::Blackjack {
                    adjust_blackjack_bet(doc, fs, delta)
                } else if doc.scroll_log(delta) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TABLE_BANNER => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(dir) => {
                if doc.scroll_log(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TAB_BASE..NID_TAB_BASE + 4).contains(&id) => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                doc.switch_game(GameKind::from_index((id - NID_TAB_BASE) as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MODE_BASE..NID_MODE_BASE + 2).contains(&id) => {
            let slot = (id - NID_MODE_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_mode(slot, fs);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    match doc.active_game {
                        GameKind::Klondike => {
                            let next = if doc.klondike.draw_mode == KlondikeDraw::One { 1 } else { 0 };
                            doc.set_mode(next, fs);
                        }
                        GameKind::FreeCell => {
                            let next = if doc.freecell.safe_auto { 1 } else { 0 };
                            doc.set_mode(next, fs);
                        }
                        GameKind::Spider => {
                            let next = if doc.spider.mode == SpiderMode::OneSuit { 1 } else { 0 };
                            doc.set_mode(next, fs);
                        }
                        GameKind::Blackjack => doc.set_mode(slot, fs),
                    }
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(delta) if doc.active_game == GameKind::Blackjack => {
                    adjust_blackjack_bet(doc, fs, delta)
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_AUTO => match action {
            SemanticAction::Invoke => {
                doc.auto_foundation(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HINT => match action {
            SemanticAction::Invoke => {
                doc.compute_hint();
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                if doc.hint.is_some() {
                    doc.hint = None;
                    doc.status = String::from("Hint cleared");
                } else {
                    doc.compute_hint();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW_DEAL => match action {
            SemanticAction::Invoke => {
                doc.new_deal(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TABLE_AUX1 => match action {
            SemanticAction::Invoke => {
                doc.handle_table_aux(0, fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TABLE_AUX2 => match action {
            SemanticAction::Invoke => {
                doc.handle_table_aux(1, fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        // Active Felt Interactive Nodes
        id if (NID_FELT_BASE..NID_FELT_BASE + 16).contains(&id) => {
            if !matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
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
            match action {
                SemanticAction::Invoke => {
                    doc.handle_quick_strip((id - NID_QUICK_BASE) as usize, fs);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_METRIC_2 if doc.active_game == GameKind::Blackjack => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                adjust_blackjack_bet(doc, fs, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRIMARY_BASE..NID_PRIMARY_BASE + 3).contains(&id) => match action {
            SemanticAction::Invoke => {
                doc.handle_primary_act((id - NID_PRIMARY_BASE) as usize, fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SMART_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_smart(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SMART_BASE..NID_SMART_BASE + MAX_SMART_MOVES as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_SMART_BASE) as usize;
                    if doc.invoke_smart_move(idx, fs) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_LOG_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_log(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LOG_BASE..NID_LOG_BASE + VISIBLE_LOG_ROWS as u32).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_LOG_BASE) as usize;
                let logs = doc.recent_logs();
                if let Some(entry) = logs.get(idx) {
                    doc.status = format!("Log #{}: {}", entry.seq, entry.text);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::CommandInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) | SemanticAction::Command(val) => {
                doc.command_input = String::from(val);
                doc.focus = FocusField::CommandInput;
                let _ = execute_command(doc, fs, val);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                let cmd = doc.command_input.clone();
                let _ = execute_command(doc, fs, &cmd);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_RUN => match action {
            SemanticAction::Invoke => {
                let cmd = doc.command_input.clone();
                if execute_command(doc, fs, &cmd) == SemanticOutcome::Ok {
                    doc.command_input.clear();
                }
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_GAME => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_game(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_GAME => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_game(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_STATS => match action {
            SemanticAction::Invoke => {
                doc.save_stats(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_STATS => match action {
            SemanticAction::Invoke => {
                doc.reset_stats(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_METRIC_1 | NID_METRIC_2 | NID_STATS_1 | NID_STATS_2 | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
