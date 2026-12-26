//! OS-Native Semantic UI tree builder (`<= 96` nodes, pairwise non-overlapping rects)
//! and `OP_SEMANTIC_ACT` router for `fmonto` Ontology & AI Agent Memory Explorer.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use fmonto::env::Env;

use crate::layout::{self, FILTER_TAB_COUNT, INSPECTOR_TAB_COUNT, STATUS_RECT, VISIBLE_ROWS};
use crate::model::{format_commit_short, FilterTab, FmontoModel, InspectorTab};

// Stable unique non-zero semantic node IDs
pub const NID_SEED_DEMO: u32 = 10;
pub const NID_REMEMBER: u32 = 11;
pub const NID_REACH: u32 = 12;
pub const NID_VERIFY: u32 = 13;
pub const NID_EXPORT: u32 = 14;
pub const NID_REOPEN: u32 = 15;

pub const NID_STAT_COMMIT: u32 = 20;
pub const NID_STAT_FACTS: u32 = 21;
pub const NID_STAT_STORAGE: u32 = 22;

pub const NID_FILTER_BASE: u32 = 30; // 30..33
pub const NID_SEARCH_INPUT: u32 = 35;
pub const NID_MATCH_MODE: u32 = 36;
pub const NID_CLEAR_SEARCH: u32 = 37;

pub const NID_PREV_PAGE: u32 = 40;
pub const NID_NEXT_PAGE: u32 = 41;
pub const NID_ROW_BASE: u32 = 50; // 50..63 (up to 14 visible fact rows)

pub const NID_INSP_TAB_BASE: u32 = 70; // 70..72
pub const NID_SELECTED_CARD: u32 = 74;
pub const NID_INSPECTOR_BODY: u32 = 75;
pub const NID_INSP_PRIMARY: u32 = 76;
pub const NID_INSP_SECONDARY: u32 = 77;

pub const NID_STATUS: u32 = 90;

pub fn build_semantic_tree<E: Env + Clone>(model: &FmontoModel<E>) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top action toolbar (6 interactive controls)
    tree.button(
        NID_SEED_DEMO,
        layout::btn_seed_demo(),
        "Seed Agent Memory & KG Demo",
        true,
        false,
    );
    tree.button(
        NID_REMEMBER,
        layout::btn_remember(),
        "Remember New Decision",
        true,
        false,
    );
    tree.button(
        NID_REACH,
        layout::btn_reach(),
        "Trace Reachability",
        model.selected_row().is_some(),
        model.inspector_tab == InspectorTab::Reach,
    );
    tree.button(
        NID_VERIFY,
        layout::btn_verify(),
        "Verify CRC32C Blocks",
        true,
        model.last_verify_ok == Some(true),
    );
    tree.button(
        NID_EXPORT,
        layout::btn_export(),
        "Export Ontology JSONL",
        true,
        false,
    );
    tree.button(
        NID_REOPEN,
        layout::btn_reopen(),
        "Reopen Store (.FM0/.FM1)",
        true,
        false,
    );

    // 2. Live telemetry pills (3 labels)
    let (commit_val, storage_val) = match model.stats() {
        Some(st) => (
            format!("v{}.0 {}", st.format_version, format_commit_short(st.last_commit)),
            format!("{} blk / {} slab", st.image_blocks, st.cache_slabs_allocated),
        ),
        None => (String::from("closed"), String::from("0 blk")),
    };
    let facts_val = format!("{} raw / {} inferred", model.raw_total, model.inferred_total);
    tree.label_val(NID_STAT_COMMIT, layout::stat_commit_rect(), "Format & Commit", &commit_val);
    tree.label_val(NID_STAT_FACTS, layout::stat_facts_rect(), "Ontology Facts", &facts_val);
    tree.label_val(NID_STAT_STORAGE, layout::stat_storage_rect(), "Storage & Cache", &storage_val);

    // 3. Filter tabs + Search bar (7 interactive controls)
    for i in 0..FILTER_TAB_COUNT {
        let tab = FilterTab::from_index(i);
        tree.tab(
            NID_FILTER_BASE + i as u32,
            layout::filter_tab_rect(i),
            tab.semantic_label(),
            model.filter_tab == tab,
            false,
        );
    }
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search Terms or New Decision Note",
        &model.search,
        model.search_focused,
    );
    tree.button(
        NID_MATCH_MODE,
        layout::btn_match_mode(),
        &format!("Match Mode: {}", model.match_mode_label()),
        true,
        false,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::btn_clear_search(),
        "Clear Search Filter",
        !model.search.is_empty(),
        false,
    );

    // 4. Fact table pagination + visible fact rows
    let can_prev = model.scroll > 0;
    let can_next = model.scroll + VISIBLE_ROWS < model.rows.len();
    tree.button(NID_PREV_PAGE, layout::btn_prev_page(), "Previous Facts Page", can_prev, false);
    tree.button(NID_NEXT_PAGE, layout::btn_next_page(), "Next Facts Page", can_next, false);

    let slice = model.visible_slice();
    for (i, row) in slice.iter().enumerate() {
        let abs_idx = model.scroll + i;
        let tag = if row.inferred { "INFERRED" } else { "ASSERTED" };
        let label = format!("Fact #{}: [{}] {}", abs_idx + 1, tag, row.s_text);
        let value = format!("{} -> {}", row.p_text, row.o_text);
        tree.list_item(
            NID_ROW_BASE + i as u32,
            layout::fact_row_rect(i),
            &label,
            &value,
            abs_idx == model.selected,
        );
    }

    // 5. Right inspector tabs + summary card + detail panel + action buttons
    for i in 0..INSPECTOR_TAB_COUNT {
        let tab = InspectorTab::from_index(i);
        tree.tab(
            NID_INSP_TAB_BASE + i as u32,
            layout::inspector_tab_rect(i),
            tab.semantic_label(),
            model.inspector_tab == tab,
            false,
        );
    }

    let sel_summary = match model.selected_row() {
        Some(r) => format!(
            "[{}] {} {} {}",
            if r.inferred { "INF" } else { "RAW" },
            r.s_text,
            r.p_text,
            r.o_text
        ),
        None => String::from("No fact selected"),
    };
    tree.panel(
        NID_SELECTED_CARD,
        layout::selected_card_rect(),
        "Selected Ontology Fact",
        &sel_summary,
    );

    let (body_label, body_val, pri_label, sec_label) = match model.inspector_tab {
        InspectorTab::Proof => {
            let first = model
                .proof_lines
                .first()
                .map(String::as_str)
                .unwrap_or("No proof loaded");
            (
                "Derivation Proof Tree",
                format!("{} lines: {}", model.proof_lines.len(), first),
                "Trace Subject Reach",
                "Explain Selected Fact",
            )
        }
        InspectorTab::Reach => (
            "Transitive Reachability Results",
            format!(
                "{} ({}) -> {} nodes",
                model.reach_subject,
                if model.reach_rev { "REV" } else { "FWD" },
                model.reach_entries.len()
            ),
            if model.reach_rev {
                "Direction: Reverse (Toggle)"
            } else {
                "Direction: Forward (Toggle)"
            },
            "Back To Proof Tree",
        ),
        InspectorTab::Stats => (
            "fmonto v1.0 Engine Telemetry",
            format!("{} | {}", commit_val, storage_val),
            "Run CRC32C Block Verify",
            "Export Snapshot JSONL",
        ),
    };
    tree.panel(NID_INSPECTOR_BODY, layout::inspector_body_rect(), body_label, &body_val);
    tree.button(NID_INSP_PRIMARY, layout::btn_insp_primary(), pri_label, true, false);
    tree.button(NID_INSP_SECONDARY, layout::btn_insp_secondary(), sec_label, true, false);

    // 6. Status bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &model.status);

    tree
}

