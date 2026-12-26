//! NovelCraft — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Strictly bounded (`<= 96` nodes, 35–80 interactive controls in default Editor view),
//! unique non-zero IDs, strictly in-bounds and non-overlapping `Rect`s across every mode.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{NovelDocument, MAX_BIBLE_VISIBLE, MAX_BINDER_VISIBLE, MAX_CORKBOARD_PER_PAGE};
use crate::layout::{self, MAX_MENTION_CHIPS, STATUS_RECT};
use crate::model::{
    format_commas, scenes_mentioning_card, BibleKind, FocusField, TextMetrics, ViewMode,
};

// Stable unique non-zero semantic node IDs
pub const NID_MODE_BASE: u32 = 10; // 10..=12 (Editor, Corkboard, Story Bible)
pub const NID_FOCUS_MODE: u32 = 13;
pub const NID_THEME_TOGGLE: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_SNAPSHOT: u32 = 17;
pub const NID_SAVE: u32 = 18;
pub const NID_LOAD: u32 = 19;
pub const NID_EXPORT_EPUB: u32 = 20;
pub const NID_EXPORT_MD: u32 = 21;
pub const NID_EXPORT_PDF: u32 = 22;
pub const NID_RELOAD_DEMO: u32 = 23;

// Editor Binder (30..=45)
pub const NID_BINDER_SCENE_BASE: u32 = 30; // 30..=37 (up to 8 visible)
pub const NID_BINDER_ADD: u32 = 38;
pub const NID_BINDER_DUP: u32 = 39;
pub const NID_BINDER_UP: u32 = 40;
pub const NID_BINDER_DN: u32 = 41;
pub const NID_BINDER_DEL: u32 = 42;
pub const NID_BINDER_STATUS: u32 = 43;
pub const NID_BINDER_SCROLL_UP: u32 = 44;
pub const NID_BINDER_SCROLL_DN: u32 = 45;

// Editor Center Sheet (50..=58)
pub const NID_EDITOR_TITLE: u32 = 50;
pub const NID_EDITOR_STATUS: u32 = 51;
pub const NID_EDITOR_BODY: u32 = 52;
pub const NID_EDITOR_PREV: u32 = 53;
pub const NID_EDITOR_NEXT: u32 = 54;
pub const NID_EDITOR_BREAK: u32 = 55;
pub const NID_EDITOR_FONT: u32 = 56;
pub const NID_EDITOR_SCROLL_UP: u32 = 57;
pub const NID_EDITOR_SCROLL_DN: u32 = 58;

// Editor Right Inspector (60..=68)
pub const NID_INSP_SYNOPSIS: u32 = 60;
pub const NID_INSP_NOTES: u32 = 61;
pub const NID_INSP_CH_PREV: u32 = 62;
pub const NID_INSP_CH_NEXT: u32 = 63;
pub const NID_INSP_SNAP_SAVE: u32 = 64;
pub const NID_INSP_SNAP_RESTORE: u32 = 65;
pub const NID_INSP_GOAL_DEC: u32 = 66;
pub const NID_INSP_GOAL_INC: u32 = 67;
pub const NID_METRICS: u32 = 68;

// Corkboard Mode (70..=90)
pub const NID_CORK_ADD: u32 = 70;
pub const NID_CORK_DUP: u32 = 71;
pub const NID_CORK_UP: u32 = 72;
pub const NID_CORK_DN: u32 = 73;
pub const NID_CORK_STATUS: u32 = 74;
pub const NID_CORK_OPEN: u32 = 75;
pub const NID_CORK_DEL: u32 = 76;
pub const NID_CORK_PREV_PAGE: u32 = 77;
pub const NID_CORK_NEXT_PAGE: u32 = 78;
pub const NID_CORK_CARD_BASE: u32 = 80; // 80..=85
pub const NID_CORK_STATUS_BASE: u32 = 86; // 86..=91

