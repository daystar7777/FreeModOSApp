//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router for CardDeck FSRS.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`target_os = "none"`),
//! guaranteeing that every visible control, deck, flashcard, FSRS metric, and status
//! readout is exposed with exact window-local rects and supports direct zero-coordinate
//! semantic actions (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`).
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{Role, SemanticAction, SemanticOutcome, SemanticTree, ST_VISIBLE};

use crate::engine::{format_count, format_days, format_tenths, AppState, CardState, FocusField, Rating};
use crate::layout::*;

// --- Stable Semantic Node IDs ---
// 10..19: Navigation tabs
pub const NODE_TAB_STUDY: u32 = 10;
pub const NODE_TAB_BROWSE: u32 = 11;
pub const NODE_TAB_STATS: u32 = 12;
pub const NODE_TAB_CSV: u32 = 13;

// 20..29: Global topbar & sidebar actions
pub const NODE_BTN_UNDO: u32 = 20;
pub const NODE_BTN_QUICK_ADD: u32 = 21;
pub const NODE_BTN_NEW_DECK_TOGGLE: u32 = 22;
pub const NODE_BTN_NEW_DECK_CONFIRM: u32 = 23;

// 30..40: Study view buttons
pub const NODE_BTN_HIDE_ANSWER: u32 = 30;
pub const NODE_BTN_SHOW_ANSWER: u32 = 31;
pub const NODE_BTN_HINT: u32 = 32;
pub const NODE_BTN_SKIP: u32 = 33;
pub const NODE_BTN_RATE_AGAIN: u32 = 34;
pub const NODE_BTN_RATE_HARD: u32 = 35;
pub const NODE_BTN_RATE_GOOD: u32 = 36;
pub const NODE_BTN_RATE_EASY: u32 = 37;
pub const NODE_BTN_ADVANCE_DAY: u32 = 38;
pub const NODE_BTN_CRAM_DECK: u32 = 39;
pub const NODE_BTN_RESET_DECK: u32 = 40;

// 41..46: Browse view buttons
pub const NODE_BTN_BROWSE_ADD: u32 = 41;
pub const NODE_BTN_BROWSE_EDIT: u32 = 42;
pub const NODE_BTN_BROWSE_RESET: u32 = 43;
pub const NODE_BTN_BROWSE_DELETE: u32 = 44;
pub const NODE_BTN_EDITOR_SAVE: u32 = 45;
pub const NODE_BTN_EDITOR_CANCEL: u32 = 46;

// 47..50: Stats view buttons
pub const NODE_BTN_RETENTION_85: u32 = 47;
pub const NODE_BTN_RETENTION_90: u32 = 48;
pub const NODE_BTN_RETENTION_95: u32 = 49;
pub const NODE_BTN_STATS_ADVANCE_DAY: u32 = 50;

// 51..56: CSV view buttons
pub const NODE_BTN_CSV_EXPORT: u32 = 51;
pub const NODE_BTN_CSV_IMPORT: u32 = 52;
pub const NODE_BTN_CSV_DEMO: u32 = 53;
pub const NODE_BTN_CSV_SAVE: u32 = 54;
pub const NODE_BTN_CSV_COPY: u32 = 55;
pub const NODE_BTN_CSV_PASTE: u32 = 56;

// 60..69: Textbox inputs
pub const NODE_INPUT_NEW_DECK: u32 = 60;
pub const NODE_INPUT_BROWSE_SEARCH: u32 = 61;
pub const NODE_INPUT_EDITOR_FRONT: u32 = 62;
pub const NODE_INPUT_EDITOR_BACK: u32 = 63;
pub const NODE_INPUT_EDITOR_HINT: u32 = 64;
pub const NODE_INPUT_CSV_PATH: u32 = 65;

// 80..89: Sidebar deck list & visible deck rows (81..=85)
pub const NODE_DECK_LIST: u32 = 80;
pub const NODE_DECK_ITEM_BASE: u32 = 81;
pub const NODE_DECK_ITEM_MAX: u32 = 85;

// 99..110: Browse card list & visible card rows (100..=106)
pub const NODE_BROWSE_LIST: u32 = 99;
pub const NODE_BROWSE_ROW_BASE: u32 = 100;
pub const NODE_BROWSE_ROW_MAX: u32 = 106;

// 120..139: Readable outputs, FSRS metrics, card content, and status bar
pub const NODE_OUT_DAY_DUE: u32 = 120;
pub const NODE_OUT_DECK_METRICS: u32 = 121;
pub const NODE_OUT_STATUS: u32 = 122;
pub const NODE_OUT_STUDY_HEADER: u32 = 123;
pub const NODE_OUT_CARD_META: u32 = 124;
pub const NODE_OUT_QUESTION: u32 = 125;
pub const NODE_OUT_ANSWER: u32 = 126;
pub const NODE_OUT_HINT: u32 = 127;
pub const NODE_OUT_DECK_COMPLETE: u32 = 128;
pub const NODE_OUT_INSPECTOR_Q: u32 = 129;
pub const NODE_OUT_INSPECTOR_A: u32 = 130;
pub const NODE_OUT_INSPECTOR_META: u32 = 131;
pub const NODE_OUT_KPI_TODAY: u32 = 132;
pub const NODE_OUT_KPI_RETENTION: u32 = 133;
pub const NODE_OUT_KPI_MATURE: u32 = 134;
pub const NODE_OUT_KPI_DAY: u32 = 135;
pub const NODE_OUT_FORECAST: u32 = 136;
pub const NODE_OUT_MATURITY: u32 = 137;
pub const NODE_OUT_CURVE: u32 = 138;
pub const NODE_OUT_CSV_PREVIEW: u32 = 139;

