//! NovelCraft — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router (handles all 8 `SemanticAction` variants + `NID_APP_CTL`).
//! Strictly bounded (`<= 120` nodes), unique non-zero IDs, strictly in-bounds and
//! pairwise non-overlapping `Rect`s across Editor, Focus, Corkboard, and Story Bible modes.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SET_VALUE, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    now_ms, NovelDocument, MAX_BIBLE_VISIBLE, MAX_BINDER_VISIBLE, MAX_CORKBOARD_PER_PAGE,
};
use crate::layout::{self, MAX_MENTION_CHIPS, STATUS_RECT};
use crate::model::{
    format_commas, scenes_mentioning_card, BibleKind, EditorTheme, FocusField, SceneStatus,
    TextMetrics, ViewMode, GOAL_STEP, MAX_DAILY_GOAL, MIN_DAILY_GOAL,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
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

// Editor Binder (28..=45)
pub const NID_BINDER_LIST: u32 = 28; // ScrollArea parent for binder scene rows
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

// Editor Right Inspector (60..=69)
pub const NID_INSP_SYNOPSIS: u32 = 60;
pub const NID_INSP_NOTES: u32 = 61;
pub const NID_INSP_CH_PREV: u32 = 62;
pub const NID_INSP_CH_NEXT: u32 = 63;
pub const NID_INSP_SNAP_SAVE: u32 = 64;
pub const NID_INSP_SNAP_RESTORE: u32 = 65;
pub const NID_INSP_GOAL_DEC: u32 = 66;
pub const NID_INSP_GOAL_INC: u32 = 67;
pub const NID_METRICS: u32 = 68;
pub const NID_INSP_GOAL_SLIDER: u32 = 69;

// Corkboard Mode (70..=91)
pub const NID_CORK_ADD: u32 = 70;
pub const NID_CORK_DUP: u32 = 71;
pub const NID_CORK_UP: u32 = 72;
pub const NID_CORK_DN: u32 = 73;
pub const NID_CORK_STATUS: u32 = 74;
pub const NID_CORK_OPEN: u32 = 75;
pub const NID_CORK_DEL: u32 = 76;
pub const NID_CORK_PREV_PAGE: u32 = 77;
pub const NID_CORK_NEXT_PAGE: u32 = 78;
pub const NID_CORK_LIST: u32 = 79; // ScrollArea parent for corkboard cards
pub const NID_CORK_CARD_BASE: u32 = 80; // 80..=85
pub const NID_CORK_STATUS_BASE: u32 = 86; // 86..=91

// Story Bible Mode (99..=125)
pub const NID_BIBLE_LIST: u32 = 99; // ScrollArea parent for Story Bible dossiers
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

/// Complete declarative Semantic Control v3 command surface for NovelCraft.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "mode",
        args: "<editor|corkboard|bible>",
        summary: "Switch workspace view",
    },
    CommandSpec {
        verb: "focus",
        args: "<on|off|toggle>",
        summary: "Toggle distraction-free mode",
    },
    CommandSpec {
        verb: "theme",
        args: "<dark|paper|toggle>",
        summary: "Switch editor surface contrast",
    },
    CommandSpec {
        verb: "font",
        args: "<14|16|toggle|inc|dec>",
        summary: "Adjust manuscript font px",
    },
    CommandSpec {
        verb: "scene.select",
        args: "<idx|id=<N>|prev|next>",
        summary: "Select active scene",
    },
    CommandSpec {
        verb: "scene.open",
        args: "<idx|id=<N>>",
        summary: "Open scene in Editor",
    },
    CommandSpec {
        verb: "scene.add",
        args: "[title=<T>] [chapter=<N>]",
        summary: "Add new scene to binder",
    },
    CommandSpec {
        verb: "scene.dup",
        args: "",
        summary: "Duplicate active scene",
    },
    CommandSpec {
        verb: "scene.move",
        args: "<up|down>",
        summary: "Reorder active scene",
    },
    CommandSpec {
        verb: "scene.delete",
        args: "",
        summary: "Delete active scene",
    },
    CommandSpec {
        verb: "scene.status",
        args: "<outline|draft|revised|final|next>",
        summary: "Set or cycle scene status",
    },
    CommandSpec {
        verb: "scene.title",
        args: "<TEXT>",
        summary: "Set active scene title",
    },
    CommandSpec {
        verb: "scene.body",
        args: "<TEXT>",
        summary: "Replace active scene body",
    },
    CommandSpec {
        verb: "scene.append",
        args: "<TEXT>",
        summary: "Append paragraph to body",
    },
    CommandSpec {
        verb: "scene.synopsis",
        args: "<TEXT>",
        summary: "Set active scene synopsis",
    },
    CommandSpec {
        verb: "scene.notes",
        args: "<TEXT>",
        summary: "Set active author notes",
    },
    CommandSpec {
        verb: "scene.break",
        args: "",
        summary: "Insert scene break (***)",
    },
    CommandSpec {
        verb: "chapter.set",
        args: "<N|prev|next>",
        summary: "Assign scene chapter",
    },
    CommandSpec {
        verb: "chapter.rename",
        args: "num=<N> title=<TEXT>",
        summary: "Rename or add chapter",
    },
    CommandSpec {
        verb: "snapshot.save",
        args: "",
        summary: "Save scene snapshot",
    },
    CommandSpec {
        verb: "snapshot.restore",
        args: "",
        summary: "Restore latest snapshot",
    },
    CommandSpec {
        verb: "goal",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust daily char goal",
    },
    CommandSpec {
        verb: "scroll",
        args: "<editor|binder|corkboard|bible> <up|down|top|bottom|+N|-N>",
        summary: "Scroll manuscript or list",
    },
    CommandSpec {
        verb: "bible.select",
        args: "<idx|id=<N>>",
        summary: "Select Story Bible card",
    },
    CommandSpec {
        verb: "bible.add",
        args: "<character|world> [name=<T>]",
        summary: "Add Story Bible card",
    },
    CommandSpec {
        verb: "bible.edit",
        args: "[name=<T>] [role=<T>] [traits=<T>] [notes=<T>]",
        summary: "Update active Bible card",
    },
    CommandSpec {
        verb: "bible.kind",
        args: "<character|world|toggle>",
        summary: "Set or toggle card kind",
    },
    CommandSpec {
        verb: "bible.delete",
        args: "",
        summary: "Delete active Bible card",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .novel.json project",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .novel.json project",
    },
    CommandSpec {
        verb: "export",
        args: "<epub|md|pdf>",
        summary: "Export EPUB3, MD, or PDF",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload showcase novella",
    },
    CommandSpec {
        verb: "wordcount",
        args: "",
        summary: "Report chars, wongoji & goal",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh project status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for NovelCraft.
pub fn schema_json(doc: &NovelDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("novelcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst` (used when
/// bridging `dispatch_semantic_act_logged` / `dispatch_action_logged` with `NovelDocument`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

/// Build the deterministic, zero-overlap, bounded (`<= 120` nodes) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &NovelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let m = doc.metrics();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {}ch {}sc | {}자 ({}) | Goal {}% | {}",
        doc.mode.label(),
        m.chapter_count,
        m.scene_count,
        format_commas(m.total.chars_with_spaces),
        m.total.format_wongoji(),
        m.goal_pct,
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "NovelCraft Control", &ctl_summary);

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
                // Left Binder ScrollArea + hierarchical child scene rows
                let (b_start, b_end) = doc.visible_binder_range();
                let binder_val = format!(
                    "{}-{}/{} scenes",
                    if doc.scenes.is_empty() { 0 } else { b_start + 1 },
                    b_end,
                    doc.scenes.len()
                );
                tree.scrollarea(
                    NID_BINDER_LIST,
                    layout::binder_list_rect(),
                    "Binder Scenes",
                    &binder_val,
                );
                for (slot, sc) in doc.scenes[b_start..b_end].iter().enumerate() {
                    let sm = TextMetrics::from_text(&sc.body);
                    let lbl = format!("Scene: {}", sc.title);
                    let val = format!("Ch.{} | {} | {}자", sc.chapter, sc.status.label(), sm.chars_with_spaces);
                    tree.list_item_in(
                        NID_BINDER_SCENE_BASE + slot as u32,
                        NID_BINDER_LIST,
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
            let font_val = format!("{}px", doc.editor_font_px);
            tree.push(
                NID_EDITOR_FONT,
                Role::Slider,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
                layout::editor_font_rect(fm),
                "Editor Font Size",
                &font_val,
            );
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
                let goal_val = format!("{} chars ({}%)", doc.daily_goal, m.goal_pct);
                tree.slider(
                    NID_INSP_GOAL_SLIDER,
                    layout::insp_goal_slider_rect(),
                    "Daily Writing Goal",
                    &goal_val,
                    true,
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
            let total_pages = doc.corkboard_total_pages();
            let cork_val = format!(
                "Page {}/{} ({} scenes)",
                doc.corkboard_page + 1,
                total_pages,
                doc.scenes.len()
            );
            tree.scrollarea(
                NID_CORK_LIST,
                layout::cork_list_rect(),
                "Corkboard Pages",
                &cork_val,
            );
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
                doc.corkboard_page + 1 < total_pages,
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
                tree.list_item_in(
                    NID_CORK_CARD_BASE + slot as u32,
                    NID_CORK_LIST,
                    layout::cork_card_body_rect(slot),
                    &card_lbl,
                    &card_val,
                    sc.id == doc.active_scene_id,
                );
            }
        }
        ViewMode::StoryBible => {
            let (s_start, s_end) = doc.visible_bible_range();
            let bible_val = format!(
                "{}-{}/{} dossiers",
                if doc.cards.is_empty() { 0 } else { s_start + 1 },
                s_end,
                doc.cards.len()
            );
            tree.scrollarea(
                NID_BIBLE_LIST,
                layout::bible_list_rect(),
                "Story Bible Dossiers",
                &bible_val,
            );
            for (slot, card) in doc.cards[s_start..s_end].iter().enumerate() {
                let lbl = format!("{}: {}", card.kind.label(), card.name);
                tree.list_item_in(
                    NID_BIBLE_ROW_BASE + slot as u32,
                    NID_BIBLE_LIST,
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

fn apply_scroll_arg_editor(doc: &mut NovelDocument, arg: &str) -> bool {
    let s = arg.trim();
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        doc.scroll_editor(-4);
        true
    } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        doc.scroll_editor(4);
        true
    } else if s.eq_ignore_ascii_case("page_up") {
        doc.scroll_editor(-16);
        true
    } else if s.eq_ignore_ascii_case("page_down") {
        doc.scroll_editor(16);
        true
    } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
        doc.editor_scroll_lines = 0;
        true
    } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.editor_scroll_lines = 500;
        true
    } else if let Ok(delta) = s.parse::<i32>() {
        doc.scroll_editor(delta);
        true
    } else {
        false
    }
}

fn apply_scroll_arg_binder(doc: &mut NovelDocument, arg: &str) -> bool {
    let s = arg.trim();
    let max_s = doc.scenes.len().saturating_sub(MAX_BINDER_VISIBLE);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        doc.scroll_binder(-1);
        true
    } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        doc.scroll_binder(1);
        true
    } else if s.eq_ignore_ascii_case("page_up") {
        doc.scroll_binder(-(MAX_BINDER_VISIBLE as i32));
        true
    } else if s.eq_ignore_ascii_case("page_down") {
        doc.scroll_binder(MAX_BINDER_VISIBLE as i32);
        true
    } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
        doc.binder_scroll = 0;
        true
    } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.binder_scroll = max_s;
        true
    } else if let Ok(delta) = s.parse::<i32>() {
        doc.scroll_binder(delta);
        true
    } else {
        false
    }
}

