//! OS-Native Semantic UI tree builder & zero-coordinate action dispatcher for MindStudio Pro.
//!
//! Exposes 60+ labeled interactive controls (`<= 96` max nodes, validated with
//! `assert_valid(900, 600)`) covering all 4 layout engines, tree CRUD, fold/reorder,
//! badges, progress, 5 themes, search, zoom/fit, outline rows, and all 6 interop I/O actions.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    FocusTarget, MindStudioState, ProgressBtn, Ribbon1Btn, Ribbon2Btn, UiLayout, MAX_VIS_OUTLINE,
};
use crate::model::{LayoutMode, Priority, ThemeId, BRANCH_COLOR_NAMES};

// Deterministic Semantic Node IDs
pub const ID_BTN_SAVE: u32 = 101;
pub const ID_BTN_LOAD: u32 = 102;
pub const ID_BTN_IMPORT_OPML: u32 = 103;
pub const ID_BTN_EXPORT_OPML: u32 = 104;
pub const ID_BTN_EXPORT_MERMAID: u32 = 105;
pub const ID_BTN_EXPORT_SVG: u32 = 106;
pub const ID_BTN_EXPORT_PNG: u32 = 107;
pub const ID_BTN_EXPORT_PDF: u32 = 108;
pub const ID_BTN_UNDO: u32 = 109;
pub const ID_BTN_REDO: u32 = 110;
pub const ID_INPUT_PATH: u32 = 111;
pub const ID_BTN_CYCLE_THEME: u32 = 112;

pub const ID_TAB_RADIAL: u32 = 201;
pub const ID_TAB_LOGIC: u32 = 202;
pub const ID_TAB_ORG: u32 = 203;
pub const ID_TAB_FISHBONE: u32 = 204;
pub const ID_BTN_ADD_CHILD: u32 = 205;
pub const ID_BTN_ADD_SIBLING: u32 = 206;
pub const ID_BTN_FOLD: u32 = 207;
pub const ID_BTN_DELETE: u32 = 208;
pub const ID_BTN_MOVE_UP: u32 = 209;
pub const ID_BTN_MOVE_DOWN: u32 = 210;
pub const ID_BTN_ZOOM_OUT: u32 = 211;
pub const ID_BTN_FIT: u32 = 212;
pub const ID_BTN_ZOOM_IN: u32 = 213;
pub const ID_INPUT_SEARCH: u32 = 214;
pub const ID_BTN_SEARCH_NEXT: u32 = 215;
pub const ID_BTN_SEARCH_CLEAR: u32 = 216;

pub const ID_HEADING_OUTLINE: u32 = 300;
pub const ID_BTN_EXPAND_ALL: u32 = 301;
pub const ID_BTN_COLLAPSE_ALL: u32 = 302;
pub const ID_OUTLINE_ROW_BASE: u32 = 310; // 310..324 (up to 15 visible outline rows)

pub const ID_DOC_CANVAS: u32 = 400;

pub const ID_HEADING_INSPECTOR: u32 = 500;
pub const ID_INPUT_LABEL: u32 = 501;
pub const ID_INPUT_NOTE: u32 = 502;
pub const ID_PRIORITY_BASE: u32 = 510; // 510..513 (None, P1, P2, P3)
pub const ID_PROGRESS_BASE: u32 = 520; // 520..523 (-25%, +25%, Done, 0%)
pub const ID_COLOR_BASE: u32 = 530; // 530..535 (6 branch palette colors)
pub const ID_THEME_BASE: u32 = 540; // 540..544 (5 visual themes)
pub const ID_CHK_FOLD: u32 = 550;

pub const ID_LABEL_STATUS: u32 = 600;

/// Deferred filesystem side-effects requested by SemanticAct (executed by main loop with `FsBackend`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SemanticEffects {
    pub save_project: bool,
    pub load_project: bool,
    pub import_opml: bool,
    pub export_opml: bool,
    pub export_mermaid: bool,
    pub export_svg: bool,
    pub export_png: bool,
    pub export_pdf: bool,
}