/// Optional host/OS side-effect requested after a pure state semantic action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    PersistIfDirty,
    PersistExplicit,
    CsvExportFile,
    CsvImportFile,
    CsvCopyClip,
    CsvPasteClip,
}

fn tab_node_id(tab: Tab) -> u32 {
    match tab {
        Tab::Study => NODE_TAB_STUDY,
        Tab::Browse => NODE_TAB_BROWSE,
        Tab::Stats => NODE_TAB_STATS,
        Tab::Csv => NODE_TAB_CSV,
    }
}

/// Build the complete, deterministic OS-native Semantic UI tree for the current state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top bar navigation tabs
    for tab in Tab::ALL {
        tree.tab(
            tab_node_id(tab),
            tab_rect(tab),
            tab.label(),
            state.tab == tab,
            false,
        );
    }

    // 2. Top bar readouts & global buttons
    let total_due = state.total_due_all_decks();
    let total_cards = state.total_cards_all_decks();
    tree.label_val(
        NODE_OUT_DAY_DUE,
        day_pill_rect(),
        "Study Progress",
        &format!(
            "Day {} | {} due | {} total | R={}%",
            state.current_day, total_due, total_cards, state.desired_retention_pct
        ),
    );

    tree.button(
        NODE_BTN_UNDO,
        undo_btn_rect(),
        "Undo Review",
        !state.undo_stack.is_empty(),
        false,
    );
    tree.button(
        NODE_BTN_QUICK_ADD,
        quick_add_btn_rect(),
        "Add Card",
        true,
        false,
    );

    // 3. Left sidebar: New Deck + visible deck rows + FSRS telemetry
    tree.button(
        NODE_BTN_NEW_DECK_TOGGLE,
        new_deck_btn_rect(),
        if state.adding_deck { "Close New Deck" } else { "New Deck" },
        true,
        state.adding_deck,
    );
    if state.adding_deck {
        tree.textbox(
            NODE_INPUT_NEW_DECK,
            new_deck_input_rect(),
            "New Deck Name",
            &state.new_deck_buf,
            state.focus == FocusField::NewDeckName,
        );
        tree.button(
            NODE_BTN_NEW_DECK_CONFIRM,
            new_deck_confirm_rect(),
            "Confirm Add Deck",
            true,
            false,
        );
    }

    let area = deck_list_area(state.adding_deck);
    let active_deck_name = state
        .active_deck()
        .map(|d| d.name.as_str())
        .unwrap_or("None");
    tree.list(
        NODE_DECK_LIST,
        area,
        "Decks",
        &format!(
            "{} | active: {}",
            format_count(state.decks.len(), "deck", "decks"),
            active_deck_name
        ),
    );

    let max_vis = if state.adding_deck { 4 } else { 5 };
    let mut seen_deck_labels: Vec<String> = Vec::with_capacity(max_vis);
    for vis in 0..max_vis {
        let idx = state.deck_scroll + vis;
        let Some(deck) = state.decks.get(idx) else {
            break;
        };
        let r = deck_row_rect(vis, state.adding_deck);
        if r.bottom > area.bottom + 2 {
            break;
        }
        let counts = deck.counts(state.current_day);
        let base_lbl = format!("Deck: {}", deck.name);
        let lbl = if seen_deck_labels.iter().any(|s| s == &base_lbl) {
            format!("Deck #{}: {}", idx + 1, deck.name)
        } else {
            base_lbl
        };
        seen_deck_labels.push(lbl.clone());
        let val = format!(
            "{} due ({} new, {} lrn, {} rev) / {} total",
            counts.due_total, counts.new_due, counts.learn_due, counts.review_due, counts.total
        );
        tree.list_item(
            NODE_DECK_ITEM_BASE + vis as u32,
            r,
            &lbl,
            &val,
            idx == state.selected_deck,
        );
    }

    if let Some(deck) = state.active_deck() {
        let counts = deck.counts(state.current_day);
        let r_txt = if counts.avg_retention_pct > 0 {
            format!("{}%", counts.avg_retention_pct)
        } else {
            format!("{}%*", state.desired_retention_pct)
        };
        let metrics_val = format!(
            "S={}.{}d | D={}.{} | R={} | Today={}",
            counts.avg_stability_x10 / 10,
            counts.avg_stability_x10 % 10,
            counts.avg_difficulty_x10 / 10,
            counts.avg_difficulty_x10 % 10,
            r_txt,
            state.reviewed_today
        );
        tree.panel(
            NODE_OUT_DECK_METRICS,
            deck_summary_rect(),
            "Deck FSRS Metrics",
            &metrics_val,
        );
    }

    // 4. Main content view nodes
    match state.tab {
        Tab::Study => build_study_nodes(&mut tree, state),
        Tab::Browse => build_browse_nodes(&mut tree, state),
        Tab::Stats => build_stats_nodes(&mut tree, state),
        Tab::Csv => build_csv_nodes(&mut tree, state),
    }

    // 5. Status bar readout
    tree.label_val(
        NODE_OUT_STATUS,
        status_bar_rect(),
        "Status",
        &state.status_msg,
    );

    tree
}

