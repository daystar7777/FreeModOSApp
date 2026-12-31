//! NovelCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! long-form novel, web-fiction & screenplay writing studio (Scrivener / Ulysses style).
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
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::NovelDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{parse_xml, parse_zip, zip_find, FsBackend, MemoryFs};

    use crate::engine::{
        NovelDocument, DEFAULT_EPUB_PATH, DEFAULT_MD_PATH, DEFAULT_PDF_PATH, DEFAULT_PROJECT_PATH,
    };
    use crate::export::{build_epub_bytes, to_pdf_ascii};
    use crate::layout::{WIN_H, WIN_W};
    use crate::model::{
        scenes_mentioning_card, BibleKind, EditorTheme, SceneStatus, TextMetrics, ViewMode,
        MAX_UNDO,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_APP_CTL, NID_BIBLE_ADD_CHAR, NID_BIBLE_ADD_WORLD, NID_BIBLE_DEL, NID_BIBLE_LIST,
        NID_BIBLE_NAME, NID_BIBLE_TOGGLE_KIND, NID_BINDER_ADD, NID_BINDER_DEL, NID_BINDER_DUP,
        NID_BINDER_LIST, NID_BINDER_UP, NID_CORK_CARD_BASE, NID_CORK_DN, NID_CORK_LIST,
        NID_CORK_STATUS_BASE, NID_EDITOR_BODY, NID_EDITOR_FONT, NID_EDITOR_STATUS,
        NID_EDITOR_TITLE, NID_EXPORT_EPUB, NID_EXPORT_MD, NID_EXPORT_PDF, NID_FOCUS_MODE,
        NID_INSP_GOAL_DEC, NID_INSP_GOAL_INC, NID_INSP_GOAL_SLIDER, NID_INSP_SNAP_RESTORE,
        NID_INSP_SNAP_SAVE, NID_LOAD, NID_MODE_BASE, NID_REDO, NID_SAVE, NID_THEME_TOGGLE,
        NID_UNDO,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    fn assert_tree_strict_zero_overlap(doc: &NovelDocument) -> usize {
        let tree = build_semantic_tree(doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "overlap between node {} ('{}', {:?}) and node {} ('{}', {:?}) in mode {:?} focus={}",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect,
                    doc.mode,
                    doc.focus_mode
                );
            }
        }
        nodes.iter().filter(|n| (n.states & ST_INTERACTIVE) != 0).count()
    }

    #[test]
    fn showcase_initializes_4_chapters_6_scenes_4_cards_opening_on_scene_1_2() {
        let doc = NovelDocument::new();
        assert!(doc.title.contains("궤도의 시계공"));
        assert!(doc.title.contains("The Orbital Clockmaker"));
        assert_eq!(doc.chapters.len(), 4);
        assert_eq!(doc.scenes.len(), 6);
        assert_eq!(doc.cards.len(), 4);
        assert_eq!(doc.mode, ViewMode::Editor);
        assert!(!doc.focus_mode);

        let active = doc.active_scene().expect("active scene 1.2 must exist");
        assert_eq!(active.id, 2);
        assert!(active.title.contains("1.2"));
        assert!(active.title.contains("멈춘 회중시계"));
        assert_eq!(active.status, SceneStatus::Draft);
        assert!(!active.snapshots.is_empty());

        let m = doc.metrics();
        assert_eq!(m.chapter_count, 4);
        assert_eq!(m.scene_count, 6);
        assert!(m.total.chars_with_spaces > 1500);
        assert!(m.total.chars_no_spaces > 1100);
        assert!(m.total.chars_with_spaces > m.total.chars_no_spaces);
        assert!(m.total.wongoji_tenths >= 75); // >= 7.5매
        assert!(m.total.words >= 250);
        assert!(m.total.reading_minutes >= 2);
        assert!(m.goal_bar_pct > 0 && m.goal_bar_pct <= 100);
    }

    #[test]
    fn korean_char_counts_and_200_char_wongoji_metrics_exact_integer() {
        // Exact boundary checks for Korean/bilingual text
        let sample = "궤도의 시계공\n멈춘 회중시계";
        // Chars excluding '\n': '궤','도','의',' ','시','계','공' (7) + '멈','춘',' ','회','중','시','계' (7) = 14
        // Chars excluding all whitespace: 12
        // Words (split_whitespace): 4
        let m = TextMetrics::from_text(sample);
        assert_eq!(m.chars_with_spaces, 14);
        assert_eq!(m.chars_no_spaces, 12);
        assert_eq!(m.words, 4);
        assert_eq!(m.wongoji_sheets, 1); // ceil(14/200) = 1
        assert_eq!(m.wongoji_tenths, 1); // (14*10 + 100)/200 = 1 -> 0.1매
        assert_eq!(m.format_wongoji(), "0.1매");
        assert_eq!(m.reading_minutes, 1);

        // Exactly 200 Korean chars -> 1.0매, 1 sheet
        let exact_200 = "가".repeat(200);
        let m200 = TextMetrics::from_text(&exact_200);
        assert_eq!(m200.chars_with_spaces, 200);
        assert_eq!(m200.chars_no_spaces, 200);
        assert_eq!(m200.wongoji_tenths, 10);
        assert_eq!(m200.wongoji_sheets, 1);
        assert_eq!(m200.format_wongoji(), "1.0매");

        // 500 chars -> 2.5매, 3 full sheets
        let exact_500 = "한글 ".repeat(166) + "ab"; // 498 + 2 = 500
        let m500 = TextMetrics::from_text(&exact_500);
        assert_eq!(m500.chars_with_spaces, 500);
        assert_eq!(m500.chars_no_spaces, 334);
        assert_eq!(m500.wongoji_tenths, 25);
        assert_eq!(m500.wongoji_sheets, 3);
        assert_eq!(m500.format_wongoji(), "2.5매");

        // Empty text -> all zeros
        let empty = TextMetrics::from_text("");
        assert_eq!(empty.chars_with_spaces, 0);
        assert_eq!(empty.chars_no_spaces, 0);
        assert_eq!(empty.wongoji_tenths, 0);
        assert_eq!(empty.wongoji_sheets, 0);
        assert_eq!(empty.reading_minutes, 0);
    }

    #[test]
    fn corkboard_reorder_scene_crud_status_cycle_and_snapshots() {
        let mut doc = NovelDocument::new();
        doc.set_mode(ViewMode::Corkboard);
        assert_eq!(doc.active_scene_index(), Some(1)); // Scene 1.2

        // Reorder Scene 1.2 up to index 0
        assert!(doc.move_active_scene_up());
        assert_eq!(doc.scenes[0].id, 2);
        assert_eq!(doc.scenes[1].id, 1);

        // Move back down
        assert!(doc.move_active_scene_down());
        assert_eq!(doc.scenes[1].id, 2);

        // Cycle status: Draft -> Revised -> Final -> Outline -> Draft
        assert_eq!(doc.cycle_active_scene_status(), Some(SceneStatus::Revised));
        assert_eq!(doc.cycle_active_scene_status(), Some(SceneStatus::Final));
        assert_eq!(doc.cycle_active_scene_status(), Some(SceneStatus::Outline));
        assert_eq!(doc.cycle_active_scene_status(), Some(SceneStatus::Draft));

        // Snapshot backup & restore
        let orig_body = doc.active_scene().unwrap().body.clone();
        assert!(doc.take_scene_snapshot());
        doc.active_scene_mut().unwrap().body = String::from("임시 수정 텍스트 / Temporary rewrite");
        assert_ne!(doc.active_scene().unwrap().body, orig_body);
        assert!(doc.restore_latest_snapshot());
        assert_eq!(doc.active_scene().unwrap().body, orig_body);

        // Add, Duplicate, Delete
        let added = doc.add_scene();
        assert_eq!(doc.scenes.len(), 7);
        assert_eq!(doc.active_scene_id, added);
        let dup = doc.duplicate_active_scene().unwrap();
        assert_eq!(doc.scenes.len(), 8);
        assert_eq!(doc.active_scene_id, dup);
        assert!(doc.delete_active_scene());
        assert_eq!(doc.scenes.len(), 7);
    }

    #[test]
    fn story_bible_crud_and_cross_scene_mentions() {
        let mut doc = NovelDocument::new();
        doc.set_mode(ViewMode::StoryBible);
        assert_eq!(doc.cards.len(), 4);

        // Minjae appears across multiple scenes
        let minjae = doc.active_card().unwrap();
        let hits = scenes_mentioning_card(&doc.scenes, minjae);
        assert!(hits.len() >= 4, "Minjae should appear in >= 4 scenes, got {}", hits.len());

        // Add Character & World cards
        let cid = doc.add_bible_card(BibleKind::Character);
        assert_eq!(doc.cards.len(), 5);
        assert_eq!(doc.active_card_id, cid);
        assert_eq!(doc.toggle_active_card_kind(), Some(BibleKind::World));

        let wid = doc.add_bible_card(BibleKind::World);
        assert_eq!(doc.cards.len(), 6);
        assert_eq!(doc.active_card_id, wid);

        // Move up, duplicate, delete
        assert!(doc.move_active_card_up());
        assert_eq!(doc.cards[4].id, wid);
        let dup_id = doc.duplicate_active_card().unwrap();
        assert_eq!(doc.cards.len(), 7);
        assert_eq!(doc.active_card_id, dup_id);
        assert!(doc.delete_active_card());
        assert_eq!(doc.cards.len(), 6);
    }

    #[test]
    fn focus_mode_paper_theme_daily_goal_and_24_level_undo_redo() {
        let mut doc = NovelDocument::new();
        assert!(!doc.focus_mode);
        doc.toggle_focus_mode();
        assert!(doc.focus_mode);
        assert_eq!(doc.mode, ViewMode::Editor);
        doc.toggle_focus_mode();
        assert!(!doc.focus_mode);

        assert_eq!(doc.editor_theme, EditorTheme::DarkGlass);
        doc.toggle_editor_theme();
        assert_eq!(doc.editor_theme, EditorTheme::WarmPaper);

        // Daily goal +/- 500
        let start_goal = doc.daily_goal;
        doc.inc_daily_goal();
        assert_eq!(doc.daily_goal, start_goal + 500);
        doc.dec_daily_goal();
        assert_eq!(doc.daily_goal, start_goal);

        // 24-level undo cap & redo symmetry
        for _ in 0..(MAX_UNDO + 6) {
            doc.inc_daily_goal();
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO);
        let top_goal = doc.daily_goal;
        for _ in 0..5 {
            assert!(doc.undo());
        }
        assert_eq!(doc.daily_goal, top_goal - 2500);
        for _ in 0..5 {
            assert!(doc.redo());
        }
        assert_eq!(doc.daily_goal, top_goal);
    }

    #[test]
    fn epub3_zip_compliance_bookread_ready_with_uncompressed_first_mimetype() {
        let mut doc = NovelDocument::new();
        let mut fs = MemoryFs::new();
        let written = doc.export_epub_to_fs(&mut fs).expect("EPUB export must succeed");
        assert!(written > 1024);

        let epub = fs.read_file(DEFAULT_EPUB_PATH, 4 * 1024 * 1024).unwrap();
        // Verify raw ZIP local file header #0 is `mimetype` with method=0 (STORE) and exact payload!
        assert_eq!(&epub[0..4], b"PK\x03\x04");
        let method0 = u16::from_le_bytes([epub[8], epub[9]]);
        let name_len0 = u16::from_le_bytes([epub[26], epub[27]]) as usize;
        let extra_len0 = u16::from_le_bytes([epub[28], epub[29]]) as usize;
        assert_eq!(method0, 0, "EPUB 3 requires `mimetype` stored uncompressed (method 0)");
        assert_eq!(&epub[30..30 + name_len0], b"mimetype");
        let data0_start = 30 + name_len0 + extra_len0;
        assert_eq!(&epub[data0_start..data0_start + 20], b"application/epub+zip");

        // Parse via `studio_io::parse_zip` and validate every EPUB 3 core file & XML DOM
        let entries = parse_zip(&epub).expect("EPUB ZIP must parse cleanly");
        assert_eq!(entries[0].name, "mimetype");
        assert_eq!(zip_find(&entries, "mimetype").unwrap(), b"application/epub+zip");

        let container_xml = core::str::from_utf8(zip_find(&entries, "META-INF/container.xml").unwrap()).unwrap();
        let container_dom = parse_xml(container_xml).expect("container.xml must be valid XML");
        assert_eq!(container_dom.local(), "container");
        assert!(container_xml.contains("OEBPS/content.opf"));

        let opf_xml = core::str::from_utf8(zip_find(&entries, "OEBPS/content.opf").unwrap()).unwrap();
        let opf_dom = parse_xml(opf_xml).expect("content.opf must be valid XML");
        assert_eq!(opf_dom.local(), "package");
        assert_eq!(opf_dom.attr("version"), Some("3.0"));
        assert!(opf_xml.contains("궤도의 시계공"));
        assert!(opf_xml.contains("ch1.xhtml"));
        assert!(opf_xml.contains("ch4.xhtml"));

        let nav_xml = core::str::from_utf8(zip_find(&entries, "OEBPS/nav.xhtml").unwrap()).unwrap();
        let nav_dom = parse_xml(nav_xml).expect("nav.xhtml must be valid XHTML");
        assert_eq!(nav_dom.local(), "html");
        assert!(nav_xml.contains("ch1.xhtml"));

        let ch1_xml = core::str::from_utf8(zip_find(&entries, "OEBPS/ch1.xhtml").unwrap()).unwrap();
        let ch1_dom = parse_xml(ch1_xml).expect("ch1.xhtml must be valid XHTML");
        assert_eq!(ch1_dom.local(), "html");
        assert!(ch1_xml.contains("1.1 침묵의 궤도"));
        assert!(ch1_xml.contains("1.2 멈춘 회중시계"));
        assert!(ch1_xml.contains("황동 회중시계"));

        // Direct bytes build matches saved bytes
        assert_eq!(build_epub_bytes(&doc), epub);
    }

    #[test]
    fn markdown_pdf_and_novel_json_roundtrip_via_memory_fs() {
        let mut doc = NovelDocument::new();
        let mut fs = MemoryFs::new();

        // Markdown export
        doc.export_markdown_to_fs(&mut fs).expect("MD export");
        let md_bytes = fs.read_file(DEFAULT_MD_PATH, 2 * 1024 * 1024).unwrap();
        let md = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md.starts_with("# 궤도의 시계공"));
        assert!(md.contains("200자 원고지"));
        assert!(md.contains("## Story Bible"));
        assert!(md.contains("한민재"));

        // Print-ready A4 PDF 1.4 export (with Hangul Romanization -> zero '?' garbage!)
        doc.export_pdf_to_fs(&mut fs).expect("PDF export");
        let pdf_bytes = fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        assert!(pdf_bytes.len() > 2000);
        let rom = to_pdf_ascii("궤도의 시계공 / The Orbital Clockmaker");
        assert!(rom.is_ascii());
        assert!(!rom.contains('?'));
        assert!(rom.contains("The Orbital Clockmaker"));

        // Lossless `.novel.json` round-trip
        doc.active_scene_mut().unwrap().body.push_str("\n\"따옴표\" & \\역슬래시\\ 테스트!");
        doc.daily_goal = 3500;
        doc.editor_theme = EditorTheme::WarmPaper;
        let orig_scenes = doc.scenes.clone();
        let orig_cards = doc.cards.clone();
        let orig_chapters = doc.chapters.clone();
        doc.save_project_to_fs(&mut fs).expect("JSON save");

        // Mutate document, then load back from MemoryFs
        let mut fresh = NovelDocument::new();
        fresh.delete_active_scene();
        fresh.daily_goal = 1000;
        fresh.load_project_from_fs(&fs).expect("JSON load");
        assert_eq!(fresh.scenes, orig_scenes);
        assert_eq!(fresh.cards, orig_cards);
        assert_eq!(fresh.chapters, orig_chapters);
        assert_eq!(fresh.daily_goal, 3500);
        assert_eq!(fresh.editor_theme, EditorTheme::WarmPaper);
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 1024 * 1024).is_ok());
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_action_dispatch() {
        let mut doc = NovelDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Default Editor Normal mode: 35..=80 interactive controls, <= 96 total, strict zero overlap
        let editor_interactive = assert_tree_strict_zero_overlap(&doc);
        assert!(
            (35..=80).contains(&editor_interactive),
            "Editor mode interactive node count {editor_interactive} must be in 35..=80"
        );
        let total_editor_nodes = build_semantic_tree(&doc).len();
        assert!(total_editor_nodes <= 96);

        // 2. Focus Mode: strict zero overlap
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FOCUS_MODE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.focus_mode);
        assert_tree_strict_zero_overlap(&doc);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_FOCUS_MODE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.focus_mode);

        // 3. Editor actions: edit title & body, cycle status, snapshot/restore, theme, goal, undo/redo
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EDITOR_TITLE,
                SemanticAction::SetValue("1.2 황동 시계의 비밀")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_scene().unwrap().title, "1.2 황동 시계의 비밀");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_SNAP_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_EDITOR_BODY,
                SemanticAction::SetValue("새로운 원고 본문 테스트")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_scene().unwrap().body, "새로운 원고 본문 테스트");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_SNAP_RESTORE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.active_scene().unwrap().body.contains("황동 회중시계"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDITOR_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_THEME_TOGGLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.editor_theme, EditorTheme::WarmPaper);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_GOAL_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_GOAL_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Binder CRUD & Undo/Redo
        let before_n = doc.scenes.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BINDER_ADD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.scenes.len(), before_n + 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BINDER_DUP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BINDER_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BINDER_DEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Publishing exports + save/load via semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_EPUB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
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
        assert!(fs.read_file(DEFAULT_EPUB_PATH, 1024 * 1024).is_ok());

        // 4. Corkboard Mode: strict zero overlap + card selection/status/reorder
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, ViewMode::Corkboard);
        let cork_interactive = assert_tree_strict_zero_overlap(&doc);
        assert!(cork_interactive >= 30);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CORK_CARD_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CORK_STATUS_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CORK_DN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // 5. Story Bible Mode: strict zero overlap + CRUD + edit
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, ViewMode::StoryBible);
        assert_tree_strict_zero_overlap(&doc);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BIBLE_ADD_CHAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_BIBLE_NAME,
                SemanticAction::SetValue("반스 소장 (Director Vance)")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BIBLE_TOGGLE_KIND, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BIBLE_ADD_WORLD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BIBLE_DEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Verify fingerprint changes after state transition
        let fp1 = build_semantic_tree(&doc).fingerprint();
        let _ = handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE, SemanticAction::Invoke);
        let fp2 = build_semantic_tree(&doc).fingerprint();
        assert_ne!(fp1, fp2);

        // Silence unused import warning if Vec unused
        let _: Vec<String> = Vec::new();
    }

    #[test]
    fn hit_ui_resolves_every_interactive_semantic_node_across_all_modes() {
        let mut doc = NovelDocument::new();
        let modes = [
            (ViewMode::Editor, false),
            (ViewMode::Editor, true),
            (ViewMode::Corkboard, false),
            (ViewMode::StoryBible, false),
        ];
        for (mode, focus) in modes {
            doc.mode = mode;
            doc.focus_mode = focus;
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
            for node in tree.nodes() {
                if (node.states & ST_INTERACTIVE) != 0
                    && node.id != NID_APP_CTL
                    && node.role != Role::ScrollArea
                {
                    let cx = (node.rect.left + node.rect.right) / 2;
                    let cy = (node.rect.top + node.rect.bottom) / 2;
                    assert!(
                        crate::layout::hit_ui(cx, cy, &doc).is_some(),
                        "hit_ui missed interactive node {} ('{}') at ({cx},{cy}) in {:?} focus={}",
                        node.id,
                        node.label,
                        mode,
                        focus
                    );
                }
            }
        }
    }

    #[test]
    fn epub_escapes_xml_special_chars_and_renders_scene_breaks_as_hr() {
        let mut doc = NovelDocument::new();
        doc.active_scene_mut().unwrap().body =
            String::from("A < B & \"quoted\" > C\n\n***\n\n다음 문단 <한글>");
        let epub = build_epub_bytes(&doc);
        let entries = parse_zip(&epub).expect("valid ZIP");
        let ch1 = core::str::from_utf8(zip_find(&entries, "OEBPS/ch1.xhtml").unwrap()).unwrap();
        let dom = parse_xml(ch1).expect("escaped XHTML must parse cleanly");
        assert_eq!(dom.local(), "html");
        assert!(ch1.contains("A &lt; B &amp; &quot;quoted&quot; &gt; C"));
        assert!(ch1.contains("<hr/>"));
        assert!(ch1.contains("다음 문단 &lt;한글&gt;"));
    }

    #[test]
    fn project_json_parser_handles_unicode_escapes_and_rejects_corrupt_input() {
        assert!(crate::export::parse_project_json("not json").is_err());
        assert!(crate::export::parse_project_json("{\"scenes\": []}").is_err());

        let sample = r#"{
            "title": "Test \uAC00\uB098",
            "author": "Author",
            "genre": "SF",
            "daily_goal": 2000,
            "editor_theme": "paper",
            "active_scene_id": 1,
            "active_card_id": 1,
            "chapters": [{"number": 1, "title": "Ch 1"}],
            "scenes": [{"id": 1, "chapter": 1, "title": "S1", "status": "final", "synopsis": "syn", "notes": "n", "body": "Line 1\nLine 2\t\"ok\"\\end", "snapshots": []}],
            "cards": [{"id": 1, "kind": "world", "name": "Ring", "role": "Station", "traits": "Big", "notes": "Lore"}]
        }"#;
        let parsed = crate::export::parse_project_json(sample).expect("valid JSON");
        assert_eq!(parsed.title, "Test 가나");
        assert_eq!(parsed.editor_theme, EditorTheme::WarmPaper);
        assert_eq!(parsed.scenes[0].status, SceneStatus::Final);
        assert_eq!(parsed.scenes[0].body, "Line 1\nLine 2\t\"ok\"\\end");
        assert_eq!(parsed.cards[0].kind, BibleKind::World);
    }

    #[test]
    fn default_semantic_node_counts_verified() {
        let doc = NovelDocument::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(tree.len(), 50);
        assert_eq!(interactive, 48);
    }

    #[test]
    fn semantic_v3_commands_setvalue_fallback_scroll_adjust_and_logger() {
        let mut doc = NovelDocument::new();
        let mut fs = MemoryFs::new();
        assert_eq!(doc.sem_log.last().unwrap().verb, "app.start");

        // All 8 SemanticAction variants + NID_APP_CTL Command & SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("mode corkboard")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, ViewMode::Corkboard);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("mode editor")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, ViewMode::Editor);

        // Focus, theme, font, goal commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("focus on")),
            SemanticOutcome::Ok
        );
        assert!(doc.focus_mode);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("focus off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.focus_mode);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("theme paper")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.editor_theme, EditorTheme::WarmPaper);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("font 16")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.editor_font_px, 16);

        // Adjust & SetValue on sliders (Daily Goal + Editor Font)
        let goal_before = doc.daily_goal;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_GOAL_SLIDER, SemanticAction::Adjust("+1000")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.daily_goal, goal_before + 1000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INSP_GOAL_SLIDER, SemanticAction::SetValue("=2000")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.daily_goal, 2000);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDITOR_FONT, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.editor_font_px, 14);

        // Scroll actions on Document and ScrollAreas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDITOR_BODY, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.editor_scroll_lines > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDITOR_BODY, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.editor_scroll_lines, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BINDER_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CORK_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BIBLE_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );

        // Scene, chapter, snapshot, bible, export, wordcount, help, schema, status commands
        for cmd in [
            "scene.add title=\"1.3 새벽의 궤도\" chapter=2",
            "scene.status revised",
            "scene.title 1.3 새벽의 정거장",
            "scene.body 첫 번째 문단입니다.",
            "scene.append 두 번째 문단 추가.",
            "scene.synopsis 새벽 궤도 시놉시스",
            "scene.notes 작가 메모 테스트",
            "scene.break",
            "chapter.set 3",
            "chapter.rename num=3 title=\"제3장 궤도\"",
            "snapshot.save",
            "snapshot.restore",
            "scene.move up",
            "scene.move down",
            "scene.dup",
            "scene.delete",
            "scene.select prev",
            "scene.select next",
            "scene.open 1",
            "goal +500",
            "scroll editor down",
            "scroll binder top",
            "bible.add character name=\"세라\"",
            "bible.edit role=\"항법사\" traits=\"침착함\" notes=\"궤도 전문가\"",
            "bible.kind world",
            "bible.select 1",
            "bible.delete",
            "undo",
            "redo",
            "save",
            "load",
            "export epub",
            "export md",
            "export pdf",
            "wordcount",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        assert!(doc.status.contains("Editor"));
        assert!(fs.read_file(DEFAULT_EPUB_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_MD_PATH, 1024 * 1024).is_ok());
        assert!(fs.read_file(DEFAULT_PDF_PATH, 4 * 1024 * 1024).is_ok());

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus", "mode vr", "export docx", "goal nope", "chapter.set 99"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        // dispatch_action_logged bridges SetValue fallback -> Command & logs bounded/redacted
        let tree = build_semantic_tree(&doc);
        let mut dispatch_log = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("novelcraft"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("wordcount")),
            &mut dispatch_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let dom_log = core::mem::replace(&mut doc.sem_log, dispatch_log);
        merge_semantic_log(&mut doc.sem_log, &dom_log);
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = NovelDocument::new();
        let js = schema_json(&doc);
        assert!(
            js.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            js.len()
        );
        assert!(js.contains("\"app_id\":\"novelcraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                js.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, js,
            "checked-in semantic.schema.json must match schema_json(&NovelDocument::new())"
        );
    }
}
