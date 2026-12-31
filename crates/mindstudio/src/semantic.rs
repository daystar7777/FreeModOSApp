//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! zero-coordinate `OP_SEMANTIC_ACT` router for MindStudio Pro.
//!
//! Exposes `NID_APP_CTL` (`id=1`), complete mindmap controls (`CAP_*` bits,
//! `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` + `parent_id` outline rows),
//! all 8 `SemanticAction` variants, compact `schema_json` (`<= 8 KiB`), and
//! Bounded Semantic Log v1 integration.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    now_ms, FocusTarget, MindStudioState, ProgressBtn, Ribbon1Btn, Ribbon2Btn, UiLayout,
    MAX_VIS_OUTLINE, WIN_W,
};
use crate::model::{LayoutMode, Priority, ThemeId, BRANCH_COLOR_NAMES};

// Deterministic Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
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
pub const ID_OUTLINE_LIST: u32 = 305;
pub const ID_OUTLINE_ROW_BASE: u32 = 310; // 310..324 (up to 15 visible outline rows, parent_id = 305)

pub const ID_DOC_CANVAS: u32 = 400;

pub const ID_HEADING_INSPECTOR: u32 = 500;
pub const ID_INPUT_LABEL: u32 = 501;
pub const ID_INPUT_NOTE: u32 = 502;
pub const ID_PRIORITY_BASE: u32 = 510; // 510..513 (None, P1, P2, P3)
pub const ID_PROGRESS_BASE: u32 = 520; // 520..523 (-25%, +25%, Done, 0%)
pub const ID_SLIDER_PROGRESS: u32 = 524;
pub const ID_COLOR_BASE: u32 = 530; // 530..535 (6 branch palette colors)
pub const ID_THEME_BASE: u32 = 540; // 540..544 (5 visual themes)
pub const ID_CHK_FOLD: u32 = 550;

pub const ID_LABEL_STATUS: u32 = 600;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "layout",
        args: "<radial|logic|org|fishbone>",
        summary: "Switch layout engine",
    },
    CommandSpec {
        verb: "theme",
        args: "<neon|ocean|mint|paper|amber|cycle>",
        summary: "Set or cycle theme",
    },
    CommandSpec {
        verb: "node.select",
        args: "<id|root|parent|next|prev>",
        summary: "Select topic node",
    },
    CommandSpec {
        verb: "node.add_child",
        args: "[label]",
        summary: "Add child topic",
    },
    CommandSpec {
        verb: "node.add_sibling",
        args: "[label]",
        summary: "Add sibling topic",
    },
    CommandSpec {
        verb: "node.label",
        args: "<TEXT>",
        summary: "Rename selected topic",
    },
    CommandSpec {
        verb: "node.note",
        args: "<TEXT>",
        summary: "Set topic note text",
    },
    CommandSpec {
        verb: "node.priority",
        args: "<none|p1|p2|p3>",
        summary: "Set priority badge",
    },
    CommandSpec {
        verb: "node.progress",
        args: "<+N|-N|=N|0..100|done>",
        summary: "Set topic progress %",
    },
    CommandSpec {
        verb: "node.color",
        args: "<0..5|cyan|violet|emerald|amber|rose|sky>",
        summary: "Set branch color",
    },
    CommandSpec {
        verb: "node.fold",
        args: "[on|off|toggle]",
        summary: "Fold/unfold subtree",
    },
    CommandSpec {
        verb: "node.delete",
        args: "",
        summary: "Delete selected subtree",
    },
    CommandSpec {
        verb: "node.move",
        args: "<up|down>",
        summary: "Reorder sibling branch",
    },
    CommandSpec {
        verb: "expand_all",
        args: "",
        summary: "Expand all branches",
    },
    CommandSpec {
        verb: "collapse_all",
        args: "",
        summary: "Collapse top branches",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|in|out|fit>",
        summary: "Adjust or fit zoom",
    },
    CommandSpec {
        verb: "pan",
        args: "<up|down|left|right|reset|dx=N dy=N>",
        summary: "Pan canvas viewport",
    },
    CommandSpec {
        verb: "outline.scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll outline list",
    },
    CommandSpec {
        verb: "search",
        args: "<query|next|clear>",
        summary: "Search topics or jump",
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
        verb: "path",
        args: "<file_path>",
        summary: "Set .mind.json path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .mind.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .mind.json",
    },
    CommandSpec {
        verb: "import_opml",
        args: "",
        summary: "Import OPML 2.0 XML",
    },
    CommandSpec {
        verb: "export",
        args: "<opml|mermaid|svg|png|pdf>",
        summary: "Export diagram format",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh mindmap status",
    },
];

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