fn build_study_nodes(tree: &mut SemanticTree, state: &AppState) {
    let Some(deck) = state.active_deck() else {
        return;
    };
    let counts = deck.counts(state.current_day);
    let queue_val = format!(
        "New {} | Learn {} | Review {} | {} total",
        counts.new_due, counts.learn_due, counts.review_due, counts.total
    );
    tree.push(
        NODE_OUT_STUDY_HEADER,
        Role::Heading,
        ST_VISIBLE,
        study_header_rect(),
        &deck.name,
        &queue_val,
    );

    if let Some(card) = state.current_study_card() {
        let fsrs_info = if card.state == CardState::New {
            format!("Target R={}%", state.desired_retention_pct)
        } else {
            let r_pct = card.current_retrievability_pct(state.current_day).unwrap_or(90);
            format!(
                "S={}d D={} R={}%",
                format_tenths(card.stability),
                format_tenths(card.difficulty),
                r_pct
            )
        };
        tree.label_val(
            NODE_OUT_CARD_META,
            study_card_meta_rect(),
            "Active Card",
            &format!(
                "{} #{} | {} reps {} lapses | {}",
                card.state.label(),
                card.id,
                card.reps,
                card.lapses,
                fsrs_info
            ),
        );

        if !state.showing_answer {
            tree.label_val(
                NODE_OUT_QUESTION,
                study_question_unflipped_rect(),
                "Card Question",
                &card.front,
            );
            if state.showing_hint && !card.hint.is_empty() {
                tree.label_val(
                    NODE_OUT_HINT,
                    study_hint_unflipped_rect(),
                    "Card Hint",
                    &card.hint,
                );
            }
            tree.button(
                NODE_BTN_HINT,
                study_hint_btn_rect(),
                if state.showing_hint { "Hide Hint" } else { "Show Hint" },
                !card.hint.is_empty(),
                state.showing_hint,
            );
            tree.button(
                NODE_BTN_SHOW_ANSWER,
                study_show_answer_rect(),
                "Show Answer",
                true,
                false,
            );
            tree.button(
                NODE_BTN_SKIP,
                study_skip_btn_rect(),
                "Skip Card",
                true,
                false,
            );
        } else {
            tree.button(
                NODE_BTN_HIDE_ANSWER,
                study_question_flipped_rect(),
                "Hide Answer",
                true,
                false,
            );
            tree.label_val(
                NODE_OUT_QUESTION,
                study_question_flipped_rect(),
                "Card Question",
                &card.front,
            );
            tree.label_val(
                NODE_OUT_ANSWER,
                study_answer_flipped_rect(),
                "Card Answer",
                &card.back,
            );
            if !card.hint.is_empty() {
                tree.label_val(
                    NODE_OUT_HINT,
                    study_hint_flipped_rect(),
                    "Card Hint",
                    &card.hint,
                );
            }
            if let Some(previews) = state.current_previews() {
                let ids = [
                    NODE_BTN_RATE_AGAIN,
                    NODE_BTN_RATE_HARD,
                    NODE_BTN_RATE_GOOD,
                    NODE_BTN_RATE_EASY,
                ];
                for (i, prev) in previews.iter().enumerate() {
                    let lbl = format!(
                        "Rate {} ({})",
                        prev.rating.label(),
                        prev.format_interval()
                    );
                    tree.button(
                        ids[i],
                        study_rate_btn_rect((i + 1) as u8),
                        &lbl,
                        true,
                        false,
                    );
                }
            }
        }
    } else {
        tree.panel(
            NODE_OUT_DECK_COMPLETE,
            study_card_rect(),
            "Deck Complete",
            &format!(
                "Reviewed {} today | {}% retention | Study Day {}",
                format_count(state.reviewed_today as usize, "card", "cards"),
                state.overall_retention_rate_pct(),
                state.current_day
            ),
        );
        tree.button(
            NODE_BTN_ADVANCE_DAY,
            study_done_advance_rect(),
            "Advance +1 Day",
            true,
            false,
        );
        tree.button(
            NODE_BTN_CRAM_DECK,
            study_done_cram_rect(),
            "Cram / Review Ahead",
            true,
            false,
        );
        tree.button(
            NODE_BTN_RESET_DECK,
            study_done_reset_rect(),
            "Reset Deck",
            true,
            false,
        );
    }
}