fn apply_scroll_arg_corkboard(doc: &mut NovelDocument, arg: &str) -> bool {
    let s = arg.trim();
    let total = doc.corkboard_total_pages();
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") || s.eq_ignore_ascii_case("page_up") {
        doc.change_corkboard_page(-1);
        true
    } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") || s.eq_ignore_ascii_case("page_down") {
        doc.change_corkboard_page(1);
        true
    } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
        doc.corkboard_page = 0;
        doc.status = format!("Corkboard page 1/{total}");
        true
    } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.corkboard_page = total.saturating_sub(1);
        doc.status = format!("Corkboard page {}/{total}", doc.corkboard_page + 1);
        true
    } else if let Ok(delta) = s.parse::<i32>() {
        doc.change_corkboard_page(delta);
        true
    } else {
        false
    }
}

fn apply_scroll_arg_bible(doc: &mut NovelDocument, arg: &str) -> bool {
    let s = arg.trim();
    let max_s = doc.cards.len().saturating_sub(MAX_BIBLE_VISIBLE);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        doc.scroll_bible(-1);
        true
    } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        doc.scroll_bible(1);
        true
    } else if s.eq_ignore_ascii_case("page_up") {
        doc.scroll_bible(-(MAX_BIBLE_VISIBLE as i32));
        true
    } else if s.eq_ignore_ascii_case("page_down") {
        doc.scroll_bible(MAX_BIBLE_VISIBLE as i32);
        true
    } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
        doc.bible_scroll = 0;
        true
    } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.bible_scroll = max_s;
        true
    } else if let Ok(delta) = s.parse::<i32>() {
        doc.scroll_bible(delta);
        true
    } else {
        false
    }
}

