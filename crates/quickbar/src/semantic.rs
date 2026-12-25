//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for QuickBar.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 43–51 labeled interactive controls (strictly <= MAX_NODES = 96, validated in 860x560).

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    ActionEffect, DockItemKind, FocusField, HitTarget, InspectorBtn, Layout, QuickBarState,
    UtilityBtn, DOCK_COUNT, DOCK_ITEMS, QUICK_CHIPS,
};
use crate::model::Scope;

// ===========================================================================
// Stable Semantic Node IDs
// ===========================================================================

// Scope Tabs (10..=14)
pub const ID_SCOPE_BASE: u32 = 10;

// Utility Toolbar Buttons (15..=20)
pub const ID_UTIL_RESCAN: u32 = 15;
pub const ID_UTIL_SAVE: u32 = 16;
pub const ID_UTIL_LOAD: u32 = 17;
pub const ID_UTIL_EXPORT_JSON: u32 = 18;
pub const ID_UTIL_EXPORT_MD: u32 = 19;
pub const ID_UTIL_THEME: u32 = 20;

// Spotlight Search Bar & Primary Actions (21..=24)
pub const ID_QUERY_INPUT: u32 = 21;
pub const ID_BTN_CLEAR_QUERY: u32 = 22;
pub const ID_BTN_RUN_PRIMARY: u32 = 23;
pub const ID_BTN_COPY_PRIMARY: u32 = 24;

// Quick-Try Chips (25..=30)
pub const ID_QUICK_CHIP_BASE: u32 = 25;

// Instant Answer Readout & Actions (32..=34)
pub const ID_INSTANT_LABEL: u32 = 32;
pub const ID_BTN_INSTANT_COPY: u32 = 33;
pub const ID_BTN_INSTANT_COPY_ALT: u32 = 34;

// Result List Controls & Visible Items (36..=49)
pub const ID_BTN_SCROLL_UP: u32 = 36;
pub const ID_BTN_SCROLL_DOWN: u32 = 37;
pub const ID_RESULT_ROW_BASE: u32 = 40; // 40..=47 (up to 8 visible rows)

// Inspector Actions (50..=55)
pub const ID_INSP_EXEC: u32 = 50;
pub const ID_INSP_COPY: u32 = 51;
pub const ID_INSP_COPY_ALT: u32 = 52;
pub const ID_INSP_PIN: u32 = 53;
pub const ID_INSP_EDIT: u32 = 54;
pub const ID_INSP_DELETE: u32 = 55;

// Snippet & Workflow Composer Form (60..=67)
pub const ID_SNIP_TITLE: u32 = 60;
pub const ID_SNIP_ALIAS: u32 = 61;
pub const ID_SNIP_CAT: u32 = 62;
pub const ID_SNIP_BODY: u32 = 63;
pub const ID_SNIP_WORKFLOW_CHK: u32 = 64;
pub const ID_SNIP_PINNED_CHK: u32 = 65;
pub const ID_SNIP_SAVE_BTN: u32 = 66;
pub const ID_SNIP_RESET_BTN: u32 = 67;

// Pinned Quick-Launch Dock (70..=75)
pub const ID_DOCK_BASE: u32 = 70;

// Informative Labels (80..=84)
pub const ID_MATCH_COUNT_LBL: u32 = 80;
pub const ID_INSPECTOR_HEADING: u32 = 81;
pub const ID_STATUS_LEFT: u32 = 82;
pub const ID_STATUS_RIGHT: u32 = 83;