fn build_browse_nodes(tree: &mut SemanticTree, state: &AppState) {
    let filtered = state.filtered_card_indices();
    let has_selection = filtered.get(state.browse_selected).is_some();

    tree.textbox(
        NODE_INPUT_BROWSE_SEARCH,
        browse_search_rect(),
        "Search Cards",
        &state.search_query,
        state.focus == FocusField::BrowseSearch,
    );
    tree.button(
        NODE_BTN_BROWSE_ADD,
        browse_add_btn_rect(),
        "Add New Card",
        true,
        false,
    );
    tree.button(
        NODE_BTN_BROWSE_EDIT,
        browse_edit_btn_rect(),
        "Edit Selected Card",
        has_selection,
        state.editor.active && state.editor.editing_card_id.is_some(),
    );
    tree.button(
        NODE_BTN_BROWSE_RESET,
        browse_reset_btn_rect(),
        "Reset Selected Card",
        has_selection,
        false,
    );
    tree.button(
        NODE_BTN_BROWSE_DELETE,
        browse_delete_btn_rect(),
        "Delete Selected Card",
        has_selection,
        false,
    );

    let total_deck = state.active_deck().map(|d| d.cards.len()).unwrap_or(0);
    let list_val = if state.search_query.trim().is_empty() {
        format!("{} in deck", format_count(filtered.len(), "card", "cards"))
    } else {
        format!(
            "{} of {} matching \"{}\"",
            filtered.len(),
            total_deck,
            state.search_query.trim()
        )
    };
    tree.list(NODE_BROWSE_LIST, browse_list_rect(), "Deck Cards", &list_val);

    if let Some(deck) = state.active_deck() {
        for vis in 0..BROWSE_VISIBLE_ROWS {
            let row_pos = state.browse_scroll + vis;
            let Some(&card_idx) = filtered.get(row_pos) else {
                break;
            };
            let Some(card) = deck.cards.get(card_idx) else {
                break;
            };
            let s_txt = if card.stability > 0.05 {
                format!("{}d", format_tenths(card.stability))
            } else {
                String::from("--")
            };
            let due_txt = if card.is_due(state.current_day) {
                String::from("Now")
            } else {
                format!(
                    "+{}",
                    format_days(card.due_day.saturating_sub(state.current_day))
                )
            };
            let lbl = format!("#{}: {}", card.id, card.front);
            let val = format!(
                "{} | S={} | D={} | Due={}",
                card.state.short_label(),
                s_txt,
                format_tenths(card.difficulty),
                due_txt
            );
            tree.list_item(
                NODE_BROWSE_ROW_BASE + vis as u32,
                browse_row_rect(vis),
                &lbl,
                &val,
                row_pos == state.browse_selected,
            );
        }
    }

    if state.editor.active {
        tree.textbox(
            NODE_INPUT_EDITOR_FRONT,
            editor_front_rect(),
            "Card Front",
            &state.editor.front,
            state.focus == FocusField::EditorFront,
        );
        tree.textbox(
            NODE_INPUT_EDITOR_BACK,
            editor_back_rect(),
            "Card Back",
            &state.editor.back,
            state.focus == FocusField::EditorBack,
        );
        tree.textbox(
            NODE_INPUT_EDITOR_HINT,
            editor_hint_rect(),
            "Card Hint",
            &state.editor.hint,
            state.focus == FocusField::EditorHint,
        );
        tree.button(
            NODE_BTN_EDITOR_SAVE,
            editor_save_rect(),
            "Save Card",
            true,
            false,
        );
        tree.button(
            NODE_BTN_EDITOR_CANCEL,
            editor_cancel_rect(),
            "Cancel Edit",
            true,
            false,
        );
    } else if let Some(card) = filtered
        .get(state.browse_selected)
        .and_then(|&idx| state.active_deck().and_then(|d| d.cards.get(idx)))
    {
        let meta = format!(
            "#{} {} | Reps:{} Lapses:{} | S:{}d D:{} | Due Day {}",
            card.id,
            card.state.short_label(),
            card.reps,
            card.lapses,
            format_tenths(card.stability),
            format_tenths(card.difficulty),
            card.due_day
        );
        tree.label_val(
            NODE_OUT_INSPECTOR_META,
            browse_inspector_meta_rect(),
            "Selected Card FSRS",
            &meta,
        );
        tree.label_val(
            NODE_OUT_INSPECTOR_Q,
            browse_inspector_q_rect(),
            "Selected Card Question",
            &card.front,
        );
        tree.label_val(
            NODE_OUT_INSPECTOR_A,
            browse_inspector_a_rect(),
            "Selected Card Answer",
            &card.back,
        );
        if !card.hint.is_empty() {
            tree.label_val(
                NODE_OUT_HINT,
                browse_inspector_hint_rect(),
                "Selected Card Hint",
                &card.hint,
            );
        }
    } else {
        tree.label_val(
            NODE_OUT_INSPECTOR_META,
            browse_detail_rect(),
            "Selected Card",
            "No matching cards in this deck",
        );
    }
}