fn resolve_scene_target(doc: &NovelDocument, arg: &str) -> Option<u32> {
    if let Some(id_s) = parse_kv_arg(arg, "id") {
        let id = id_s.parse::<u32>().ok()?;
        return doc.scenes.iter().find(|s| s.id == id).map(|s| s.id);
    }
    let idx1 = arg.trim().parse::<usize>().ok()?;
    if idx1 == 0 {
        return None;
    }
    doc.scenes.get(idx1 - 1).map(|s| s.id)
}

fn resolve_card_target(doc: &NovelDocument, arg: &str) -> Option<u32> {
    if let Some(id_s) = parse_kv_arg(arg, "id") {
        let id = id_s.parse::<u32>().ok()?;
        return doc.cards.iter().find(|c| c.id == id).map(|c| c.id);
    }
    let idx1 = arg.trim().parse::<usize>().ok()?;
    if idx1 == 0 {
        return None;
    }
    doc.cards.get(idx1 - 1).map(|c| c.id)
}

/// Execute a Semantic Control v3 command line targeted at `NID_APP_CTL`.
fn exec_app_command(
    doc: &mut NovelDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    let outcome = if verb_eq(verb, "mode") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("editor") {
            doc.set_mode(ViewMode::Editor);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("corkboard") || a.eq_ignore_ascii_case("cork") {
            doc.set_mode(ViewMode::Corkboard);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("bible") || a.eq_ignore_ascii_case("storybible") {
            doc.set_mode(ViewMode::StoryBible);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "focus") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_focus_mode();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("on") {
            if !doc.focus_mode {
                doc.toggle_focus_mode();
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("off") {
            if doc.focus_mode {
                doc.toggle_focus_mode();
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_editor_theme();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("dark") {
            if doc.editor_theme != EditorTheme::DarkGlass {
                doc.toggle_editor_theme();
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("paper") || a.eq_ignore_ascii_case("light") {
            if doc.editor_theme != EditorTheme::WarmPaper {
                doc.toggle_editor_theme();
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "font") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_editor_font_size();
            SemanticOutcome::Ok
        } else if let Some(px) = parse_adjust_delta(a, doc.editor_font_px as i32, 2, 14, 16) {
            doc.set_editor_font_size(px as u16);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scene.select") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("prev") {
            doc.select_prev_scene();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("next") {
            doc.select_next_scene();
            SemanticOutcome::Ok
        } else if let Some(sid) = resolve_scene_target(doc, a) {
            doc.select_scene(sid);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scene.open") {
        if let Some(sid) = resolve_scene_target(doc, args) {
            doc.open_scene_in_editor(sid);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scene.add") {
        doc.add_scene();
        if let Some(ch_s) = parse_kv_arg(args, "chapter") {
            if let Ok(ch) = ch_s.parse::<u32>() {
                doc.set_active_scene_chapter(ch);
            }
        }
        if let Some(t) = parse_kv_arg(args, "title") {
            if !t.is_empty() {
                if let Some(sc) = doc.active_scene_mut() {
                    sc.title = String::from(t);
                }
                doc.status = format!("Added scene: {t}");
            }
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "scene.dup") {
        doc.duplicate_active_scene();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "scene.move") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("up") {
            doc.move_active_scene_up();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("down") {
            doc.move_active_scene_down();
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scene.delete") {
        doc.delete_active_scene();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "scene.status") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("next") {
            doc.cycle_active_scene_status();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("outline") {
            doc.set_active_scene_status(SceneStatus::Outline);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("draft") {
            doc.set_active_scene_status(SceneStatus::Draft);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("revised") {
            doc.set_active_scene_status(SceneStatus::Revised);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("final") {
            doc.set_active_scene_status(SceneStatus::Final);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scene.title") {
        let t = args.trim();
        if t.is_empty() || doc.active_scene().is_none() {
            SemanticOutcome::Unsupported
        } else {
            doc.push_undo();
            if let Some(sc) = doc.active_scene_mut() {
                sc.title = String::from(t);
            }
            doc.dirty = true;
            doc.status = format!("Updated scene title: {t}");
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "scene.body") {
        if doc.active_scene().is_none() {
            SemanticOutcome::NotFound
        } else {
            doc.push_undo();
            if let Some(sc) = doc.active_scene_mut() {
                sc.body = String::from(args);
            }
            doc.editor_scroll_lines = 0;
            doc.dirty = true;
            let m = doc.metrics();
            doc.status = format!(
                "Updated manuscript ({}자, 원고지 {})",
                format_commas(m.active.chars_with_spaces),
                m.active.format_wongoji()
            );
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "scene.append") {
        let t = args.trim();
        if t.is_empty() || doc.active_scene().is_none() {
            SemanticOutcome::Unsupported
        } else {
            doc.push_undo();
            if let Some(sc) = doc.active_scene_mut() {
                if !sc.body.is_empty() && !sc.body.ends_with('\n') {
                    sc.body.push_str("\n\n");
                }
                sc.body.push_str(t);
            }
            doc.dirty = true;
            let m = doc.metrics();
            doc.status = format!(
                "Appended paragraph ({}자, 원고지 {})",
                format_commas(m.active.chars_with_spaces),
                m.active.format_wongoji()
            );
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "scene.synopsis") {
        if doc.active_scene().is_none() {
            SemanticOutcome::NotFound
        } else {
            doc.push_undo();
            if let Some(sc) = doc.active_scene_mut() {
                sc.synopsis = String::from(args);
            }
            doc.dirty = true;
            doc.status = String::from("Updated scene synopsis");
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "scene.notes") {
        if doc.active_scene().is_none() {
            SemanticOutcome::NotFound
        } else {
            doc.push_undo();
            if let Some(sc) = doc.active_scene_mut() {
                sc.notes = String::from(args);
            }
            doc.dirty = true;
            doc.status = String::from("Updated author notes");
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "scene.break") {
        doc.insert_scene_break();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "chapter.set") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("prev") {
            doc.change_active_scene_chapter(-1);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("next") {
            doc.change_active_scene_chapter(1);
            SemanticOutcome::Ok
        } else if let Ok(n) = a.parse::<u32>() {
            if (1..=24).contains(&n) {
                doc.set_active_scene_chapter(n);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "chapter.rename") {
        let num = parse_kv_arg(args, "num").and_then(|s| s.parse::<u32>().ok());
        let title = parse_kv_arg(args, "title");
        match (num, title) {
            (Some(n), Some(t)) if (1..=24).contains(&n) && !t.trim().is_empty() => {
                doc.rename_chapter(n, t);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "snapshot.save") {
        doc.take_scene_snapshot();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "snapshot.restore") {
        doc.restore_latest_snapshot();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "goal") {
        match parse_adjust_delta(
            args,
            doc.daily_goal as i32,
            GOAL_STEP as i32,
            MIN_DAILY_GOAL as i32,
            MAX_DAILY_GOAL as i32,
        ) {
            Some(v) => {
                doc.set_daily_goal(v as usize);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        if target.eq_ignore_ascii_case("editor") && apply_scroll_arg_editor(doc, dir) {
            SemanticOutcome::Ok
        } else if target.eq_ignore_ascii_case("binder") && apply_scroll_arg_binder(doc, dir) {
            SemanticOutcome::Ok
        } else if target.eq_ignore_ascii_case("corkboard") && apply_scroll_arg_corkboard(doc, dir) {
            SemanticOutcome::Ok
        } else if target.eq_ignore_ascii_case("bible") && apply_scroll_arg_bible(doc, dir) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "bible.select") {
        if let Some(cid) = resolve_card_target(doc, args) {
            doc.select_card(cid);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "bible.add") {
        let (kind_tok, rest) = parse_command_line(args);
        let kind = if kind_tok.eq_ignore_ascii_case("character") || kind_tok.eq_ignore_ascii_case("char") {
            Some(BibleKind::Character)
        } else if kind_tok.eq_ignore_ascii_case("world") || kind_tok.eq_ignore_ascii_case("lore") {
            Some(BibleKind::World)
        } else {
            None
        };
        if let Some(k) = kind {
            doc.add_bible_card(k);
            if let Some(name) = parse_kv_arg(rest, "name") {
                if !name.is_empty() {
                    if let Some(c) = doc.active_card_mut() {
                        c.name = String::from(name);
                    }
                    doc.status = format!("Added {} card: {name}", k.label());
                }
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "bible.edit") {
        let name = parse_kv_arg(args, "name");
        let role = parse_kv_arg(args, "role");
        let traits = parse_kv_arg(args, "traits");
        let notes = parse_kv_arg(args, "notes");
        if name.is_none() && role.is_none() && traits.is_none() && notes.is_none() {
            SemanticOutcome::Unsupported
        } else if doc.active_card().is_none() {
            SemanticOutcome::NotFound
        } else {
            doc.push_undo();
            if let Some(c) = doc.active_card_mut() {
                if let Some(v) = name {
                    c.name = String::from(v);
                }
                if let Some(v) = role {
                    c.role = String::from(v);
                }
                if let Some(v) = traits {
                    c.traits = String::from(v);
                }
                if let Some(v) = notes {
                    c.notes = String::from(v);
                }
            }
            doc.dirty = true;
            doc.status = String::from("Updated Story Bible dossier");
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "bible.kind") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_active_card_kind();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("character") {
            if let Some(c) = doc.active_card() {
                if c.kind != BibleKind::Character {
                    doc.toggle_active_card_kind();
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        } else if a.eq_ignore_ascii_case("world") {
            if let Some(c) = doc.active_card() {
                if c.kind != BibleKind::World {
                    doc.toggle_active_card_kind();
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "bible.delete") {
        doc.delete_active_card();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "undo") {
        doc.undo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "redo") {
        doc.redo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "save") {
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "load") {
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("epub") {
            if let Err(e) = doc.export_epub_to_fs(fs) {
                doc.status = format!("EPUB export failed: {e}");
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("md") || a.eq_ignore_ascii_case("markdown") {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("pdf") {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "demo") {
        doc.reload_showcase();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "wordcount") {
        let m = doc.metrics();
        doc.status = format!(
            "Wordcount: {}자(제외{}) | 원고지 {} | {} words | {} min | Goal {}% ({}/{})",
            format_commas(m.total.chars_with_spaces),
            format_commas(m.total.chars_no_spaces),
            m.total.format_wongoji(),
            m.total.words,
            m.total.reading_minutes,
            m.goal_pct,
            format_commas(m.total.chars_with_spaces),
            format_commas(m.daily_goal)
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): mode, focus, theme, font, scene.*, chapter.*, snapshot.*, goal, scroll, bible.*, save, load, export, wordcount, schema, status",
            COMMANDS.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: novelcraft v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        let m = doc.metrics();
        let active_title = doc
            .active_scene()
            .map(|s| s.title.as_str())
            .unwrap_or("(none)");
        doc.status = format!(
            "{} | {} | Ch:{} Sc:{} Cards:{} | {}자 ({}) | Goal {}%",
            doc.mode.label(),
            active_title,
            m.chapter_count,
            m.scene_count,
            doc.cards.len(),
            format_commas(m.total.chars_with_spaces),
            m.total.format_wongoji(),
            m.goal_pct
        );
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    };

    if outcome == SemanticOutcome::Ok {
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, verb, "NovelCraft Control", args);
    } else {
        doc.sem_log
            .log_error(ts, NID_APP_CTL, "cmd.reject", verb, args);
    }
    outcome
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `NovelDocument` and `FsBackend`.
/// Supports all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut NovelDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                exec_app_command(doc, fs, raw)
            }
            SemanticAction::Invoke => exec_app_command(doc, fs, "status"),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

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
        NID_BINDER_LIST => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    if apply_scroll_arg_binder(doc, arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            };
        }
        NID_CORK_LIST => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    if apply_scroll_arg_corkboard(doc, arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            };
        }
        NID_BIBLE_LIST => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    if apply_scroll_arg_bible(doc, arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    // 2. Editor Binder & Sheet & Inspector
    if (NID_BINDER_SCENE_BASE..NID_BINDER_SCENE_BASE + MAX_BINDER_VISIBLE as u32).contains(&node_id)
    {
        let slot = (node_id - NID_BINDER_SCENE_BASE) as usize;
        let (b_start, b_end) = doc.visible_binder_range();
        if b_start + slot < b_end {
            if is_click {
                doc.select_scene_by_index(b_start + slot);
                return SemanticOutcome::Ok;
            }
            if matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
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
            SemanticAction::Scroll(arg) => {
                if apply_scroll_arg_editor(doc, arg) {
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::Unsupported;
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
        NID_EDITOR_FONT => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_editor_font_size();
                return SemanticOutcome::Ok;
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(px) = parse_adjust_delta(arg, doc.editor_font_px as i32, 2, 14, 16) {
                    doc.set_editor_font_size(px as u16);
                    return SemanticOutcome::Ok;
                }
                return SemanticOutcome::Unsupported;
            }
            SemanticAction::Focus => return SemanticOutcome::Ok,
            _ => return SemanticOutcome::Unsupported,
        },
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
        NID_INSP_GOAL_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                match parse_adjust_delta(
                    arg,
                    doc.daily_goal as i32,
                    GOAL_STEP as i32,
                    MIN_DAILY_GOAL as i32,
                    MAX_DAILY_GOAL as i32,
                ) {
                    Some(v) => {
                        doc.set_daily_goal(v as usize);
                        return SemanticOutcome::Ok;
                    }
                    None => return SemanticOutcome::Unsupported,
                }
            }
            SemanticAction::Invoke => {
                doc.inc_daily_goal();
                return SemanticOutcome::Ok;
            }
            SemanticAction::Focus => return SemanticOutcome::Ok,
            _ => return SemanticOutcome::Unsupported,
        },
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
        if c_start + slot < c_end {
            if is_click {
                let sid = doc.scenes[c_start + slot].id;
                if doc.active_scene_id == sid && matches!(action, SemanticAction::Invoke) {
                    doc.open_scene_in_editor(sid);
                } else {
                    doc.select_scene(sid);
                }
                return SemanticOutcome::Ok;
            }
            if matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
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
        if s_start + slot < s_end {
            if is_click {
                let cid = doc.cards[s_start + slot].id;
                doc.select_card(cid);
                return SemanticOutcome::Ok;
            }
            if matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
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
        NID_METRICS | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