pub fn build_semantic_tree(state: &MindStudioState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // Ribbon 1 (12 interactive controls)
    t.button(ID_BTN_SAVE, UiLayout::ribbon1_rect(Ribbon1Btn::Save), "Save Mindmap JSON", true, false);
    t.button(ID_BTN_LOAD, UiLayout::ribbon1_rect(Ribbon1Btn::Load), "Load Mindmap JSON", true, false);
    t.button(
        ID_BTN_IMPORT_OPML,
        UiLayout::ribbon1_rect(Ribbon1Btn::ImportOpml),
        "Import OPML 2.0 XML",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_OPML,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportOpml),
        "Export OPML 2.0 XML",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_MERMAID,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportMermaid),
        "Export Mermaid Mindmap",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_SVG,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportSvg),
        "Export SVG 1.1 Vector",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_PNG,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportPng),
        "Export Raster PNG",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_PDF,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportPdf),
        "Export Landscape PDF 1.4",
        true,
        false,
    );
    t.button(
        ID_BTN_UNDO,
        UiLayout::ribbon1_rect(Ribbon1Btn::Undo),
        "Undo",
        state.can_undo(),
        false,
    );
    t.button(
        ID_BTN_REDO,
        UiLayout::ribbon1_rect(Ribbon1Btn::Redo),
        "Redo",
        state.can_redo(),
        false,
    );
    t.textbox(
        ID_INPUT_PATH,
        UiLayout::path_input_rect(),
        "Project File Path",
        &state.path_input,
        state.focus == FocusTarget::PathInput,
    );
    t.button(
        ID_BTN_CYCLE_THEME,
        UiLayout::ribbon1_rect(Ribbon1Btn::CycleTheme),
        &format!("Cycle Theme ({})", state.map.theme.display_name()),
        true,
        false,
    );

    // Ribbon 2 (16 interactive controls)
    t.tab(
        ID_TAB_RADIAL,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutRadial),
        "Layout: Radial Mindmap",
        state.map.layout == LayoutMode::Radial,
        false,
    );
    t.tab(
        ID_TAB_LOGIC,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutLogic),
        "Layout: Logic Tree Right",
        state.map.layout == LayoutMode::LogicRight,
        false,
    );
    t.tab(
        ID_TAB_ORG,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutOrg),
        "Layout: Org Chart Down",
        state.map.layout == LayoutMode::OrgDown,
        false,
    );
    t.tab(
        ID_TAB_FISHBONE,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutFishbone),
        "Layout: Fishbone Ishikawa",
        state.map.layout == LayoutMode::Fishbone,
        false,
    );
    t.button(
        ID_BTN_ADD_CHILD,
        UiLayout::ribbon2_rect(Ribbon2Btn::AddChild),
        "Add Child Topic",
        true,
        false,
    );
    t.button(
        ID_BTN_ADD_SIBLING,
        UiLayout::ribbon2_rect(Ribbon2Btn::AddSibling),
        "Add Sibling Topic",
        true,
        false,
    );
    let sel_has_children = state
        .map
        .node(state.selected_id)
        .map(|n| !n.children.is_empty())
        .unwrap_or(false);
    let sel_collapsed = state
        .map
        .node(state.selected_id)
        .map(|n| n.collapsed)
        .unwrap_or(false);
    t.button(
        ID_BTN_FOLD,
        UiLayout::ribbon2_rect(Ribbon2Btn::Fold),
        "Toggle Collapse Fold",
        sel_has_children,
        sel_collapsed,
    );
    t.button(
        ID_BTN_DELETE,
        UiLayout::ribbon2_rect(Ribbon2Btn::Delete),
        "Delete Selected Subtree",
        state.selected_id != state.map.root_id,
        false,
    );
    t.button(
        ID_BTN_MOVE_UP,
        UiLayout::ribbon2_rect(Ribbon2Btn::MoveUp),
        "Reorder Branch Up",
        state.selected_id != state.map.root_id,
        false,
    );
    t.button(
        ID_BTN_MOVE_DOWN,
        UiLayout::ribbon2_rect(Ribbon2Btn::MoveDown),
        "Reorder Branch Down",
        state.selected_id != state.map.root_id,
        false,
    );
    t.button(
        ID_BTN_ZOOM_OUT,
        UiLayout::ribbon2_rect(Ribbon2Btn::ZoomOut),
        "Zoom Out",
        state.zoom_pct > 25,
        false,
    );
    t.button(
        ID_BTN_FIT,
        UiLayout::ribbon2_rect(Ribbon2Btn::Fit),
        "Fit Canvas View",
        true,
        false,
    );
    t.button(
        ID_BTN_ZOOM_IN,
        UiLayout::ribbon2_rect(Ribbon2Btn::ZoomIn),
        "Zoom In",
        state.zoom_pct < 200,
        false,
    );
    t.textbox(
        ID_INPUT_SEARCH,
        UiLayout::search_input_rect(),
        "Search Topics",
        &state.search_query,
        state.focus == FocusTarget::SearchInput,
    );
    t.button(
        ID_BTN_SEARCH_NEXT,
        UiLayout::ribbon2_rect(Ribbon2Btn::SearchNext),
        "Jump to Next Search Match",
        !state.search_query.trim().is_empty(),
        false,
    );
    t.button(
        ID_BTN_SEARCH_CLEAR,
        UiLayout::ribbon2_rect(Ribbon2Btn::SearchClear),
        "Clear Search",
        !state.search_query.is_empty(),
        false,
    );

    // Left Outline Panel (header + 2 buttons + up to 15 outline ListItems)
    t.heading(
        ID_HEADING_OUTLINE,
        UiLayout::outline_header(),
        &format!("Outline ({} topics)", state.map.node_count()),
    );
    t.button(
        ID_BTN_EXPAND_ALL,
        UiLayout::outline_expand_btn(),
        "Expand All Branches",
        true,
        false,
    );
    t.button(
        ID_BTN_COLLAPSE_ALL,
        UiLayout::outline_collapse_btn(),
        "Collapse All Branches",
        true,
        false,
    );
    let outline = state.visible_outline();
    let end = (state.outline_scroll + MAX_VIS_OUTLINE).min(outline.len());
    for (vis, row) in outline[state.outline_scroll..end].iter().enumerate() {
        if let Some(node) = state.map.node(row.id) {
            let mut meta = String::new();
            if node.priority != Priority::None {
                meta.push_str(node.priority.as_str());
                meta.push(' ');
            }
            if node.progress == 100 {
                meta.push_str("Done");
            } else if node.progress > 0 {
                meta.push_str(&format!("{}%", node.progress));
            }
            if node.collapsed {
                meta.push_str(" [folded]");
            }
            t.list_item(
                ID_OUTLINE_ROW_BASE + vis as u32,
                UiLayout::outline_row_rect(vis),
                &format!("Topic: {}", node.label),
                &meta,
                row.id == state.selected_id,
            );
        }
    }

    // Center Mindmap Canvas Document
    let canvas_val = format!(
        "{} | {} | {}% | {} nodes | avg {}%",
        state.map.layout.display_name(),
        state.map.theme.display_name(),
        state.zoom_pct,
        state.map.node_count(),
        state.map.average_progress()
    );
    t.document(
        ID_DOC_CANVAS,
        UiLayout::canvas_rect(),
        "Mindmap Interactive Canvas",
        &canvas_val,
        state.focus == FocusTarget::Canvas,
    );

    // Right Node Inspector (heading + 22 interactive controls)
    let sel_node = state.map.node(state.selected_id);
    t.heading(
        ID_HEADING_INSPECTOR,
        UiLayout::inspector_header(),
        &format!("Node Inspector (#{})", state.selected_id),
    );
    t.textbox(
        ID_INPUT_LABEL,
        UiLayout::label_input_rect(),
        "Selected Topic Label",
        sel_node.map(|n| n.label.as_str()).unwrap_or(""),
        state.focus == FocusTarget::LabelInput,
    );
    t.textbox(
        ID_INPUT_NOTE,
        UiLayout::note_input_rect(),
        "Selected Topic Note",
        sel_node.map(|n| n.note.as_str()).unwrap_or(""),
        state.focus == FocusTarget::NoteInput,
    );

    let sel_prio = sel_node.map(|n| n.priority).unwrap_or(Priority::None);
    for (idx, p) in Priority::ALL.iter().enumerate() {
        t.button(
            ID_PRIORITY_BASE + idx as u32,
            UiLayout::priority_btn_rect(*p),
            &format!("Set Priority {}", p.label()),
            true,
            sel_prio == *p,
        );
    }

    let sel_prog = sel_node.map(|n| n.progress).unwrap_or(0);
    let prog_labels = [
        "Decrease Progress 25%",
        "Increase Progress 25%",
        "Toggle Topic Done",
        "Reset Progress 0%",
    ];
    for (idx, b) in ProgressBtn::ALL.iter().enumerate() {
        t.button(
            ID_PROGRESS_BASE + idx as u32,
            UiLayout::progress_btn_rect(*b),
            prog_labels[idx],
            true,
            matches!(b, ProgressBtn::ToggleDone) && sel_prog == 100,
        );
    }

    let sel_col = sel_node.map(|n| n.color_idx).unwrap_or(0);
    for ci in 0..6u8 {
        t.button(
            ID_COLOR_BASE + ci as u32,
            UiLayout::branch_color_rect(ci),
            &format!("Branch Color {}", BRANCH_COLOR_NAMES[ci as usize]),
            true,
            sel_col == ci,
        );
    }

    for (idx, th) in ThemeId::ALL.iter().enumerate() {
        t.button(
            ID_THEME_BASE + idx as u32,
            UiLayout::theme_btn_rect(*th),
            &format!("Theme {}", th.display_name()),
            true,
            state.map.theme == *th,
        );
    }

    t.checkbox(
        ID_CHK_FOLD,
        UiLayout::inspector_fold_checkbox(),
        "Fold Selected Subtree",
        sel_collapsed,
        sel_has_children,
    );

    // Status bar label
    t.label_val(
        ID_LABEL_STATUS,
        UiLayout::status_bar(),
        "Status",
        &state.status_msg,
    );

    t
}