pub fn build_semantic_tree(state: &QuickBarState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. 5 Scope Tabs
    for (i, &sc) in Scope::ALL_SCOPES.iter().enumerate() {
        let lbl = format!("Scope: {} ({})", sc.label(), state.scope_count(sc));
        tree.tab(
            ID_SCOPE_BASE + i as u32,
            Layout::scope_tab_rect(i),
            &lbl,
            state.scope == sc,
            false,
        );
    }

    // 2. 6 Utility Toolbar Buttons
    let util_labels = [
        (ID_UTIL_RESCAN, "Rescan OS Apps and Home Files"),
        (ID_UTIL_SAVE, "Save Config Atomically"),
        (ID_UTIL_LOAD, "Reload Saved Config"),
        (ID_UTIL_EXPORT_JSON, "Export Config JSON"),
        (ID_UTIL_EXPORT_MD, "Export Workflows Markdown"),
        (ID_UTIL_THEME, "Toggle Dark or Light Theme"),
    ];
    for (i, &(nid, lbl)) in util_labels.iter().enumerate() {
        tree.button(nid, Layout::utility_btn_rect(i), lbl, true, false);
    }

    // 3. Spotlight Search Textbox + Primary Action Buttons
    tree.textbox(
        ID_QUERY_INPUT,
        Layout::query_input_rect(),
        "Command Search Query",
        &state.query,
        state.focus == FocusField::Query,
    );
    tree.button(
        ID_BTN_CLEAR_QUERY,
        Layout::clear_query_rect(),
        "Clear Search Query",
        true,
        false,
    );
    tree.button(
        ID_BTN_RUN_PRIMARY,
        Layout::run_primary_rect(),
        "Run or Launch Primary Result",
        true,
        false,
    );
    tree.button(
        ID_BTN_COPY_PRIMARY,
        Layout::copy_primary_rect(),
        "Copy Primary Answer or Item",
        true,
        false,
    );

    // 4. 6 Quick-Try Instant Chips
    for (i, &(_, expr)) in QUICK_CHIPS.iter().enumerate() {
        let lbl = format!("Try Instant Query: {expr}");
        tree.button(
            ID_QUICK_CHIP_BASE + i as u32,
            Layout::quick_chip_rect(i),
            &lbl,
            true,
            state.query.trim() == expr,
        );
    }

    // Match Count Summary Label
    tree.label_val(
        ID_MATCH_COUNT_LBL,
        Layout::match_pill_rect(),
        "Active Results",
        &format!("{} matches in {}", state.hits.len(), state.scope.label()),
    );

    // 5. Instant Answer Hero Card (when active)
    let has_instant = state.instant.is_some();
    if let Some(inst) = &state.instant {
        tree.label_val(
            ID_INSTANT_LABEL,
            Layout::instant_card_rect(),
            &format!("Instant {} Answer", inst.kind_badge()),
            &inst.primary_label(),
        );
        tree.button(
            ID_BTN_INSTANT_COPY,
            Layout::instant_copy_primary_rect(),
            "Copy Instant Answer",
            true,
            false,
        );
        tree.button(
            ID_BTN_INSTANT_COPY_ALT,
            Layout::instant_copy_alt_rect(),
            "Copy Secondary Format (Hex or HSL)",
            true,
            false,
        );
    }

    // 6. Scroll Buttons + Visible Result ListItems
    tree.button(
        ID_BTN_SCROLL_UP,
        Layout::scroll_up_rect(has_instant),
        "Scroll Results Up",
        state.scroll > 0,
        false,
    );
    let vis_cap = state.visible_rows_cap();
    tree.button(
        ID_BTN_SCROLL_DOWN,
        Layout::scroll_down_rect(has_instant),
        "Scroll Results Down",
        state.scroll + vis_cap < state.hits.len(),
        false,
    );

    let vis_count = state.hits.len().saturating_sub(state.scroll).min(vis_cap);
    for vi in 0..vis_count {
        let idx = state.scroll + vi;
        if let Some(hit) = state.hits.get(idx) {
            let lbl = format!("[{}] {}", hit.badge, hit.title);
            let val = format!("{} ({})", hit.right_tag, hit.subtitle);
            tree.list_item(
                ID_RESULT_ROW_BASE + vi as u32,
                Layout::result_row_rect(vi, has_instant),
                &lbl,
                &val,
                idx == state.selected,
            );
        }
    }

    // 7. Right Pane Inspector Heading + 6 Inspector Action Buttons
    let insp_heading = state
        .selected_hit()
        .map(|h| format!("Inspector: [{}] {}", h.badge, h.title))
        .unwrap_or_else(|| String::from("Inspector: Instant Evaluator"));
    tree.heading(
        ID_INSPECTOR_HEADING,
        gui_core::Rect::from_xywh(526, 152, 312, 22),
        &insp_heading,
    );
    let insp_btns = [
        (ID_INSP_EXEC, "Launch or Run Selected Item"),
        (ID_INSP_COPY, "Copy Selected Item Value"),
        (ID_INSP_COPY_ALT, "Copy Selected Item Alias or Secondary"),
        (ID_INSP_PIN, "Pin or Unpin Selected Snippet"),
        (ID_INSP_EDIT, "Load Selected Snippet into Composer"),
        (ID_INSP_DELETE, "Delete Selected Snippet"),
    ];
    for (i, &(nid, lbl)) in insp_btns.iter().enumerate() {
        tree.button(nid, Layout::inspector_btn_rect(i), lbl, true, false);
    }

    // 8. Right Pane Custom Snippet & Workflow Composer (8 interactive controls)
    tree.textbox(
        ID_SNIP_TITLE,
        Layout::snip_title_rect(),
        "Snippet Title",
        &state.form_title,
        state.focus == FocusField::SnippetTitle,
    );
    tree.textbox(
        ID_SNIP_ALIAS,
        Layout::snip_alias_rect(),
        "Snippet Alias",
        &state.form_alias,
        state.focus == FocusField::SnippetAlias,
    );
    tree.textbox(
        ID_SNIP_CAT,
        Layout::snip_cat_rect(),
        "Snippet Category",
        &state.form_category,
        state.focus == FocusField::SnippetCategory,
    );
    tree.textbox(
        ID_SNIP_BODY,
        Layout::snip_body_rect(),
        "Snippet Content or Command",
        &state.form_body,
        state.focus == FocusField::SnippetBody,
    );
    tree.checkbox(
        ID_SNIP_WORKFLOW_CHK,
        Layout::snip_workflow_chk_rect(),
        "Mark as Shell Workflow",
        state.form_is_workflow,
        true,
    );
    tree.checkbox(
        ID_SNIP_PINNED_CHK,
        Layout::snip_pinned_chk_rect(),
        "Pin Snippet to Top",
        state.form_pinned,
        true,
    );
    tree.button(
        ID_SNIP_SAVE_BTN,
        Layout::snip_save_btn_rect(),
        "Save Custom Snippet",
        true,
        false,
    );
    tree.button(
        ID_SNIP_RESET_BTN,
        Layout::snip_reset_btn_rect(),
        "Reset Snippet Composer",
        true,
        false,
    );

    // 9. Pinned Quick-Launch Dock (6 always-present quick actions)
    for i in 0..DOCK_COUNT {
        let lbl = match DOCK_ITEMS[i] {
            DockItemKind::App { label, .. } => format!("Quick Launch: {label}"),
            DockItemKind::SnippetAlias { label, .. } => format!("Quick Workflow: {label}"),
        };
        tree.button(
            ID_DOCK_BASE + i as u32,
            Layout::dock_btn_rect(i),
            &lbl,
            true,
            false,
        );
    }

    // 10. Status Bar Labels
    tree.label_val(
        ID_STATUS_LEFT,
        Layout::status_left_rect(),
        "Status",
        &state.status_text,
    );
    tree.label_val(
        ID_STATUS_RIGHT,
        Layout::status_right_rect(),
        "Summary",
        &format!(
            "{} Apps · {} Files · {} Snippets",
            state.apps.len(),
            state.files.len(),
            state.config.snippets.len()
        ),
    );

    tree
}