pub fn handle_semantic_act<E, W>(
    model: &mut FmontoModel<E>,
    write_export: W,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome
where
    E: Env + Clone,
    W: FnMut(&str, &[u8]) -> Result<(), String>,
{
    match node_id {
        NID_SEED_DEMO => match action {
            SemanticAction::Invoke => {
                model.seed_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REMEMBER => match action {
            SemanticAction::Invoke => {
                model.remember_new_decision();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REACH => match action {
            SemanticAction::Invoke => {
                model.set_inspector_tab(InspectorTab::Reach);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_VERIFY => match action {
            SemanticAction::Invoke => {
                model.verify_store();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT => match action {
            SemanticAction::Invoke => {
                if let Err(e) = model.export_jsonl_with(write_export) {
                    model.status = format!("Export error: {e}");
                    model.status_alert = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REOPEN => match action {
            SemanticAction::Invoke => {
                model.reopen_store();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_FILTER_BASE..NID_FILTER_BASE + FILTER_TAB_COUNT as u32).contains(&n) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    model.set_filter_tab(FilterTab::from_index((n - NID_FILTER_BASE) as usize));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                model.search_focused = true;
                model.set_search(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                model.search_focused = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_MATCH_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                model.cycle_match_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH => match action {
            SemanticAction::Invoke => {
                model.clear_search();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_PAGE => match action {
            SemanticAction::Invoke => {
                model.page_prev();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_PAGE => match action {
            SemanticAction::Invoke => {
                model.page_next();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_ROW_BASE..NID_ROW_BASE + VISIBLE_ROWS as u32).contains(&n) => {
            let rel = (n - NID_ROW_BASE) as usize;
            let abs_idx = model.scroll + rel;
            if abs_idx >= model.rows.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    model.select_row(abs_idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        n if (NID_INSP_TAB_BASE..NID_INSP_TAB_BASE + INSPECTOR_TAB_COUNT as u32).contains(&n) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    model.set_inspector_tab(InspectorTab::from_index(
                        (n - NID_INSP_TAB_BASE) as usize,
                    ));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_INSP_PRIMARY => match action {
            SemanticAction::Invoke => {
                match model.inspector_tab {
                    InspectorTab::Proof => model.set_inspector_tab(InspectorTab::Reach),
                    InspectorTab::Reach => model.toggle_reach_dir(),
                    InspectorTab::Stats => model.verify_store(),
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INSP_SECONDARY => match action {
            SemanticAction::Invoke => {
                match model.inspector_tab {
                    InspectorTab::Proof => model.explain_selected(),
                    InspectorTab::Reach => model.set_inspector_tab(InspectorTab::Proof),
                    InspectorTab::Stats => {
                        if let Err(e) = model.export_jsonl_with(write_export) {
                            model.status = format!("Export error: {e}");
                            model.status_alert = true;
                        }
                    }
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