fn build_stats_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.label_val(
        NODE_OUT_KPI_TODAY,
        stats_kpi_rect(0),
        "Reviewed Today",
        &format!("{} ({}d streak)", state.reviewed_today, state.streak_days),
    );
    tree.label_val(
        NODE_OUT_KPI_RETENTION,
        stats_kpi_rect(1),
        "Retention Rate",
        &format!(
            "{}% (target {}%)",
            state.overall_retention_rate_pct(),
            state.desired_retention_pct
        ),
    );
    tree.label_val(
        NODE_OUT_KPI_MATURE,
        stats_kpi_rect(2),
        "Mature Cards",
        &format!(
            "{}/{} (S >= 21d)",
            state.total_mature_all_decks(),
            state.total_cards_all_decks()
        ),
    );
    tree.label_val(
        NODE_OUT_KPI_DAY,
        stats_kpi_rect(3),
        "Study Day",
        &format!("Day {} ({} due now)", state.current_day, state.total_due_all_decks()),
    );

    let ret_btns = [
        (85u8, NODE_BTN_RETENTION_85, "Target Retention 85%"),
        (90u8, NODE_BTN_RETENTION_90, "Target Retention 90%"),
        (95u8, NODE_BTN_RETENTION_95, "Target Retention 95%"),
    ];
    for (pct, nid, lbl) in ret_btns {
        tree.button(
            nid,
            stats_retention_btn_rect(pct),
            lbl,
            true,
            state.desired_retention_pct == pct,
        );
    }
    tree.button(
        NODE_BTN_STATS_ADVANCE_DAY,
        stats_advance_day_rect(),
        "Advance +1 Day",
        true,
        false,
    );

    tree.panel(
        NODE_OUT_CURVE,
        stats_curve_card_rect(),
        "FSRS Forgetting Curve",
        &format!(
            "Target R={}% | S=3d, 10d, 30d over 0..30 days",
            state.desired_retention_pct
        ),
    );

    let bins = state.forecast_7_days();
    tree.panel(
        NODE_OUT_FORECAST,
        stats_forecast_card_rect(),
        "7-Day Due Forecast",
        &format!(
            "Now:{} +1:{} +2:{} +3:{} +4:{} +5:{} +6:{}",
            bins[0], bins[1], bins[2], bins[3], bins[4], bins[5], bins[6]
        ),
    );

    let (n_cnt, l_cnt, y_cnt, m_cnt) = state.maturity_breakdown();
    tree.panel(
        NODE_OUT_MATURITY,
        stats_maturity_card_rect(),
        "Maturity and Ratings",
        &format!(
            "New:{} Lrn:{} Yng:{} Mat:{} | A:{} H:{} G:{} E:{}",
            n_cnt,
            l_cnt,
            y_cnt,
            m_cnt,
            state.ratings_count[0],
            state.ratings_count[1],
            state.ratings_count[2],
            state.ratings_count[3]
        ),
    );
}

fn build_csv_nodes(tree: &mut SemanticTree, state: &AppState) {
    tree.textbox(
        NODE_INPUT_CSV_PATH,
        csv_path_rect(),
        "CSV File Path",
        &state.csv_path,
        state.focus == FocusField::CsvPath,
    );
    tree.button(
        NODE_BTN_CSV_EXPORT,
        csv_export_btn_rect(),
        "Export Deck CSV",
        true,
        false,
    );
    tree.button(
        NODE_BTN_CSV_IMPORT,
        csv_import_btn_rect(),
        "Import CSV File",
        true,
        false,
    );
    tree.button(
        NODE_BTN_CSV_DEMO,
        csv_demo_btn_rect(),
        "Load Demo CSV",
        true,
        false,
    );
    tree.button(
        NODE_BTN_CSV_SAVE,
        csv_save_btn_rect(),
        "Save Progress",
        true,
        false,
    );
    tree.button(
        NODE_BTN_CSV_COPY,
        csv_copy_btn_rect(),
        "Copy Deck CSV",
        true,
        false,
    );
    tree.button(
        NODE_BTN_CSV_PASTE,
        csv_paste_btn_rect(),
        "Paste CSV to Deck",
        true,
        false,
    );

    let deck_name = state
        .active_deck()
        .map(|d| d.name.as_str())
        .unwrap_or("Deck");
    let count = state.active_deck().map(|d| d.cards.len()).unwrap_or(0);
    tree.panel(
        NODE_OUT_CSV_PREVIEW,
        csv_preview_rect(),
        "CSV Preview",
        &format!(
            "{}: {} ready (RFC-4180 2/3/9 columns)",
            deck_name,
            format_count(count, "card", "cards")
        ),
    );
}