pub fn handle_semantic_act(
    state: &mut MindStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        ID_BTN_SAVE => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.save_project = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_LOAD => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.load_project = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_IMPORT_OPML => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.import_opml = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_EXPORT_OPML => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.export_opml = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_EXPORT_MERMAID => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.export_mermaid = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_EXPORT_SVG => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.export_svg = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_EXPORT_PNG => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.export_png = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_EXPORT_PDF => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
                fx.export_pdf = true;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_UNDO => {
            if matches!(action, SemanticAction::Invoke) {
                state.undo();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_REDO => {
            if matches!(action, SemanticAction::Invoke) {
                state.redo();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_INPUT_PATH => match action {
            SemanticAction::SetValue(v) => {
                state.path_input = crate::model::sanitize_single_line(v, 128);
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CYCLE_THEME => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Toggle) {
                state.cycle_theme();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_TAB_RADIAL => {
            state.set_layout_mode(LayoutMode::Radial);
            SemanticOutcome::Ok
        }
        ID_TAB_LOGIC => {
            state.set_layout_mode(LayoutMode::LogicRight);
            SemanticOutcome::Ok
        }
        ID_TAB_ORG => {
            state.set_layout_mode(LayoutMode::OrgDown);
            SemanticOutcome::Ok
        }
        ID_TAB_FISHBONE => {
            state.set_layout_mode(LayoutMode::Fishbone);
            SemanticOutcome::Ok
        }
        ID_BTN_ADD_CHILD => {
            if matches!(action, SemanticAction::Invoke) {
                state.add_child(None);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_ADD_SIBLING => {
            if matches!(action, SemanticAction::Invoke) {
                state.add_sibling(None);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_FOLD | ID_CHK_FOLD => {
            if matches!(action, SemanticAction::Invoke | SemanticAction::Toggle) {
                state.toggle_fold(state.selected_id);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_DELETE => {
            if matches!(action, SemanticAction::Invoke) {
                state.delete_selected_subtree();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_MOVE_UP => {
            if matches!(action, SemanticAction::Invoke) {
                state.reorder_selected(true);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_MOVE_DOWN => {
            if matches!(action, SemanticAction::Invoke) {
                state.reorder_selected(false);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_ZOOM_OUT => {
            state.zoom_step(-15);
            SemanticOutcome::Ok
        }
        ID_BTN_FIT => {
            state.fit_view();
            state.set_status("Fitted canvas to view", false);
            SemanticOutcome::Ok
        }
        ID_BTN_ZOOM_IN => {
            state.zoom_step(15);
            SemanticOutcome::Ok
        }
        ID_INPUT_SEARCH => match action {
            SemanticAction::SetValue(v) => {
                state.set_search_query(v);
                state.focus = FocusTarget::SearchInput;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::SearchInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SEARCH_NEXT => {
            state.jump_next_search_match();
            SemanticOutcome::Ok
        }
        ID_BTN_SEARCH_CLEAR => {
            state.clear_search();
            SemanticOutcome::Ok
        }
        ID_BTN_EXPAND_ALL => {
            state.expand_all();
            SemanticOutcome::Ok
        }
        ID_BTN_COLLAPSE_ALL => {
            state.collapse_all();
            SemanticOutcome::Ok
        }
        ID_DOC_CANVAS => {
            state.focus = FocusTarget::Canvas;
            SemanticOutcome::Ok
        }
        ID_INPUT_LABEL => match action {
            SemanticAction::SetValue(v) => {
                state.set_selected_label(v);
                state.focus = FocusTarget::LabelInput;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::LabelInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_NOTE => match action {
            SemanticAction::SetValue(v) => {
                state.set_selected_note(v);
                state.focus = FocusTarget::NoteInput;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::NoteInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_OUTLINE_ROW_BASE..ID_OUTLINE_ROW_BASE + MAX_VIS_OUTLINE as u32).contains(&id) => {
            let vis = (id - ID_OUTLINE_ROW_BASE) as usize;
            let outline = state.visible_outline();
            let idx = state.outline_scroll + vis;
            let Some(row) = outline.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Toggle => {
                    state.toggle_fold(row.id);
                    SemanticOutcome::Ok
                }
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_node(row.id, true);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_PRIORITY_BASE..ID_PRIORITY_BASE + 4).contains(&id) => {
            let idx = (id - ID_PRIORITY_BASE) as usize;
            state.set_selected_priority(Priority::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (ID_PROGRESS_BASE..ID_PROGRESS_BASE + 4).contains(&id) => {
            let idx = (id - ID_PROGRESS_BASE) as usize;
            state.apply_progress_btn(ProgressBtn::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (ID_COLOR_BASE..ID_COLOR_BASE + 6).contains(&id) => {
            let ci = (id - ID_COLOR_BASE) as u8;
            state.set_selected_branch_color(ci);
            SemanticOutcome::Ok
        }
        id if (ID_THEME_BASE..ID_THEME_BASE + 5).contains(&id) => {
            let idx = (id - ID_THEME_BASE) as usize;
            state.set_theme(ThemeId::ALL[idx]);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::NotFound,
    }
}