/// Merge entries recorded on a temporary domain logger back into the main `SemanticLogger`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for MindStudio Pro.
pub fn schema_json(state: &MindStudioState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("mindstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(state: &MindStudioState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} | {} nodes | {}% | sel:#{} | {}",
        state.map.layout.short_label(),
        state.map.theme.short_name(),
        state.map.node_count(),
        state.zoom_pct,
        state.selected_id,
        state.status_msg
    );
    t.app_control(
        Rect::from_xywh(0, 0, WIN_W as i32, 32),
        "MindStudio Control",
        &ctl_summary,
    );

    // Ribbon 1 (12 interactive controls)
    t.button(ID_BTN_SAVE, UiLayout::ribbon1_rect(Ribbon1Btn::Save), "Save JSON", true, false);
    t.button(ID_BTN_LOAD, UiLayout::ribbon1_rect(Ribbon1Btn::Load), "Load JSON", true, false);
    t.button(
        ID_BTN_IMPORT_OPML,
        UiLayout::ribbon1_rect(Ribbon1Btn::ImportOpml),
        "Import OPML",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_OPML,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportOpml),
        "Export OPML",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_MERMAID,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportMermaid),
        "Export Mermaid",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_SVG,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportSvg),
        "Export SVG",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_PNG,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportPng),
        "Export PNG",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_PDF,
        UiLayout::ribbon1_rect(Ribbon1Btn::ExportPdf),
        "Export PDF",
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
        "Project Path",
        &state.path_input,
        state.focus == FocusTarget::PathInput,
    );
    t.push(
        ID_BTN_CYCLE_THEME,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        UiLayout::ribbon1_rect(Ribbon1Btn::CycleTheme),
        &format!("Theme: {}", state.map.theme.short_name()),
        state.map.theme.display_name(),
    );

    // Ribbon 2 (16 interactive controls)
    t.tab(
        ID_TAB_RADIAL,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutRadial),
        "Layout: Radial",
        state.map.layout == LayoutMode::Radial,
        false,
    );
    t.tab(
        ID_TAB_LOGIC,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutLogic),
        "Layout: Logic",
        state.map.layout == LayoutMode::LogicRight,
        false,
    );
    t.tab(
        ID_TAB_ORG,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutOrg),
        "Layout: Org",
        state.map.layout == LayoutMode::OrgDown,
        false,
    );
    t.tab(
        ID_TAB_FISHBONE,
        UiLayout::ribbon2_rect(Ribbon2Btn::LayoutFishbone),
        "Layout: Fishbone",
        state.map.layout == LayoutMode::Fishbone,
        false,
    );
    t.button(
        ID_BTN_ADD_CHILD,
        UiLayout::ribbon2_rect(Ribbon2Btn::AddChild),
        "Add Child",
        true,
        false,
    );
    t.button(
        ID_BTN_ADD_SIBLING,
        UiLayout::ribbon2_rect(Ribbon2Btn::AddSibling),
        "Add Sibling",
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
    let mut fold_st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if sel_has_children {
        fold_st |= ST_ENABLED;
    }
    if sel_collapsed {
        fold_st |= ST_SELECTED;
    }
    t.push(
        ID_BTN_FOLD,
        Role::Button,
        fold_st,
        UiLayout::ribbon2_rect(Ribbon2Btn::Fold),
        "Toggle Fold",
        if sel_collapsed { "Folded" } else { "Expanded" },
    );
    t.button(
        ID_BTN_DELETE,
        UiLayout::ribbon2_rect(Ribbon2Btn::Delete),
        "Delete Subtree",
        state.selected_id != state.map.root_id,
        false,
    );
    t.button(
        ID_BTN_MOVE_UP,
        UiLayout::ribbon2_rect(Ribbon2Btn::MoveUp),
        "Move Up",
        state.selected_id != state.map.root_id,
        false,
    );
    t.button(
        ID_BTN_MOVE_DOWN,
        UiLayout::ribbon2_rect(Ribbon2Btn::MoveDown),
        "Move Down",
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
    let zoom_val = format!("{}%", state.zoom_pct);
    t.push(
        ID_BTN_FIT,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        UiLayout::ribbon2_rect(Ribbon2Btn::Fit),
        "Zoom / Fit",
        &zoom_val,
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
        "Next Match",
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

    // Left Outline Panel (header + 2 buttons + ScrollArea + up to 15 parented outline rows)
    t.heading(
        ID_HEADING_OUTLINE,
        UiLayout::outline_header(),
        &format!("Outline ({})", state.map.node_count()),
    );
    t.button(
        ID_BTN_EXPAND_ALL,
        UiLayout::outline_expand_btn(),
        "Expand All",
        true,
        false,
    );
    t.button(
        ID_BTN_COLLAPSE_ALL,
        UiLayout::outline_collapse_btn(),
        "Collapse All",
        true,
        false,
    );
    let outline = state.visible_outline();
    let max_scroll = outline.len().saturating_sub(MAX_VIS_OUTLINE);
    let scroll = state.outline_scroll.min(max_scroll);
    let end = (scroll + MAX_VIS_OUTLINE).min(outline.len());
    let outline_val = format!("{} topics (rows {}-{})", outline.len(), scroll + 1, end);
    let outline_rect = Rect::new(10, 128, 180, 566);
    t.scrollarea(ID_OUTLINE_LIST, outline_rect, "Topic Outline", &outline_val);

    for (vis, row) in outline[scroll..end].iter().enumerate() {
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
            t.list_item_in(
                ID_OUTLINE_ROW_BASE + vis as u32,
                ID_OUTLINE_LIST,
                UiLayout::outline_row_rect(vis),
                &format!("#{} {}", node.id, node.label),
                &meta,
                row.id == state.selected_id,
            );
        }
    }

    // Center Mindmap Interactive Canvas (Role::Canvas with CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL | CAP_ADJUST)
    let canvas_val = format!(
        "{} | {} | {}% | {} nodes | avg {}%",
        state.map.layout.short_label(),
        state.map.theme.short_name(),
        state.zoom_pct,
        state.map.node_count(),
        state.map.average_progress()
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_ADJUST;
    if state.focus == FocusTarget::Canvas {
        canvas_st |= ST_FOCUSED;
    }
    t.push(
        ID_DOC_CANVAS,
        Role::Canvas,
        canvas_st,
        UiLayout::canvas_rect(),
        "Mindmap Canvas",
        &canvas_val,
    );

    // Right Node Inspector
    let sel_node = state.map.node(state.selected_id);
    t.heading(
        ID_HEADING_INSPECTOR,
        UiLayout::inspector_header(),
        &format!("Inspector (#{})", state.selected_id),
    );
    t.textbox(
        ID_INPUT_LABEL,
        UiLayout::label_input_rect(),
        "Topic Label",
        sel_node.map(|n| n.label.as_str()).unwrap_or(""),
        state.focus == FocusTarget::LabelInput,
    );
    t.textbox(
        ID_INPUT_NOTE,
        UiLayout::note_input_rect(),
        "Topic Note",
        sel_node.map(|n| n.note.as_str()).unwrap_or(""),
        state.focus == FocusTarget::NoteInput,
    );

    let sel_prio = sel_node.map(|n| n.priority).unwrap_or(Priority::None);
    for (idx, p) in Priority::ALL.iter().enumerate() {
        t.button(
            ID_PRIORITY_BASE + idx as u32,
            UiLayout::priority_btn_rect(*p),
            &format!("Priority {}", p.label()),
            true,
            sel_prio == *p,
        );
    }

    let sel_prog = sel_node.map(|n| n.progress).unwrap_or(0);
    let prog_val = format!("{}%", sel_prog);
    t.slider(
        ID_SLIDER_PROGRESS,
        UiLayout::progress_bar_rect(),
        "Topic Progress",
        &prog_val,
        true,
        false,
    );
    let prog_labels = ["Prog -25%", "Prog +25%", "Toggle Done", "Prog 0%"];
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
            &format!("Color {}", BRANCH_COLOR_NAMES[ci as usize]),
            true,
            sel_col == ci,
        );
    }

    for (idx, th) in ThemeId::ALL.iter().enumerate() {
        t.button(
            ID_THEME_BASE + idx as u32,
            UiLayout::theme_btn_rect(*th),
            &format!("Theme {}", th.short_name()),
            true,
            state.map.theme == *th,
        );
    }

    t.checkbox(
        ID_CHK_FOLD,
        UiLayout::inspector_fold_checkbox(),
        "Fold Subtree",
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

fn parse_layout_arg(s: &str) -> Option<LayoutMode> {
    let t = s.trim();
    if verb_eq(t, "radial") || verb_eq(t, "mindmap") || t == "0" {
        Some(LayoutMode::Radial)
    } else if verb_eq(t, "logic") || verb_eq(t, "logic_right") || t == "1" {
        Some(LayoutMode::LogicRight)
    } else if verb_eq(t, "org") || verb_eq(t, "org_down") || t == "2" {
        Some(LayoutMode::OrgDown)
    } else if verb_eq(t, "fishbone") || verb_eq(t, "ishikawa") || t == "3" {
        Some(LayoutMode::Fishbone)
    } else {
        None
    }
}

fn parse_theme_arg(s: &str) -> Option<ThemeId> {
    let t = s.trim();
    if verb_eq(t, "neon") || verb_eq(t, "midnight") || verb_eq(t, "midnight_neon") || t == "0" {
        Some(ThemeId::MidnightNeon)
    } else if verb_eq(t, "ocean") || verb_eq(t, "slate") || verb_eq(t, "ocean_slate") || t == "1" {
        Some(ThemeId::OceanSlate)
    } else if verb_eq(t, "mint") || verb_eq(t, "forest") || verb_eq(t, "forest_mint") || t == "2" {
        Some(ThemeId::ForestMint)
    } else if verb_eq(t, "paper") || verb_eq(t, "light") || verb_eq(t, "paper_light") || t == "3" {
        Some(ThemeId::PaperLight)
    } else if verb_eq(t, "amber") || verb_eq(t, "warm") || verb_eq(t, "warm_amber") || t == "4" {
        Some(ThemeId::WarmAmber)
    } else {
        None
    }
}

fn parse_color_idx(s: &str) -> Option<u8> {
    let t = s.trim();
    if let Ok(n) = t.parse::<u8>() {
        return (n < 6).then_some(n);
    }
    if verb_eq(t, "cyan") {
        Some(0)
    } else if verb_eq(t, "violet") || verb_eq(t, "purple") {
        Some(1)
    } else if verb_eq(t, "emerald") || verb_eq(t, "green") {
        Some(2)
    } else if verb_eq(t, "amber") || verb_eq(t, "yellow") {
        Some(3)
    } else if verb_eq(t, "rose") || verb_eq(t, "red") {
        Some(4)
    } else if verb_eq(t, "sky") || verb_eq(t, "blue") {
        Some(5)
    } else {
        None
    }
}

fn parse_priority_arg(s: &str) -> Option<Priority> {
    let t = s.trim();
    if verb_eq(t, "none") || t == "0" {
        Some(Priority::None)
    } else if verb_eq(t, "p1") || t == "1" {
        Some(Priority::P1)
    } else if verb_eq(t, "p2") || t == "2" {
        Some(Priority::P2)
    } else if verb_eq(t, "p3") || t == "3" {
        Some(Priority::P3)
    } else {
        None
    }
}

fn handle_zoom_arg(state: &mut MindStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        state.fit_view();
        state.set_status("Fitted canvas to view", false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") {
        state.zoom_step(15);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        state.zoom_step(-15);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, state.zoom_pct, 15, 25, 200) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_zoom_pct(next);
    SemanticOutcome::Ok
}

fn handle_progress_arg(state: &mut MindStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "done") {
        state.set_selected_progress(100);
        return SemanticOutcome::Ok;
    }
    let cur = state
        .map
        .node(state.selected_id)
        .map(|n| n.progress as i32)
        .unwrap_or(0);
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, cur, 25, 0, 100) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_selected_progress(next as u8);
    SemanticOutcome::Ok
}