// Story Bible Mode (100..=125)
pub const NID_BIBLE_ROW_BASE: u32 = 100; // 100..=107
pub const NID_BIBLE_ADD_CHAR: u32 = 108;
pub const NID_BIBLE_ADD_WORLD: u32 = 109;
pub const NID_BIBLE_DUP: u32 = 110;
pub const NID_BIBLE_UP: u32 = 111;
pub const NID_BIBLE_DN: u32 = 112;
pub const NID_BIBLE_DEL: u32 = 113;
pub const NID_BIBLE_TOGGLE_KIND: u32 = 114;
pub const NID_BIBLE_NAME: u32 = 115;
pub const NID_BIBLE_ROLE: u32 = 116;
pub const NID_BIBLE_TRAITS: u32 = 117;
pub const NID_BIBLE_NOTES: u32 = 118;
pub const NID_BIBLE_MENTION_BASE: u32 = 120; // 120..=125

pub const NID_STATUS: u32 = 130;

/// Build the deterministic, zero-overlap, bounded (`<= 96` nodes) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &NovelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let m = doc.metrics();

    // 1. Top Toolbar (14 interactive controls, always visible)
    for (i, vm) in ViewMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Mode: {}", vm.label());
        tree.tab(
            NID_MODE_BASE + i as u32,
            layout::mode_tab_rect(i),
            &lbl,
            doc.mode == vm,
            false,
        );
    }
    tree.checkbox(
        NID_FOCUS_MODE,
        layout::focus_btn_rect(),
        "Focus Mode (Distraction-Free)",
        doc.focus_mode,
        true,
    );
    let theme_lbl = format!("Editor Surface Theme ({})", doc.editor_theme.button_label());
    tree.button(
        NID_THEME_TOGGLE,
        layout::theme_btn_rect(),
        &theme_lbl,
        true,
        false,
    );
    tree.button(NID_UNDO, layout::undo_btn_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_btn_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_SNAPSHOT, layout::snap_btn_rect(), "Save Scene Snapshot Backup", true, false);

    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.novel.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.novel.json)", true, false);
    tree.button(NID_EXPORT_EPUB, layout::epub_btn_rect(), "Export EPUB 3 E-Book (/home/novel.epub)", true, false);
    tree.button(NID_EXPORT_MD, layout::md_btn_rect(), "Export Compiled Markdown (/home/manuscript.md)", true, false);
    tree.button(NID_EXPORT_PDF, layout::pdf_btn_rect(), "Export Print A4 PDF (/home/manuscript.pdf)", true, false);
    tree.button(NID_RELOAD_DEMO, layout::demo_btn_rect(), "Reload Showcase Novella", true, false);

    // 2. Mode-Specific Workspace Nodes
    match doc.mode {
        ViewMode::Editor => {
            if !doc.focus_mode {
                // Left Binder
                let (b_start, b_end) = doc.visible_binder_range();
                for (slot, sc) in doc.scenes[b_start..b_end].iter().enumerate() {
                    let sm = TextMetrics::from_text(&sc.body);
                    let lbl = format!("Scene: {}", sc.title);
                    let val = format!("Ch.{} | {} | {}자", sc.chapter, sc.status.label(), sm.chars_with_spaces);
                    tree.list_item(
                        NID_BINDER_SCENE_BASE + slot as u32,
                        layout::binder_scene_rect(slot),
                        &lbl,
                        &val,
                        sc.id == doc.active_scene_id,
                    );
                }
                tree.button(NID_BINDER_ADD, layout::binder_add_rect(), "Add New Scene", true, false);
                tree.button(NID_BINDER_DUP, layout::binder_dup_rect(), "Duplicate Scene", true, false);
                tree.button(
                    NID_BINDER_UP,
                    layout::binder_up_rect(),
                    "Move Scene Up",
                    doc.active_scene_index().unwrap_or(0) > 0,
                    false,
                );
                tree.button(
                    NID_BINDER_DN,
                    layout::binder_dn_rect(),
                    "Move Scene Down",
                    doc.active_scene_index().map(|i| i + 1 < doc.scenes.len()).unwrap_or(false),
                    false,
                );
                tree.button(
                    NID_BINDER_DEL,
                    layout::binder_del_rect(),
                    "Delete Active Scene",
                    doc.scenes.len() > 1,
                    false,
                );
                tree.button(NID_BINDER_STATUS, layout::binder_status_rect(), "Cycle Scene Status", true, false);
                tree.button(
                    NID_BINDER_SCROLL_UP,
                    layout::binder_scroll_up_rect(),
                    "Scroll Binder Up",
                    doc.binder_scroll > 0,
                    false,
                );
                tree.button(
                    NID_BINDER_SCROLL_DN,
                    layout::binder_scroll_dn_rect(),
                    "Scroll Binder Down",
                    b_end < doc.scenes.len(),
                    false,
                );
            }

            // Center Manuscript Sheet
            let fm = doc.focus_mode;
            let (title, status_lbl, body_preview) = match doc.active_scene() {
                Some(sc) => (sc.title.as_str(), sc.status.label(), sc.body.as_str()),
                None => ("", "Draft", ""),
            };
            tree.textbox(
                NID_EDITOR_TITLE,
                layout::editor_title_rect(fm),
                "Scene Title",
                title,
                doc.focus == FocusField::SceneTitle,
            );
            let st_btn_lbl = format!("Scene Status: {status_lbl}");
            tree.button(NID_EDITOR_STATUS, layout::editor_status_rect(fm), &st_btn_lbl, true, false);
            tree.document(
                NID_EDITOR_BODY,
                layout::editor_body_rect(fm),
                "Manuscript Editor",
                body_preview,
                doc.focus == FocusField::SceneBody,
            );
            tree.button(
                NID_EDITOR_PREV,
                layout::editor_prev_scene_rect(fm),
                "Previous Scene",
                doc.active_scene_index().unwrap_or(0) > 0,
                false,
            );
            tree.button(
                NID_EDITOR_NEXT,
                layout::editor_next_scene_rect(fm),
                "Next Scene",
                doc.active_scene_index().map(|i| i + 1 < doc.scenes.len()).unwrap_or(false),
                false,
            );
            tree.button(
                NID_EDITOR_BREAK,
                layout::editor_break_rect(fm),
                "Insert Scene Break (***)",
                true,
                false,
            );
            let font_lbl = format!("Editor Font Size ({}px)", doc.editor_font_px);
            tree.button(NID_EDITOR_FONT, layout::editor_font_rect(fm), &font_lbl, true, false);
            tree.button(
                NID_EDITOR_SCROLL_UP,
                layout::editor_scroll_up_rect(fm),
                "Scroll Manuscript Up",
                doc.editor_scroll_lines > 0,
                false,
            );
            tree.button(
                NID_EDITOR_SCROLL_DN,
                layout::editor_scroll_dn_rect(fm),
                "Scroll Manuscript Down",
                true,
                false,
            );

            // Right Inspector
            if !doc.focus_mode {
                let (synopsis, notes, snap_count) = match doc.active_scene() {
                    Some(sc) => (sc.synopsis.as_str(), sc.notes.as_str(), sc.snapshots.len()),
                    None => ("", "", 0),
                };
                tree.textbox(
                    NID_INSP_SYNOPSIS,
                    layout::insp_synopsis_rect(),
                    "Scene Synopsis",
                    synopsis,
                    doc.focus == FocusField::Synopsis,
                );
                tree.textbox(
                    NID_INSP_NOTES,
                    layout::insp_notes_rect(),
                    "Author Notes",
                    notes,
                    doc.focus == FocusField::AuthorNotes,
                );
                tree.button(NID_INSP_CH_PREV, layout::insp_ch_prev_rect(), "Assign Previous Chapter", true, false);
                tree.button(NID_INSP_CH_NEXT, layout::insp_ch_next_rect(), "Assign Next Chapter", true, false);
                tree.button(
                    NID_INSP_SNAP_SAVE,
                    layout::insp_snap_save_rect(),
                    "Take Scene Snapshot",
                    true,
                    false,
                );
                tree.button(
                    NID_INSP_SNAP_RESTORE,
                    layout::insp_snap_restore_rect(),
                    "Restore Latest Snapshot",
                    snap_count > 0,
                    false,
                );
                tree.button(
                    NID_INSP_GOAL_DEC,
                    layout::insp_goal_dec_rect(),
                    "Decrease Daily Goal (-500)",
                    true,
                    false,
                );
                tree.button(
                    NID_INSP_GOAL_INC,
                    layout::insp_goal_inc_rect(),
                    "Increase Daily Goal (+500)",
                    true,
                    false,
                );
                let metrics_val = format!(
                    "{}자(제외{}) | 원고지 {} | {}w | {}m | Goal {}%",
                    format_commas(m.total.chars_with_spaces),
                    format_commas(m.total.chars_no_spaces),
                    m.total.format_wongoji(),
                    m.total.words,
                    m.total.reading_minutes,
                    m.goal_pct
                );
                tree.label_val(NID_METRICS, layout::insp_metrics_rect(), "Writer Metrics", &metrics_val);
            }
        }
        ViewMode::Corkboard => {
            tree.button(NID_CORK_ADD, layout::cork_add_rect(), "Add Scene Card", true, false);
            tree.button(NID_CORK_DUP, layout::cork_dup_rect(), "Duplicate Scene Card", true, false);
            tree.button(
                NID_CORK_UP,
                layout::cork_up_rect(),
                "Reorder Scene Earlier",
                doc.active_scene_index().unwrap_or(0) > 0,
                false,
            );
            tree.button(
                NID_CORK_DN,
                layout::cork_dn_rect(),
                "Reorder Scene Later",
                doc.active_scene_index().map(|i| i + 1 < doc.scenes.len()).unwrap_or(false),
                false,
            );
            tree.button(NID_CORK_STATUS, layout::cork_status_rect(), "Cycle Selected Status", true, false);
            tree.button(NID_CORK_OPEN, layout::cork_open_rect(), "Open Selected in Editor", true, false);
            tree.button(
                NID_CORK_DEL,
                layout::cork_del_rect(),
                "Delete Selected Scene",
                doc.scenes.len() > 1,
                false,
            );
            tree.button(
                NID_CORK_PREV_PAGE,
                layout::cork_prev_page_rect(),
                "Previous Corkboard Page",
                doc.corkboard_page > 0,
                false,
            );
            tree.button(
                NID_CORK_NEXT_PAGE,
                layout::cork_next_page_rect(),
                "Next Corkboard Page",
                doc.corkboard_page + 1 < doc.corkboard_total_pages(),
                false,
            );

            let (c_start, c_end) = doc.visible_corkboard_range();
            for (slot, sc) in doc.scenes[c_start..c_end].iter().enumerate() {
                let sm = TextMetrics::from_text(&sc.body);
                let st_lbl = format!("Cycle Status for {} ({})", sc.title, sc.status.label());
                tree.button(
                    NID_CORK_STATUS_BASE + slot as u32,
                    layout::cork_card_status_rect(slot),
                    &st_lbl,
                    true,
                    false,
                );
                let card_lbl = format!("Card: {}", sc.title);
                let card_val = format!(
                    "Ch.{} | {}자 {} | {}",
                    sc.chapter,
                    sm.chars_with_spaces,
                    sm.format_wongoji(),
                    sc.synopsis
                );
                tree.list_item(
                    NID_CORK_CARD_BASE + slot as u32,
                    layout::cork_card_body_rect(slot),
                    &card_lbl,
                    &card_val,
                    sc.id == doc.active_scene_id,
                );
            }
        }
        ViewMode::StoryBible => {
            let (s_start, s_end) = doc.visible_bible_range();
            for (slot, card) in doc.cards[s_start..s_end].iter().enumerate() {
                let lbl = format!("{}: {}", card.kind.label(), card.name);
                tree.list_item(
                    NID_BIBLE_ROW_BASE + slot as u32,
                    layout::bible_card_row_rect(slot),
                    &lbl,
                    &card.role,
                    card.id == doc.active_card_id,
                );
            }
            tree.button(NID_BIBLE_ADD_CHAR, layout::bible_add_char_rect(), "Add Character Card", true, false);
            tree.button(NID_BIBLE_ADD_WORLD, layout::bible_add_world_rect(), "Add Worldbuilding Card", true, false);
            tree.button(NID_BIBLE_DUP, layout::bible_dup_rect(), "Duplicate Dossier Card", true, false);
            tree.button(
                NID_BIBLE_UP,
                layout::bible_up_rect(),
                "Move Dossier Up",
                doc.active_card_index().unwrap_or(0) > 0,
                false,
            );
            tree.button(
                NID_BIBLE_DN,
                layout::bible_dn_rect(),
                "Move Dossier Down",
                doc.active_card_index().map(|i| i + 1 < doc.cards.len()).unwrap_or(false),
                false,
            );
            tree.button(
                NID_BIBLE_DEL,
                layout::bible_del_rect(),
                "Delete Dossier Card",
                doc.cards.len() > 1,
                false,
            );

            let (kind_lbl, name, role, traits, notes) = match doc.active_card() {
                Some(c) => (
                    c.kind.label(),
                    c.name.as_str(),
                    c.role.as_str(),
                    c.traits.as_str(),
                    c.notes.as_str(),
                ),
                None => ("Character", "", "", "", ""),
            };
            let sw_lbl = format!("Switch Card Kind (Current: {kind_lbl})");
            tree.button(NID_BIBLE_TOGGLE_KIND, layout::bible_toggle_kind_rect(), &sw_lbl, true, false);
            tree.textbox(
                NID_BIBLE_NAME,
                layout::bible_name_rect(),
                "Dossier Name",
                name,
                doc.focus == FocusField::BibleName,
            );
            tree.textbox(
                NID_BIBLE_ROLE,
                layout::bible_role_rect(),
                "Dossier Role / Category",
                role,
                doc.focus == FocusField::BibleRole,
            );
            tree.textbox(
                NID_BIBLE_TRAITS,
                layout::bible_traits_rect(),
                "Dossier Traits / Tags",
                traits,
                doc.focus == FocusField::BibleTraits,
            );
            tree.textbox(
                NID_BIBLE_NOTES,
                layout::bible_notes_rect(),
                "Character Arc & Lore Notes",
                notes,
                doc.focus == FocusField::BibleNotes,
            );

            if let Some(card) = doc.active_card() {
                let hits = scenes_mentioning_card(&doc.scenes, card);
                for (slot, &scene_idx) in hits.iter().take(MAX_MENTION_CHIPS).enumerate() {
                    if let Some(sc) = doc.scenes.get(scene_idx) {
                        let lbl = format!("Jump to Mention: {}", sc.title);
                        tree.button(
                            NID_BIBLE_MENTION_BASE + slot as u32,
                            layout::bible_mention_chip_rect(slot),
                            &lbl,
                            true,
                            false,
                        );
                    }
                }
            }
        }
    }

    // 3. Bottom Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);
    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `NovelDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut NovelDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    // 1. Toolbar
    if (NID_MODE_BASE..NID_MODE_BASE + 3).contains(&node_id) {
        if is_click {
            let idx = (node_id - NID_MODE_BASE) as usize;
            doc.set_mode(ViewMode::from_index(idx));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    match node_id {
        NID_FOCUS_MODE if is_toggle => {
            doc.toggle_focus_mode();
            return SemanticOutcome::Ok;
        }
        NID_THEME_TOGGLE if is_click => {
            doc.toggle_editor_theme();
            return SemanticOutcome::Ok;
        }
        NID_UNDO if is_click => {
            doc.undo();
            return SemanticOutcome::Ok;
        }
        NID_REDO if is_click => {
            doc.redo();
            return SemanticOutcome::Ok;
        }
        NID_SNAPSHOT | NID_INSP_SNAP_SAVE if is_click => {
            doc.take_scene_snapshot();
            return SemanticOutcome::Ok;
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_EPUB if is_click => {
            if let Err(e) = doc.export_epub_to_fs(fs) {
                doc.status = format!("EPUB export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            return SemanticOutcome::Ok;
        }
        _ => {}
    }

    // 2. Editor Binder & Sheet & Inspector
    if (NID_BINDER_SCENE_BASE..NID_BINDER_SCENE_BASE + MAX_BINDER_VISIBLE as u32).contains(&node_id)
    {
        let slot = (node_id - NID_BINDER_SCENE_BASE) as usize;
        let (b_start, b_end) = doc.visible_binder_range();
        if b_start + slot < b_end && is_click {
            doc.select_scene_by_index(b_start + slot);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    match node_id {
        NID_BINDER_ADD | NID_CORK_ADD if is_click => {
            doc.add_scene();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_DUP | NID_CORK_DUP if is_click => {
            doc.duplicate_active_scene();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_UP | NID_CORK_UP if is_click => {
            doc.move_active_scene_up();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_DN | NID_CORK_DN if is_click => {
            doc.move_active_scene_down();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_DEL | NID_CORK_DEL if is_click => {
            doc.delete_active_scene();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_STATUS | NID_EDITOR_STATUS | NID_CORK_STATUS if is_click => {
            doc.cycle_active_scene_status();
            return SemanticOutcome::Ok;
        }
        NID_BINDER_SCROLL_UP if is_click => {
            doc.scroll_binder(-1);
            return SemanticOutcome::Ok;
        }
        NID_BINDER_SCROLL_DN if is_click => {
            doc.scroll_binder(1);
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_TITLE => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_scene().is_some() {
                    doc.push_undo();
                    if let Some(sc) = doc.active_scene_mut() {
                        sc.title = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = format!("Updated scene title: {val}");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::SceneTitle;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_EDITOR_BODY => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_scene().is_some() {
                    doc.push_undo();
                    if let Some(sc) = doc.active_scene_mut() {
                        sc.body = String::from(val);
                    }
                    doc.editor_scroll_lines = 0;
                    doc.dirty = true;
                    let m = doc.metrics();
                    doc.status = format!(
                        "Updated manuscript ({}자, 원고지 {})",
                        format_commas(m.active.chars_with_spaces),
                        m.active.format_wongoji()
                    );
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::SceneBody;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_EDITOR_PREV if is_click => {
            doc.select_prev_scene();
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_NEXT if is_click => {
            doc.select_next_scene();
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_BREAK if is_click => {
            doc.insert_scene_break();
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_FONT if is_click => {
            doc.toggle_editor_font_size();
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_SCROLL_UP if is_click => {
            doc.scroll_editor(-4);
            return SemanticOutcome::Ok;
        }
        NID_EDITOR_SCROLL_DN if is_click => {
            doc.scroll_editor(4);
            return SemanticOutcome::Ok;
        }
        NID_INSP_SYNOPSIS => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_scene().is_some() {
                    doc.push_undo();
                    if let Some(sc) = doc.active_scene_mut() {
                        sc.synopsis = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = String::from("Updated scene synopsis");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Synopsis;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_INSP_NOTES => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_scene().is_some() {
                    doc.push_undo();
                    if let Some(sc) = doc.active_scene_mut() {
                        sc.notes = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = String::from("Updated author notes");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::AuthorNotes;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_INSP_CH_PREV if is_click => {
            doc.change_active_scene_chapter(-1);
            return SemanticOutcome::Ok;
        }
        NID_INSP_CH_NEXT if is_click => {
            doc.change_active_scene_chapter(1);
            return SemanticOutcome::Ok;
        }
        NID_INSP_SNAP_RESTORE if is_click => {
            doc.restore_latest_snapshot();
            return SemanticOutcome::Ok;
        }
        NID_INSP_GOAL_DEC if is_click => {
            doc.dec_daily_goal();
            return SemanticOutcome::Ok;
        }
        NID_INSP_GOAL_INC if is_click => {
            doc.inc_daily_goal();
            return SemanticOutcome::Ok;
        }
        NID_CORK_OPEN if is_click => {
            let sid = doc.active_scene_id;
            doc.open_scene_in_editor(sid);
            return SemanticOutcome::Ok;
        }
        NID_CORK_PREV_PAGE if is_click => {
            doc.change_corkboard_page(-1);
            return SemanticOutcome::Ok;
        }
        NID_CORK_NEXT_PAGE if is_click => {
            doc.change_corkboard_page(1);
            return SemanticOutcome::Ok;
        }
        _ => {}
    }

    // 3. Corkboard cards
    if (NID_CORK_CARD_BASE..NID_CORK_CARD_BASE + MAX_CORKBOARD_PER_PAGE as u32).contains(&node_id) {
        let slot = (node_id - NID_CORK_CARD_BASE) as usize;
        let (c_start, c_end) = doc.visible_corkboard_range();
        if c_start + slot < c_end && is_click {
            let sid = doc.scenes[c_start + slot].id;
            if doc.active_scene_id == sid && matches!(action, SemanticAction::Invoke) {
                doc.open_scene_in_editor(sid);
            } else {
                doc.select_scene(sid);
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }
    if (NID_CORK_STATUS_BASE..NID_CORK_STATUS_BASE + MAX_CORKBOARD_PER_PAGE as u32)
        .contains(&node_id)
    {
        let slot = (node_id - NID_CORK_STATUS_BASE) as usize;
        let (c_start, c_end) = doc.visible_corkboard_range();
        if c_start + slot < c_end && is_click {
            let sid = doc.scenes[c_start + slot].id;
            doc.cycle_scene_status(sid);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    // 4. Story Bible
    if (NID_BIBLE_ROW_BASE..NID_BIBLE_ROW_BASE + MAX_BIBLE_VISIBLE as u32).contains(&node_id) {
        let slot = (node_id - NID_BIBLE_ROW_BASE) as usize;
        let (s_start, s_end) = doc.visible_bible_range();
        if s_start + slot < s_end && is_click {
            let cid = doc.cards[s_start + slot].id;
            doc.select_card(cid);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }
    if (NID_BIBLE_MENTION_BASE..NID_BIBLE_MENTION_BASE + MAX_MENTION_CHIPS as u32)
        .contains(&node_id)
    {
        let slot = (node_id - NID_BIBLE_MENTION_BASE) as usize;
        if let Some(card) = doc.active_card() {
            let hits = scenes_mentioning_card(&doc.scenes, card);
            if let Some(&scene_idx) = hits.get(slot) {
                if let Some(sid) = doc.scenes.get(scene_idx).map(|s| s.id) {
                    if is_click {
                        doc.open_scene_in_editor(sid);
                        return SemanticOutcome::Ok;
                    }
                    return SemanticOutcome::Unsupported;
                }
            }
        }
        return SemanticOutcome::NotFound;
    }

    match node_id {
        NID_BIBLE_ADD_CHAR if is_click => {
            doc.add_bible_card(BibleKind::Character);
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_ADD_WORLD if is_click => {
            doc.add_bible_card(BibleKind::World);
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_DUP if is_click => {
            doc.duplicate_active_card();
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_UP if is_click => {
            doc.move_active_card_up();
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_DN if is_click => {
            doc.move_active_card_down();
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_DEL if is_click => {
            doc.delete_active_card();
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_TOGGLE_KIND if is_click => {
            doc.toggle_active_card_kind();
            return SemanticOutcome::Ok;
        }
        NID_BIBLE_NAME => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_card().is_some() {
                    doc.push_undo();
                    if let Some(c) = doc.active_card_mut() {
                        c.name = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = format!("Updated dossier name: {val}");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BibleName;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_BIBLE_ROLE => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_card().is_some() {
                    doc.push_undo();
                    if let Some(c) = doc.active_card_mut() {
                        c.role = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = String::from("Updated dossier role");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BibleRole;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_BIBLE_TRAITS => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_card().is_some() {
                    doc.push_undo();
                    if let Some(c) = doc.active_card_mut() {
                        c.traits = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = String::from("Updated dossier traits");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BibleTraits;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        NID_BIBLE_NOTES => match action {
            SemanticAction::SetValue(val) => {
                if doc.active_card().is_some() {
                    doc.push_undo();
                    if let Some(c) = doc.active_card_mut() {
                        c.notes = String::from(val);
                    }
                    doc.dirty = true;
                    doc.status = String::from("Updated Story Bible notes");
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::NotFound;
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BibleNotes;
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
