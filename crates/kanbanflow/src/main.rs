//! KanbanFlow — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! kanban & sprint board (Linear / Trello / Jira style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{SemanticAction, SemanticOutcome, MAX_NODES, ST_CHECKED, ST_INTERACTIVE};
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{BoardDocument, MAX_UNDO};
    use crate::export::{
        csv_escape, parse_kanban_json, DEFAULT_CSV_PATH, DEFAULT_JSON_PATH, DEFAULT_MD_PATH,
        DEFAULT_PDF_PATH,
    };
    use crate::layout::{hit_ui, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        Column, Priority, PriorityFilter, Tag, TagFilter, BURNDOWN_DAYS, SHOWCASE_BOARD_NAME,
        SHOWCASE_INITIAL_CARD_ID, WIP_LIMIT_DEFAULT,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_ADD_CARD, NID_CARD_SLOT_BASE,
        NID_COL_ADD_BASE, NID_DEL_CARD, NID_DUP_CARD, NID_EXPORT_CSV, NID_EXPORT_MD,
        NID_EXPORT_PDF, NID_FILTER_PRI_BASE, NID_FILTER_TAG_BASE, NID_INSP_ASSIGNEE,
        NID_INSP_DESC, NID_INSP_DUE, NID_INSP_PRI_BASE, NID_INSP_PTS_BASE,
        NID_INSP_SUBTASK_BASE, NID_INSP_TAG_BASE, NID_INSP_TITLE, NID_LOAD_JSON, NID_MOVE_DOWN,
        NID_MOVE_LEFT, NID_MOVE_RIGHT, NID_MOVE_UP, NID_REDO, NID_RESET_FILTERS, NID_SAVE_JSON,
        NID_SEARCH, NID_UNDO,
    };

    #[test]
    fn showcase_initializes_10_cards_across_all_4_columns_and_valid_metrics() {
        let doc = BoardDocument::new();
        assert_eq!(doc.board_name, SHOWCASE_BOARD_NAME);
        assert_eq!(doc.cards.len(), 10);
        assert_eq!(doc.wip_limit, WIP_LIMIT_DEFAULT);
        assert_eq!(doc.selected_card_id, Some(SHOWCASE_INITIAL_CARD_ID));

        let m = doc.metrics();
        assert_eq!(m.col_cards, [3, 3, 2, 2]);
        assert_eq!(m.col_points, [10, 16, 8, 8]);
        assert_eq!(m.total_points, 42);
        assert_eq!(m.done_points, 8);
        assert_eq!(m.remaining_points, 34);
        assert_eq!(m.completion_pct, 19);
        assert_eq!(m.in_progress_count, 3);
        assert!(!m.wip_exceeded, "3/3 should be at limit, not yet exceeded");
        assert_eq!(m.subtasks_total, 30);
        assert!(m.subtasks_done >= 15);

        // Burndown math invariants (pure integer, monotonic, bounded)
        assert_eq!(m.burndown_ideal[0], m.total_points);
        assert_eq!(m.burndown_ideal[BURNDOWN_DAYS - 1], 0);
        assert_eq!(m.burndown_actual[0], m.total_points);
        assert_eq!(m.burndown_actual[m.current_day_idx], m.remaining_points);
        for d in 1..BURNDOWN_DAYS {
            assert!(m.burndown_ideal[d] <= m.burndown_ideal[d - 1]);
            assert!(m.burndown_actual[d] <= m.burndown_actual[d - 1]);
        }
    }

    #[test]
    fn card_crud_column_moves_wip_limit_warning_and_priority_reordering() {
        let mut doc = BoardDocument::new();

        // Add a card into In Progress -> triggers WIP limit warning (4/3)!
        let new_id = doc.add_card_in_column(Column::InProgress).expect("add card");
        assert_eq!(doc.cards.len(), 11);
        assert_eq!(doc.selected_card_id, Some(new_id));
        let m = doc.metrics();
        assert_eq!(m.in_progress_count, 4);
        assert!(m.wip_exceeded, "4 cards in In Progress must trigger WIP warning");
        assert!(doc.status.contains("WIP"), "status must warn on WIP exceeded: {}", doc.status);

        // Reorder priority within In Progress: move up, then down
        let before_order = doc.filtered_ids_in_col(Column::InProgress);
        assert_eq!(*before_order.last().unwrap(), new_id);
        assert!(doc.move_selected_up());
        let after_up = doc.filtered_ids_in_col(Column::InProgress);
        assert_eq!(after_up[after_up.len() - 2], new_id);
        assert!(doc.move_selected_down());
        assert_eq!(*doc.filtered_ids_in_col(Column::InProgress).last().unwrap(), new_id);

        // Move Right (In Progress -> Review -> Done) clears WIP warning & increases Done points!
        assert!(doc.move_selected_right());
        assert_eq!(doc.selected_card().unwrap().column, Column::Review);
        assert!(!doc.metrics().wip_exceeded, "WIP back to 3/3");

        let done_pts_before = doc.metrics().done_points;
        assert!(doc.move_selected_right());
        assert_eq!(doc.selected_card().unwrap().column, Column::Done);
        assert_eq!(doc.metrics().done_points, done_pts_before + 3);
        assert!(!doc.move_selected_right(), "cannot move past Done");

        // Move Left back to Review
        assert!(doc.move_selected_left());
        assert_eq!(doc.selected_card().unwrap().column, Column::Review);

        // Duplicate & Delete
        let dup_id = doc.duplicate_selected().expect("dup card");
        assert_eq!(doc.cards.len(), 12);
        assert_eq!(doc.selected_card_id, Some(dup_id));
        assert!(doc.selected_card().unwrap().title.ends_with("(Copy)"));

        assert!(doc.delete_selected());
        assert_eq!(doc.cards.len(), 11);
        assert!(doc.card_by_id(dup_id).is_none());
    }

    #[test]
    fn inspector_fields_subtask_toggles_and_burndown_updates() {
        let mut doc = BoardDocument::new();
        assert_eq!(doc.selected_card_id, Some(104)); // FM-104: 8 pts, 2/3 subtasks done

        let card = doc.selected_card().unwrap();
        assert_eq!(card.subtasks_done(), 2);
        assert_eq!(card.subtask_pct(), 67);

        // Toggle 3rd subtask -> 3/3 (100%)
        assert!(doc.toggle_subtask(2));
        assert_eq!(doc.selected_card().unwrap().subtasks_done(), 3);
        assert_eq!(doc.selected_card().unwrap().subtask_pct(), 100);

        // Toggle 1st subtask off -> 2/3
        assert!(doc.toggle_subtask(0));
        assert_eq!(doc.selected_card().unwrap().subtasks_done(), 2);

        // Update metadata
        assert!(doc.set_selected_title("Semantic Router v2.1"));
        assert!(doc.set_selected_assignee("Hana Cho"));
        assert!(doc.set_selected_due_date("2026-12-28"));
        assert!(doc.set_selected_description("Verified zero-overlap bounds & fast FNV hash."));
        assert!(doc.set_selected_priority(Priority::P1));
        assert!(doc.set_selected_tag(Tag::Security));
        assert!(doc.set_selected_points(5));

        let updated = doc.selected_card().unwrap();
        assert_eq!(updated.title, "Semantic Router v2.1");
        assert_eq!(updated.assignee, "Hana Cho");
        assert_eq!(updated.due_date, "2026-12-28");
        assert_eq!(updated.priority, Priority::P1);
        assert_eq!(updated.tag, Tag::Security);
        assert_eq!(updated.points, 5);
        assert_eq!(updated.initials(), "HC");

        // Moving FM-104 to Done reduces burndown remaining points immediately
        let rem_before = doc.metrics().remaining_points;
        assert!(doc.move_selected_right()); // Review
        assert!(doc.move_selected_right()); // Done
        let m_after = doc.metrics();
        assert_eq!(m_after.remaining_points, rem_before - 5);
        assert_eq!(m_after.burndown_actual[m_after.current_day_idx], m_after.remaining_points);
    }

    #[test]
    fn search_priority_and_tag_filters_compose_and_reset() {
        let mut doc = BoardDocument::new();
        assert_eq!(doc.total_visible_cards(), 10);

        doc.set_priority_filter(PriorityFilter::P0);
        assert_eq!(doc.total_visible_cards(), 2, "FM-104 and FM-107 are P0");

        doc.set_tag_filter(TagFilter::Only(Tag::Security));
        assert_eq!(doc.total_visible_cards(), 1, "only FM-107 is P0 + Security");
        assert_eq!(doc.selected_card().unwrap().key, "FM-107");

        doc.set_priority_filter(PriorityFilter::All);
        assert_eq!(doc.total_visible_cards(), 2, "FM-102 and FM-107 are Security");

        doc.set_search("stack");
        assert_eq!(doc.total_visible_cards(), 1);
        assert_eq!(doc.selected_card().unwrap().key, "FM-107");

        doc.reset_filters();
        assert!(!doc.has_active_filter());
        assert_eq!(doc.total_visible_cards(), 10);
    }

    #[test]
    fn undo_redo_supports_24_levels_cleanly() {
        let mut doc = BoardDocument::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // Push 28 distinct edits -> history caps cleanly at MAX_UNDO (24)
        for i in 0..28 {
            doc.set_selected_title(&alloc::format!("Revision {i}"));
        }
        assert!(doc.can_undo());
        assert_eq!(doc.selected_card().unwrap().title, "Revision 27");

        let mut undo_steps = 0usize;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO);
        assert_eq!(doc.selected_card().unwrap().title, "Revision 3");
        assert!(doc.can_redo());

        let mut redo_steps = 0usize;
        while doc.redo() {
            redo_steps += 1;
        }
        assert_eq!(redo_steps, MAX_UNDO);
        assert_eq!(doc.selected_card().unwrap().title, "Revision 27");
    }

    #[test]
    fn exports_markdown_csv_pdf_and_lossless_kanban_json_roundtrip_via_memory_fs() {
        let mut doc = BoardDocument::new();
        let mut fs = MemoryFs::new();

        // Include tricky CSV/JSON characters (quotes, commas, UTF-8 Korean) to test escaping
        doc.set_selected_title("Router \"v2\", 한글 & Zero-Float");
        doc.set_selected_description("Line A, \"quoted\" notes with comma");
        doc.add_card_in_column(Column::InProgress); // push WIP to 4/3 to verify warning in MD & PDF

        let md_len = doc.export_markdown_to_fs(&mut fs).expect("export md");
        let csv_len = doc.export_csv_to_fs(&mut fs).expect("export csv");
        let pdf_len = doc.export_pdf_to_fs(&mut fs).expect("export pdf");
        let json_len = doc.save_json_to_fs(&mut fs).expect("save json");
        assert!(md_len > 500 && csv_len > 400 && pdf_len > 1000 && json_len > 1000);

        // 1. Verify Markdown board structure & checkboxes
        let md_bytes = fs.read_file(DEFAULT_MD_PATH, 256 * 1024).unwrap();
        let md = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md.contains("# FreeModOS v0.8 Launch Sprint"));
        assert!(md.contains("## Backlog"));
        assert!(md.contains("## In Progress"));
        assert!(md.contains("WIP LIMIT EXCEEDED"));
        assert!(md.contains("## Review"));
        assert!(md.contains("## Done"));
        assert!(md.contains("- [x] "));
        assert!(md.contains("- [ ] "));

        // 2. Verify RFC 4180 CSV escaping & row count
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");

        let csv_bytes = fs.read_file(DEFAULT_CSV_PATH, 256 * 1024).unwrap();
        let csv = core::str::from_utf8(&csv_bytes).unwrap();
        let rows: alloc::vec::Vec<&str> = csv.lines().collect();
        assert_eq!(rows.len(), 12, "1 header + 11 cards");
        assert!(rows[0].starts_with("Key,Column,Priority,Tag,StoryPoints,Title,Assignee,DueDate"));
        assert!(csv.contains("\"Router \"\"v2\"\", 한글 & Zero-Float\""));

        // 3. Verify PDF 1.4 header, EOF, and valid multi-object structure
        let pdf_bytes = fs.read_file(DEFAULT_PDF_PATH, 512 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        let pdf_lossy = alloc::string::String::from_utf8_lossy(&pdf_bytes);
        assert!(pdf_lossy.contains("/Type /Catalog"));
        assert!(pdf_lossy.contains("/MediaBox [0 0 595 842]"));
        assert!(pdf_lossy.contains("KanbanFlow"));

        // 4. Verify lossless `.kanban.json` round-trip
        let json_bytes = fs.read_file(DEFAULT_JSON_PATH, 256 * 1024).unwrap();
        let json_str = core::str::from_utf8(&json_bytes).unwrap();
        let parsed = parse_kanban_json(json_str).expect("parse saved json");
        assert_eq!(parsed.board_name, doc.board_name);
        assert_eq!(parsed.wip_limit, doc.wip_limit);
        assert_eq!(parsed.next_id, doc.next_id);
        assert_eq!(parsed.selected_card_id, doc.selected_card_id);
        assert_eq!(parsed.cards, doc.cards);

        // Mutate document, reload from MemoryFs, and verify full restoration
        let expected_cards = doc.cards.clone();
        doc.delete_selected();
        assert_ne!(doc.cards.len(), expected_cards.len());
        let loaded = doc.load_json_from_fs(&fs).expect("load json");
        assert_eq!(loaded, expected_cards.len());
        assert_eq!(doc.cards, expected_cards);
    }

    #[test]
    fn semantic_tree_non_overlapping_bounds_and_full_act_dispatch() {
        let mut doc = BoardDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();

        assert_eq!(total_nodes, 76, "expected 76 initial semantic nodes");
        assert_eq!(interactive_count, 69, "expected 69 interactive controls");
        assert!(total_nodes <= MAX_NODES, "nodes {total_nodes} > {MAX_NODES}");
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive controls {interactive_count} outside 35..=80"
        );

        // Strict pairwise non-overlapping Rect check across ALL semantic nodes!
        let nodes = tree.nodes();
        let mut ids = BTreeSet::new();
        for (i, a) in nodes.iter().enumerate() {
            assert!(ids.insert(a.id), "duplicate id {}", a.id);
            for b in nodes.iter().skip(i + 1) {
                assert!(
                    a.rect.intersect(b.rect).is_empty(),
                    "overlapping semantic rects: node {} ('{}') {:?} vs node {} ('{}') {:?}",
                    a.id, a.label, a.rect, b.id, b.label, b.rect
                );
            }
        }

        // Verify pointer hit_ui matches semantic rect centers for key controls
        let add_r = tree.find(NID_ADD_CARD).unwrap().rect;
        assert_eq!(hit_ui(add_r.left + 4, add_r.top + 4, &doc), Some(UiTarget::AddCard));
        let card0_r = tree.find(NID_CARD_SLOT_BASE).unwrap().rect;
        assert_eq!(hit_ui(card0_r.left + 8, card0_r.top + 8, &doc), Some(UiTarget::CardSlot(0, 0)));

        // Exercise semantic actions end-to-end
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_CARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cards.len(), 11);
        assert!(doc.metrics().wip_exceeded);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_TITLE, SemanticAction::SetValue("AI Sprint Task")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_ASSIGNEE, SemanticAction::SetValue("Minji Seo")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_DUE, SemanticAction::SetValue("2026-12-30")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_DESC, SemanticAction::SetValue("Driven via semantic SetValue")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_PRI_BASE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_TAG_BASE + 2, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_PTS_BASE + 4, SemanticAction::Invoke), SemanticOutcome::Ok);

        let sel = doc.selected_card().unwrap();
        assert_eq!(sel.title, "AI Sprint Task");
        assert_eq!(sel.assignee, "Minji Seo");
        assert_eq!(sel.due_date, "2026-12-30");
        assert_eq!(sel.priority, Priority::P0);
        assert_eq!(sel.tag, Tag::Ai);
        assert_eq!(sel.points, 8);

        // Toggle subtask via semantic Toggle and verify ST_CHECKED flips in rebuilt tree
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INSP_SUBTASK_BASE, SemanticAction::Toggle), SemanticOutcome::Ok);
        let t2 = build_semantic_tree(&doc);
        assert_ne!(t2.find(NID_INSP_SUBTASK_BASE).unwrap().states & ST_CHECKED, 0);

        // Move card Right / Left / Up / Down, Dup, Del, Undo, Redo
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_card().unwrap().column, Column::Review);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_LEFT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.selected_card().unwrap().column, Column::InProgress);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_UP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MOVE_DOWN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_CARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cards.len(), 12);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_CARD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cards.len(), 11);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cards.len(), 12);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cards.len(), 11);

        // Filters via semantic acts
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SEARCH, SemanticAction::SetValue("AI Sprint")), SemanticOutcome::Ok);
        assert_eq!(doc.total_visible_cards(), 1);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FILTER_PRI_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_FILTER_TAG_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RESET_FILTERS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.total_visible_cards(), 11);

        // Exports & JSON save/load via semantic acts
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD_JSON, SemanticAction::Invoke), SemanticOutcome::Ok);

        // Even when every column is packed beyond 4 cards, tree remains <= MAX_NODES & disjoint
        for col_i in 0..4u32 {
            for _ in 0..4 {
                assert_eq!(
                    handle_semantic_act(&mut doc, &mut fs, NID_COL_ADD_BASE + col_i, SemanticAction::Invoke),
                    SemanticOutcome::Ok
                );
            }
        }
        let packed = build_semantic_tree(&doc);
        packed.assert_valid(WIN_W, WIN_H);
        assert!(packed.len() <= MAX_NODES);
        let pnodes = packed.nodes();
        for (i, a) in pnodes.iter().enumerate() {
            for b in pnodes.iter().skip(i + 1) {
                assert!(a.rect.intersect(b.rect).is_empty());
            }
        }
    }

    #[test]
    fn column_scrolling_multipage_pdf_and_json_error_handling() {
        let mut doc = BoardDocument::new();
        let mut fs = MemoryFs::new();

        // Add 15 extra cards into Backlog so total = 25 (> 21 -> triggers 2-page PDF + column scroll!)
        let mut last_id = 0u32;
        for i in 0..15 {
            last_id = doc.add_card_in_column(Column::Backlog).expect("add backlog card");
            doc.set_selected_title(&alloc::format!("Overflow Task #{i}"));
        }
        assert_eq!(doc.cards.len(), 25);
        // Newly added card must be auto-scrolled into visible window
        let vis = doc.visible_ids_in_col(Column::Backlog);
        assert_eq!(vis.len(), 4);
        assert!(vis.contains(&last_id));
        assert!(doc.col_scroll[Column::Backlog.index()] > 0);

        // Scroll back up to top
        doc.scroll_column(Column::Backlog, -20);
        assert_eq!(doc.col_scroll[Column::Backlog.index()], 0);

        // Multi-page PDF export must succeed and contain /Count 2
        doc.export_pdf_to_fs(&mut fs).expect("export multipage pdf");
        let pdf = fs.read_file(DEFAULT_PDF_PATH, 512 * 1024).unwrap();
        let pdf_txt = alloc::string::String::from_utf8_lossy(&pdf);
        assert!(pdf_txt.contains("/Count 2"), "expected 2-page A4 PDF for 25 cards");

        // Malformed JSON must return clean Err without panicking
        assert!(parse_kanban_json("{bad json").is_err());
        assert!(parse_kanban_json("[]").is_err());
        assert!(parse_kanban_json("{\"board_name\":\"X\"}").is_err());

        // Reload showcase restores clean 10-card state
        doc.reload_showcase();
        assert_eq!(doc.cards.len(), 10);
        assert_eq!(doc.selected_card_id, Some(SHOWCASE_INITIAL_CARD_ID));
    }
}