fn handle_outline_scroll(state: &mut MindStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = state.visible_outline().len();
    let max_s = total.saturating_sub(MAX_VIS_OUTLINE);
    if verb_eq(s, "up") {
        state.outline_scroll = state.outline_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.outline_scroll = (state.outline_scroll + 1).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.outline_scroll = state.outline_scroll.saturating_sub(MAX_VIS_OUTLINE);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.outline_scroll = (state.outline_scroll + MAX_VIS_OUTLINE).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.outline_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.outline_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, state.outline_scroll as i32, 1, 0, max_s as i32) {
        state.outline_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Outline scroll {}/{}", state.outline_scroll, max_s), false);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(state: &mut MindStudioState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        state.pan_by(0, 60);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        state.pan_by(0, -60);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        state.pan_by(60, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        state.pan_by(-60, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.pan_by(0, 160);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.pan_by(0, -160);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "fit") || verb_eq(s, "home") {
        state.fit_view();
        state.set_status("Fitted canvas to view", false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        state.zoom_step(15);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        state.zoom_step(-15);
        return SemanticOutcome::Ok;
    }
    if parse_kv_arg(s, "dx").is_some() || parse_kv_arg(s, "dy").is_some() {
        let dx = match parse_kv_arg(s, "dx") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match parse_kv_arg(s, "dy") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        state.pan_by(dx, dy);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against MindStudio Pro state.
pub fn execute_command(
    state: &mut MindStudioState,
    raw: &str,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "layout") {
        let Some(mode) = parse_layout_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_layout_mode(mode);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") || verb_eq(a, "next") {
            state.cycle_theme();
            return SemanticOutcome::Ok;
        }
        let Some(th) = parse_theme_arg(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_theme(th);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.select") || verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "root") {
            state.select_node(state.map.root_id, true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "parent") {
            if let Some(pid) = state.map.node(state.selected_id).and_then(|n| n.parent_id) {
                state.select_node(pid, true);
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "next") {
            state.select_outline_step(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            state.select_outline_step(-1);
            return SemanticOutcome::Ok;
        }
        let id_s = parse_kv_arg(a, "id").unwrap_or(a);
        let Ok(id) = id_s.parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.select_node(id, true) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }
    if verb_eq(verb, "node.add_child") || verb_eq(verb, "add_child") {
        let lbl = args.trim();
        let opt = if lbl.is_empty() { None } else { Some(lbl) };
        return if state.add_child(opt).is_some() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "node.add_sibling") || verb_eq(verb, "add_sibling") {
        let lbl = args.trim();
        let opt = if lbl.is_empty() { None } else { Some(lbl) };
        return if state.add_sibling(opt).is_some() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "node.label") || verb_eq(verb, "label") {
        if args.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_selected_label(args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.note") || verb_eq(verb, "note") {
        state.set_selected_note(args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.priority") || verb_eq(verb, "priority") {
        let Some(p) = parse_priority_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_selected_priority(p);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.progress") || verb_eq(verb, "progress") {
        return handle_progress_arg(state, args);
    }
    if verb_eq(verb, "node.color") || verb_eq(verb, "color") {
        let Some(ci) = parse_color_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_selected_branch_color(ci);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.fold") || verb_eq(verb, "fold") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_fold(state.selected_id);
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            state.set_fold(state.selected_id, true);
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            state.set_fold(state.selected_id, false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.delete") || verb_eq(verb, "delete") {
        state.delete_selected_subtree();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "node.move") || verb_eq(verb, "move") {
        let a = args.trim();
        if verb_eq(a, "up") {
            state.reorder_selected(true);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "down") {
            state.reorder_selected(false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "expand_all") {
        state.expand_all();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "collapse_all") {
        state.collapse_all();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "zoom") {
        return handle_zoom_arg(state, args);
    }
    if verb_eq(verb, "pan") {
        return handle_canvas_scroll(state, args);
    }
    if verb_eq(verb, "outline.scroll") {
        return handle_outline_scroll(state, args);
    }
    if verb_eq(verb, "search") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "clear") {
            state.clear_search();
        } else if verb_eq(a, "next") {
            state.jump_next_search_match();
        } else {
            state.set_search_query(a);
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.path_input = crate::model::sanitize_single_line(p, 128);
        state.set_status(format!("Project path -> {}", state.path_input), false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        fx.save_project = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        fx.load_project = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "import_opml") {
        fx.import_opml = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export") {
        let a = args.trim();
        if verb_eq(a, "opml") {
            fx.export_opml = true;
        } else if verb_eq(a, "mermaid") || verb_eq(a, "mmd") {
            fx.export_mermaid = true;
        } else if verb_eq(a, "svg") {
            fx.export_svg = true;
        } else if verb_eq(a, "png") {
            fx.export_png = true;
        } else if verb_eq(a, "pdf") {
            fx.export_pdf = true;
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_opml") {
        fx.export_opml = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_mermaid") {
        fx.export_mermaid = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_svg") {
        fx.export_svg = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_png") {
        fx.export_png = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export_pdf") {
        fx.export_pdf = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        state.set_status(
            "Cmds: layout theme node.* expand_all collapse_all zoom pan outline.scroll search undo/redo save load export",
            false,
        );
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "mindstudio", "listed commands");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        let msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        state.set_status(msg.clone(), false);
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "schema", "mindstudio", &msg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let sel_lbl = state
            .map
            .node(state.selected_id)
            .map(|n| n.label.clone())
            .unwrap_or_default();
        let msg = format!(
            "{} | {} | {} nodes | sel:#{} '{}' | {}% | avg {}%",
            state.map.layout.short_label(),
            state.map.theme.short_name(),
            state.map.node_count(),
            state.selected_id,
            sel_lbl,
            state.zoom_pct,
            state.map.average_progress()
        );
        state.set_status(msg.clone(), false);
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "mindstudio", &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut MindStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, fx)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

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
        ID_TAB_RADIAL => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.set_layout_mode(LayoutMode::Radial);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_LOGIC => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.set_layout_mode(LayoutMode::LogicRight);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_ORG => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.set_layout_mode(LayoutMode::OrgDown);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_FISHBONE => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.set_layout_mode(LayoutMode::Fishbone);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            if matches!(action, SemanticAction::Invoke) {
                state.zoom_step(-15);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_BTN_FIT => match action {
            SemanticAction::Invoke => {
                state.fit_view();
                state.set_status("Fitted canvas to view", false);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ZOOM_IN => {
            if matches!(action, SemanticAction::Invoke) {
                state.zoom_step(15);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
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
        ID_OUTLINE_LIST => match action {
            SemanticAction::Scroll(arg) => handle_outline_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_DOC_CANVAS => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focus = FocusTarget::Canvas;
                execute_command(state, cmd, fx)
            }
            SemanticAction::Scroll(arg) => {
                state.focus = FocusTarget::Canvas;
                handle_canvas_scroll(state, arg)
            }
            SemanticAction::Adjust(arg) => {
                state.focus = FocusTarget::Canvas;
                handle_zoom_arg(state, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        ID_SLIDER_PROGRESS => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_progress_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_OUTLINE_ROW_BASE..ID_OUTLINE_ROW_BASE + MAX_VIS_OUTLINE as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_outline_scroll(state, arg);
            }
            let vis = (id - ID_OUTLINE_ROW_BASE) as usize;
            let outline = state.visible_outline();
            let max_s = outline.len().saturating_sub(MAX_VIS_OUTLINE);
            let idx = state.outline_scroll.min(max_s) + vis;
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