pub fn handle_semantic_act(
    state: &mut QuickBarState,
    node_id: u32,
    action: SemanticAction<'_>,
    effect_out: &mut ActionEffect,
) -> SemanticOutcome {
    *effect_out = ActionEffect::None;

    // Scope Tabs (10..=14)
    if (ID_SCOPE_BASE..ID_SCOPE_BASE + 5).contains(&node_id) {
        let idx = (node_id - ID_SCOPE_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                *effect_out = state.handle_click(HitTarget::ScopeTab(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // Utility Toolbar (15..=20)
    if (ID_UTIL_RESCAN..=ID_UTIL_THEME).contains(&node_id) {
        let idx = (node_id - ID_UTIL_RESCAN) as usize;
        if let Some(&btn) = UtilityBtn::ALL.get(idx) {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    *effect_out = state.handle_click(HitTarget::Utility(btn));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        return SemanticOutcome::NotFound;
    }

    // Quick-Try Chips (25..=30)
    if (ID_QUICK_CHIP_BASE..ID_QUICK_CHIP_BASE + QUICK_CHIPS.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_QUICK_CHIP_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                *effect_out = state.handle_click(HitTarget::QuickChip(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // Result List Items (40..=47)
    let vis_cap = state.visible_rows_cap();
    if (ID_RESULT_ROW_BASE..ID_RESULT_ROW_BASE + vis_cap as u32).contains(&node_id) {
        let vi = (node_id - ID_RESULT_ROW_BASE) as usize;
        let idx = state.scroll + vi;
        if idx >= state.hits.len() {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                state.selected = idx;
                if let Some(h) = state.hits.get(idx) {
                    state.set_status(format!("Selected [{}] {}", h.badge, h.title), false);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                state.selected = idx;
                *effect_out = state.execute_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // Inspector Actions (50..=55)
    if (ID_INSP_EXEC..=ID_INSP_DELETE).contains(&node_id) {
        let idx = (node_id - ID_INSP_EXEC) as usize;
        if let Some(&btn) = InspectorBtn::ALL.get(idx) {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    *effect_out = state.handle_click(HitTarget::Inspector(btn));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        return SemanticOutcome::NotFound;
    }

    // Dock Buttons (70..=75)
    if (ID_DOCK_BASE..ID_DOCK_BASE + DOCK_COUNT as u32).contains(&node_id) {
        let idx = (node_id - ID_DOCK_BASE) as usize;
        return match action {
            SemanticAction::Invoke => {
                *effect_out = state.trigger_dock(idx);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        ID_QUERY_INPUT => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::Query;
                state.set_query(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::Query;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                *effect_out = state.execute_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CLEAR_QUERY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.handle_click(HitTarget::ClearQuery);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RUN_PRIMARY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.execute_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COPY_PRIMARY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.copy_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_INSTANT_COPY => {
            if state.instant.is_none() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    *effect_out = state.copy_primary();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_INSTANT_COPY_ALT => {
            if state.instant.is_none() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    *effect_out = state.copy_instant_secondary();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.scroll_list(-2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.scroll_list(2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_TITLE => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetTitle;
                state.form_title = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetTitle;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_ALIAS => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetAlias;
                state.form_alias = v.to_ascii_lowercase();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetAlias;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_CAT => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetCategory;
                state.form_category = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetCategory;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_BODY => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetBody;
                state.form_body = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetBody;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_WORKFLOW_CHK => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.form_is_workflow = !state.form_is_workflow;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_PINNED_CHK => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.form_pinned = !state.form_pinned;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_SAVE_BTN => match action {
            SemanticAction::Invoke => {
                *effect_out = state.handle_click(HitTarget::SnipSaveBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_RESET_BTN => match action {
            SemanticAction::Invoke => {
                state.reset_snippet_form();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