/// Pure host-testable semantic action handler returning both outcome and optional OS I/O effect.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // 1. Navigation tabs (always visible)
    match node_id {
        NODE_TAB_STUDY | NODE_TAB_BROWSE | NODE_TAB_STATS | NODE_TAB_CSV => {
            let tab = match node_id {
                NODE_TAB_STUDY => Tab::Study,
                NODE_TAB_BROWSE => Tab::Browse,
                NODE_TAB_STATS => Tab::Stats,
                _ => Tab::Csv,
            };
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.set_tab(tab);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_BTN_UNDO => {
            return match action {
                SemanticAction::Invoke => {
                    if state.undo_stack.is_empty() {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    } else {
                        state.undo_last_review();
                        (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_BTN_QUICK_ADD => {
            return match action {
                SemanticAction::Invoke => {
                    state.start_add_card();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_BTN_NEW_DECK_TOGGLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_adding_deck();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_INPUT_NEW_DECK => {
            if !state.adding_deck {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            return match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusField::NewDeckName;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::SetValue(text) => {
                    state.set_field_value(FocusField::NewDeckName, text);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_BTN_NEW_DECK_CONFIRM => {
            if !state.adding_deck {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            return match action {
                SemanticAction::Invoke => {
                    let created = state.create_new_deck();
                    let eff = if created {
                        SemanticEffect::PersistIfDirty
                    } else {
                        SemanticEffect::None
                    };
                    (SemanticOutcome::Ok, eff)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // 2. Sidebar deck items (always visible within scrolled slice)
    if (NODE_DECK_ITEM_BASE..=NODE_DECK_ITEM_MAX).contains(&node_id) {
        let vis = (node_id - NODE_DECK_ITEM_BASE) as usize;
        let max_vis = if state.adding_deck { 4 } else { 5 };
        let deck_idx = state.deck_scroll + vis;
        if vis >= max_vis || deck_idx >= state.decks.len() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.focus = FocusField::None;
                state.select_deck(deck_idx);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 3. View-specific interactive controls
    match state.tab {
        Tab::Study => {
            let has_card = state.current_study_card_index().is_some();
            if has_card && !state.showing_answer {
                match node_id {
                    NODE_BTN_SHOW_ANSWER => {
                        return match action {
                            SemanticAction::Invoke | SemanticAction::Toggle => {
                                state.focus = FocusField::None;
                                state.flip_card();
                                (SemanticOutcome::Ok, SemanticEffect::None)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    NODE_BTN_HINT => {
                        let has_hint = state
                            .current_study_card()
                            .is_some_and(|c| !c.hint.is_empty());
                        return match action {
                            SemanticAction::Invoke | SemanticAction::Toggle => {
                                if !has_hint {
                                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                                } else {
                                    state.toggle_hint();
                                    (SemanticOutcome::Ok, SemanticEffect::None)
                                }
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    NODE_BTN_SKIP => {
                        return match action {
                            SemanticAction::Invoke => {
                                state.skip_current_card();
                                (SemanticOutcome::Ok, SemanticEffect::None)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    _ => {}
                }
            } else if has_card && state.showing_answer {
                match node_id {
                    NODE_BTN_HIDE_ANSWER => {
                        return match action {
                            SemanticAction::Invoke | SemanticAction::Toggle => {
                                state.focus = FocusField::None;
                                state.flip_card();
                                (SemanticOutcome::Ok, SemanticEffect::None)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    NODE_BTN_RATE_AGAIN
                    | NODE_BTN_RATE_HARD
                    | NODE_BTN_RATE_GOOD
                    | NODE_BTN_RATE_EASY => {
                        let rating = match node_id {
                            NODE_BTN_RATE_AGAIN => Rating::Again,
                            NODE_BTN_RATE_HARD => Rating::Hard,
                            NODE_BTN_RATE_GOOD => Rating::Good,
                            _ => Rating::Easy,
                        };
                        return match action {
                            SemanticAction::Invoke => {
                                state.rate_current(rating);
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    _ => {}
                }
            } else {
                match node_id {
                    NODE_BTN_ADVANCE_DAY => {
                        return match action {
                            SemanticAction::Invoke => {
                                state.advance_day();
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    NODE_BTN_CRAM_DECK => {
                        return match action {
                            SemanticAction::Invoke => {
                                state.cram_active_deck();
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    NODE_BTN_RESET_DECK => {
                        return match action {
                            SemanticAction::Invoke => {
                                state.reset_active_deck();
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                        };
                    }
                    _ => {}
                }
            }
        }
        Tab::Browse => {
            if (NODE_BROWSE_ROW_BASE..=NODE_BROWSE_ROW_MAX).contains(&node_id) {
                let vis = (node_id - NODE_BROWSE_ROW_BASE) as usize;
                let row_pos = state.browse_scroll + vis;
                let filtered = state.filtered_card_indices();
                if vis >= BROWSE_VISIBLE_ROWS || row_pos >= filtered.len() {
                    return (SemanticOutcome::NotFound, SemanticEffect::None);
                }
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                        state.browse_selected = row_pos;
                        state.focus = FocusField::None;
                        state.editor.active = false;
                        if let Some(card) = filtered
                            .get(row_pos)
                            .and_then(|&ci| state.active_deck().and_then(|d| d.cards.get(ci)))
                        {
                            state.status_msg = format!("Selected card #{}", card.id);
                        }
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            match node_id {
                NODE_INPUT_BROWSE_SEARCH => {
                    return match action {
                        SemanticAction::Focus | SemanticAction::Invoke => {
                            state.focus = FocusField::BrowseSearch;
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        SemanticAction::SetValue(text) => {
                            state.set_field_value(FocusField::BrowseSearch, text);
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_BROWSE_ADD => {
                    return match action {
                        SemanticAction::Invoke => {
                            state.start_add_card();
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_BROWSE_EDIT => {
                    let has_sel = state.filtered_card_indices().get(state.browse_selected).is_some();
                    return match action {
                        SemanticAction::Invoke => {
                            if !has_sel {
                                (SemanticOutcome::Unsupported, SemanticEffect::None)
                            } else {
                                state.start_edit_selected_card();
                                (SemanticOutcome::Ok, SemanticEffect::None)
                            }
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_BROWSE_RESET => {
                    let has_sel = state.filtered_card_indices().get(state.browse_selected).is_some();
                    return match action {
                        SemanticAction::Invoke => {
                            if !has_sel {
                                (SemanticOutcome::Unsupported, SemanticEffect::None)
                            } else {
                                state.reset_selected_browse_card();
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_BROWSE_DELETE => {
                    let has_sel = state.filtered_card_indices().get(state.browse_selected).is_some();
                    return match action {
                        SemanticAction::Invoke => {
                            if !has_sel {
                                (SemanticOutcome::Unsupported, SemanticEffect::None)
                            } else {
                                state.delete_selected_browse_card();
                                (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                            }
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_INPUT_EDITOR_FRONT | NODE_INPUT_EDITOR_BACK | NODE_INPUT_EDITOR_HINT => {
                    if !state.editor.active {
                        return (SemanticOutcome::NotFound, SemanticEffect::None);
                    }
                    let field = match node_id {
                        NODE_INPUT_EDITOR_FRONT => FocusField::EditorFront,
                        NODE_INPUT_EDITOR_BACK => FocusField::EditorBack,
                        _ => FocusField::EditorHint,
                    };
                    return match action {
                        SemanticAction::Focus | SemanticAction::Invoke => {
                            state.focus = field;
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        SemanticAction::SetValue(text) => {
                            state.set_field_value(field, text);
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_EDITOR_SAVE => {
                    if !state.editor.active {
                        return (SemanticOutcome::NotFound, SemanticEffect::None);
                    }
                    return match action {
                        SemanticAction::Invoke => {
                            let saved = state.save_editor_card();
                            let eff = if saved {
                                SemanticEffect::PersistIfDirty
                            } else {
                                SemanticEffect::None
                            };
                            (SemanticOutcome::Ok, eff)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                NODE_BTN_EDITOR_CANCEL => {
                    if !state.editor.active {
                        return (SemanticOutcome::NotFound, SemanticEffect::None);
                    }
                    return match action {
                        SemanticAction::Invoke => {
                            state.editor.active = false;
                            state.focus = FocusField::None;
                            state.status_msg = "Cancelled card editing".into();
                            (SemanticOutcome::Ok, SemanticEffect::None)
                        }
                        _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                    };
                }
                _ => {}
            }
        }
        Tab::Stats => match node_id {
            NODE_BTN_RETENTION_85 | NODE_BTN_RETENTION_90 | NODE_BTN_RETENTION_95 => {
                let pct = match node_id {
                    NODE_BTN_RETENTION_85 => 85,
                    NODE_BTN_RETENTION_90 => 90,
                    _ => 95,
                };
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                        state.set_retention_pct(pct);
                        (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_STATS_ADVANCE_DAY => {
                return match action {
                    SemanticAction::Invoke => {
                        state.advance_day();
                        (SemanticOutcome::Ok, SemanticEffect::PersistIfDirty)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            _ => {}
        },
        Tab::Csv => match node_id {
            NODE_INPUT_CSV_PATH => {
                return match action {
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        state.focus = FocusField::CsvPath;
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    SemanticAction::SetValue(text) => {
                        state.set_field_value(FocusField::CsvPath, text);
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_EXPORT => {
                return match action {
                    SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CsvExportFile),
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_IMPORT => {
                return match action {
                    SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CsvImportFile),
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_DEMO => {
                return match action {
                    SemanticAction::Invoke => {
                        let n = state.import_demo_csv();
                        let eff = if n > 0 {
                            SemanticEffect::PersistIfDirty
                        } else {
                            SemanticEffect::None
                        };
                        (SemanticOutcome::Ok, eff)
                    }
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_SAVE => {
                return match action {
                    SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::PersistExplicit),
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_COPY => {
                return match action {
                    SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CsvCopyClip),
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            NODE_BTN_CSV_PASTE => {
                return match action {
                    SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::CsvPasteClip),
                    _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
                };
            }
            _ => {}
        },
    }

    // 4. Read-only nodes present in the current tree -> Unsupported; absent -> NotFound
    let tree = build_semantic_tree(state);
    if tree.find(node_id).is_some() {
        (SemanticOutcome::Unsupported, SemanticEffect::None)
    } else {
        (SemanticOutcome::NotFound, SemanticEffect::None)
    }
}

/// Pure host-testable semantic action handler.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::ST_INTERACTIVE;

    fn assert_tree_clean(state: &AppState) -> SemanticTree {
        let tree = build_semantic_tree(state);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        // Also verify every interactive node has a unique non-empty label
        let mut labels: Vec<String> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.iter().any(|l| l == &n.label),
                    "duplicate interactive label '{}' (id={})",
                    n.label,
                    n.id
                );
                labels.push(n.label.clone());
            }
        }
        tree
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_states() {
        let mut app = AppState::new_default();

        // 1. Study unflipped (default)
        let t_study = assert_tree_clean(&app);
        assert!(t_study.find(NODE_OUT_QUESTION).unwrap().value.contains("x86_64"));
        assert!(t_study.find(NODE_OUT_ANSWER).is_none());
        assert!(t_study.find(NODE_BTN_SHOW_ANSWER).is_some());

        // 2. Study with hint visible
        app.toggle_hint();
        let t_hint = assert_tree_clean(&app);
        assert!(t_hint.find(NODE_OUT_HINT).is_some());

        // 3. Study flipped (answer + 4 rating buttons)
        app.flip_card();
        let t_flip = assert_tree_clean(&app);
        assert!(t_flip.find(NODE_OUT_ANSWER).unwrap().value.contains("PML4"));
        assert!(t_flip.find(NODE_BTN_RATE_GOOD).unwrap().label.starts_with("Rate Good"));

        // 4. Study with new deck input open
        app.toggle_adding_deck();
        let t_deck_add = assert_tree_clean(&app);
        assert!(t_deck_add.find(NODE_INPUT_NEW_DECK).is_some());
        assert!(t_deck_add.find(NODE_BTN_NEW_DECK_CONFIRM).is_some());
        app.toggle_adding_deck();

        // 5. Study deck completed state
        app.new_deck_buf = "Empty Test".into();
        assert!(app.create_new_deck());
        let t_done = assert_tree_clean(&app);
        assert!(t_done.find(NODE_OUT_DECK_COMPLETE).is_some());
        assert!(t_done.find(NODE_BTN_ADVANCE_DAY).is_some());
        app.select_deck(0);

        // 6. Browse default & editor open
        app.set_tab(Tab::Browse);
        let t_browse = assert_tree_clean(&app);
        assert!(t_browse.find(NODE_INPUT_BROWSE_SEARCH).is_some());
        assert!(t_browse.find(NODE_OUT_INSPECTOR_Q).is_some());
        app.start_add_card();
        let t_edit = assert_tree_clean(&app);
        assert!(t_edit.find(NODE_INPUT_EDITOR_FRONT).is_some());
        assert!(t_edit.find(NODE_BTN_EDITOR_SAVE).is_some());
        app.editor.active = false;

        // 7. Stats view
        app.set_tab(Tab::Stats);
        let t_stats = assert_tree_clean(&app);
        assert!(t_stats.find(NODE_OUT_FORECAST).is_some());
        assert!(t_stats.find(NODE_BTN_RETENTION_95).is_some());

        // 8. CSV view
        app.set_tab(Tab::Csv);
        let t_csv = assert_tree_clean(&app);
        assert!(t_csv.find(NODE_INPUT_CSV_PATH).is_some());
        assert!(t_csv.find(NODE_OUT_CSV_PREVIEW).is_some());
    }

    #[test]
    fn semantic_act_supports_invoke_toggle_select_set_value_focus_and_not_found() {
        let mut app = AppState::new_default();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut app, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive view node -> NotFound
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_RATE_GOOD, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Read-only visible node -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut app, NODE_OUT_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );

        // Toggle hint on Study view
        assert!(!app.showing_hint);
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_HINT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(app.showing_hint);

        // Invoke Show Answer, then Rate Good, then Undo Review
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_SHOW_ANSWER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(app.showing_answer);
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_RATE_GOOD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(app.reviewed_today, 1);
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(app.reviewed_today, 0);

        // Select another deck in sidebar
        assert_eq!(
            handle_semantic_act(&mut app, NODE_DECK_ITEM_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(app.selected_deck, 2);

        // Select Browse tab, Focus + SetValue search box
        assert_eq!(
            handle_semantic_act(&mut app, NODE_TAB_BROWSE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(app.tab, Tab::Browse);
        assert_eq!(
            handle_semantic_act(&mut app, NODE_INPUT_BROWSE_SEARCH, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(app.focus, FocusField::BrowseSearch);
        assert_eq!(
            handle_semantic_act(
                &mut app,
                NODE_INPUT_BROWSE_SEARCH,
                SemanticAction::SetValue("운영체제")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(app.filtered_card_indices().len(), 1);

        // Add a card entirely via semantic actions!
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_BROWSE_ADD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut app,
                NODE_INPUT_EDITOR_FRONT,
                SemanticAction::SetValue("What is FSRS?")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut app,
                NODE_INPUT_EDITOR_BACK,
                SemanticAction::SetValue("Free Spaced Repetition Scheduler")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_EDITOR_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!app.editor.active);

        // Switch to Stats and select 95% target retention
        assert_eq!(
            handle_semantic_act(&mut app, NODE_TAB_STATS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_RETENTION_95, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(app.desired_retention_pct, 95);

        // Switch to CSV and load demo CSV
        assert_eq!(
            handle_semantic_act(&mut app, NODE_TAB_CSV, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let before = app.active_deck().unwrap().cards.len();
        assert_eq!(
            handle_semantic_act(&mut app, NODE_BTN_CSV_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(app.active_deck().unwrap().cards.len(), before + 4);
    }

    #[test]
    fn semantic_new_deck_scroll_and_duplicate_names_remain_valid() {
        let mut app = AppState::new_default();

        // Create two decks via semantic actions (total 6 decks > 5 visible rows)
        for name in ["Custom Deck", "Custom Deck"] {
            assert_eq!(
                handle_semantic_act(&mut app, NODE_BTN_NEW_DECK_TOGGLE, SemanticAction::Toggle),
                SemanticOutcome::Ok
            );
            assert!(app.adding_deck);
            assert_eq!(
                handle_semantic_act(
                    &mut app,
                    NODE_INPUT_NEW_DECK,
                    SemanticAction::SetValue(name)
                ),
                SemanticOutcome::Ok
            );
            assert_eq!(
                handle_semantic_act(&mut app, NODE_BTN_NEW_DECK_CONFIRM, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
            assert!(!app.adding_deck);
            assert_tree_clean(&app);
        }

        assert_eq!(app.decks.len(), 6);
        assert_eq!(app.selected_deck, 5);
        // Selected deck must be scrolled into visible window
        assert!(app.selected_deck >= app.deck_scroll && app.selected_deck < app.deck_scroll + 5);
    }

    #[test]
    fn undo_matches_card_id_safely_after_deletion() {
        let mut app = AppState::new_default();
        app.flip_card();
        assert!(app.rate_current(Rating::Good));
        // Delete first card in deck (not necessarily the rated card, or even the rated card)
        app.set_tab(Tab::Browse);
        app.browse_selected = 0;
        let deleted_id = app.active_deck().unwrap().cards[0].id;
        let rated_id = app.undo_stack.last().unwrap().previous_card.id;
        assert!(app.delete_selected_browse_card());
        if deleted_id != rated_id {
            // Undo must still restore the exact rated card by ID despite index shift
            assert!(app.undo_last_review());
            assert!(app.active_deck().unwrap().cards.iter().any(|c| c.id == rated_id));
        }
    }
}
