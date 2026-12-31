//! Pure integer layout geometry and hit-testing for WikiNote.
//! Compiles on both host (`cargo test`) and `x86_64-unknown-none`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 568;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_Y: i32 = TITLEBAR_H;
pub const TOOLBAR_H: i32 = 40;
pub const CONTENT_TOP: i32 = 78;
pub const CONTENT_BOT: i32 = 538;
pub const STATUS_TOP: i32 = 542;
pub const STATUS_BOT: i32 = (WIN_H as i32) - 1;

pub const SIDEBAR_VISIBLE_NOTES: usize = 8;
pub const SIDEBAR_VISIBLE_TAGS: usize = 8;
pub const INSPECTOR_VISIBLE_BACKLINKS: usize = 5;
pub const INSPECTOR_VISIBLE_OUTGOING: usize = 5;
pub const INSPECTOR_VISIBLE_OUTLINE: usize = 4;

pub const EDITOR_LINE_H: i32 = 18;
pub const EDITOR_GUTTER_W: i32 = 26;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Split,
    Edit,
    Preview,
    Graph,
}

impl ViewMode {
    pub const ALL: [Self; 4] = [Self::Split, Self::Edit, Self::Preview, Self::Graph];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Split => "Split",
            Self::Edit => "Edit",
            Self::Preview => "Preview",
            Self::Graph => "Graph",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Split => 0,
            Self::Edit => 1,
            Self::Preview => 2,
            Self::Graph => 3,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Edit,
            2 => Self::Preview,
            3 => Self::Graph,
            _ => Self::Split,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickInsert {
    Heading2,
    Bold,
    WikiLink,
    Task,
    Tag,
}

impl QuickInsert {
    pub const ALL: [Self; 5] = [
        Self::Heading2,
        Self::Bold,
        Self::WikiLink,
        Self::Task,
        Self::Tag,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Heading2 => "H2",
            Self::Bold => "Bold",
            Self::WikiLink => "[[ ]]",
            Self::Task => "[ ]",
            Self::Tag => "#Tag",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    NavBack,
    NavForward,
    NewNote,
    SaveNote,
    PinNote,
    DeleteNote,
    ViewTab(ViewMode),
    QuickInsert(QuickInsert),
    SearchInput,
    SearchClear,
    NoteRow(usize),
    TagClear,
    TagPill(usize),
    TitleInput,
    Undo,
    Redo,
    EditorBody,
    PreviewBody,
    GraphCanvas,
    GraphOpenSelected,
    BacklinkRow(usize),
    OutgoingRow(usize),
    OutlineRow(usize),
}

// ============================================================================
// Top Toolbar Geometry
// ============================================================================

pub const fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

pub const fn toolbar_rect() -> Rect {
    Rect::new(1, TOOLBAR_Y, (WIN_W as i32) - 1, TOOLBAR_Y + TOOLBAR_H)
}

pub const fn nav_back_rect() -> Rect {
    Rect::from_xywh(10, 39, 24, 26)
}

pub const fn nav_forward_rect() -> Rect {
    Rect::from_xywh(38, 39, 24, 26)
}

pub const fn new_note_rect() -> Rect {
    Rect::from_xywh(70, 39, 60, 26)
}

pub const fn save_note_rect() -> Rect {
    Rect::from_xywh(136, 39, 54, 26)
}

pub const fn pin_note_rect() -> Rect {
    Rect::from_xywh(196, 39, 48, 26)
}

pub const fn delete_note_rect() -> Rect {
    Rect::from_xywh(250, 39, 44, 26)
}

pub const fn view_tab_rect(mode: ViewMode) -> Rect {
    let x = 314 + (mode.index() as i32) * 70;
    Rect::from_xywh(x, 39, 66, 26)
}

pub const fn quick_insert_rect(kind: QuickInsert) -> Rect {
    match kind {
        QuickInsert::Heading2 => Rect::from_xywh(610, 39, 34, 26),
        QuickInsert::Bold => Rect::from_xywh(648, 39, 42, 26),
        QuickInsert::WikiLink => Rect::from_xywh(694, 39, 46, 26),
        QuickInsert::Task => Rect::from_xywh(744, 39, 38, 26),
        QuickInsert::Tag => Rect::from_xywh(786, 39, 44, 26),
    }
}

// ============================================================================
// Left Sidebar Geometry (Notes + Tags + Vault Stats)
// ============================================================================

pub const fn sidebar_rect() -> Rect {
    Rect::new(8, CONTENT_TOP, 188, CONTENT_BOT)
}

pub const fn search_input_rect() -> Rect {
    Rect::from_xywh(14, 84, 168, 26)
}

pub const fn search_input_semantic_rect(has_clear: bool) -> Rect {
    if has_clear {
        Rect::from_xywh(14, 84, 146, 26)
    } else {
        search_input_rect()
    }
}

pub const fn search_clear_rect() -> Rect {
    Rect::from_xywh(162, 86, 18, 22)
}

pub const fn notes_header_rect() -> Rect {
    Rect::new(14, 114, 182, 132)
}

pub const fn notes_list_rect() -> Rect {
    Rect::from_xywh(14, 134, 168, (SIDEBAR_VISIBLE_NOTES as i32) * 30 - 3)
}

pub const fn note_row_rect(row: usize) -> Rect {
    Rect::from_xywh(14, 134 + (row as i32) * 30, 168, 27)
}

pub const fn tag_clear_rect() -> Rect {
    Rect::from_xywh(136, 381, 46, 17)
}

pub const fn tags_list_rect() -> Rect {
    Rect::from_xywh(14, 400, 168, 4 * 24 - 4)
}

pub const fn tag_pill_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    let x = if col == 0 { 14 } else { 100 };
    let w = if col == 0 { 81 } else { 82 };
    Rect::from_xywh(x, 400 + row * 24, w, 20)
}

pub const fn sidebar_stats_rect() -> Rect {
    Rect::new(14, 498, 182, 532)
}

// ============================================================================
// Center Workspace Geometry (Split / Edit / Preview / Graph)
// ============================================================================

pub const fn center_panel_rect() -> Rect {
    Rect::new(194, CONTENT_TOP, 660, CONTENT_BOT)
}

pub const fn note_header_rect() -> Rect {
    Rect::new(196, 80, 658, 112)
}

pub const fn title_input_rect() -> Rect {
    Rect::from_xywh(202, 84, 254, 24)
}

pub const fn active_file_rect() -> Rect {
    Rect::new(462, 84, 558, 108)
}

pub const fn undo_rect() -> Rect {
    Rect::from_xywh(562, 84, 44, 24)
}

pub const fn redo_rect() -> Rect {
    Rect::from_xywh(610, 84, 44, 24)
}

pub const fn editor_pane_rect(mode: ViewMode) -> Rect {
    match mode {
        ViewMode::Split => Rect::new(196, 116, 424, 534),
        ViewMode::Edit => Rect::new(196, 116, 658, 534),
        _ => Rect::EMPTY,
    }
}

pub const fn editor_text_rect(mode: ViewMode) -> Rect {
    let pane = editor_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.left + 2, pane.top + 20, pane.right - 2, pane.bottom - 2)
    }
}

pub const fn editor_doc_rect(mode: ViewMode) -> Rect {
    let pane = editor_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.left, pane.top, pane.right - 8, pane.bottom)
    }
}

pub const fn editor_scrollbar_rect(mode: ViewMode) -> Rect {
    let pane = editor_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.right - 6, pane.top + 20, pane.right - 1, pane.bottom - 2)
    }
}

pub const fn preview_pane_rect(mode: ViewMode) -> Rect {
    match mode {
        ViewMode::Split => Rect::new(430, 116, 658, 534),
        ViewMode::Preview => Rect::new(196, 116, 658, 534),
        _ => Rect::EMPTY,
    }
}

pub const fn preview_body_rect(mode: ViewMode) -> Rect {
    let pane = preview_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.left + 4, pane.top + 20, pane.right - 4, pane.bottom - 6)
    }
}

pub const fn preview_scroll_rect(mode: ViewMode) -> Rect {
    let pane = preview_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.left, pane.top, pane.right - 8, pane.bottom)
    }
}

pub const fn preview_scrollbar_rect(mode: ViewMode) -> Rect {
    let pane = preview_pane_rect(mode);
    if pane.is_empty() {
        Rect::EMPTY
    } else {
        Rect::new(pane.right - 6, pane.top + 20, pane.right - 1, pane.bottom - 2)
    }
}

pub const fn graph_stat_card_rect(idx: usize) -> Rect {
    let x = 202 + (idx as i32) * 114;
    Rect::from_xywh(x, 84, 108, 50)
}

pub const fn graph_canvas_rect() -> Rect {
    Rect::new(202, 140, 652, 466)
}

pub const fn graph_footer_rect() -> Rect {
    Rect::new(202, 472, 652, 532)
}

pub const fn graph_footer_info_rect() -> Rect {
    Rect::new(202, 472, 532, 532)
}

pub const fn graph_open_selected_rect() -> Rect {
    Rect::from_xywh(536, 488, 108, 28)
}

// ============================================================================
// Right Inspector Geometry (Backlinks + Outgoing Links + Outline & Stats)
// ============================================================================

pub const fn inspector_rect() -> Rect {
    Rect::new(666, CONTENT_TOP, 832, CONTENT_BOT)
}

pub const fn backlinks_list_rect() -> Rect {
    Rect::from_xywh(
        672,
        101,
        154,
        (INSPECTOR_VISIBLE_BACKLINKS as i32) * 24 - 2,
    )
}

pub const fn backlink_row_rect(row: usize) -> Rect {
    Rect::from_xywh(672, 101 + (row as i32) * 24, 154, 22)
}

pub const fn outgoing_list_rect() -> Rect {
    Rect::from_xywh(
        672,
        247,
        154,
        (INSPECTOR_VISIBLE_OUTGOING as i32) * 24 - 2,
    )
}

pub const fn outgoing_row_rect(row: usize) -> Rect {
    Rect::from_xywh(672, 247 + (row as i32) * 24, 154, 22)
}

pub const fn outline_list_rect() -> Rect {
    Rect::from_xywh(
        672,
        393,
        154,
        (INSPECTOR_VISIBLE_OUTLINE as i32) * 21 - 2,
    )
}

pub const fn outline_row_rect(row: usize) -> Rect {
    Rect::from_xywh(672, 393 + (row as i32) * 21, 154, 19)
}

pub const fn inspector_stats_rect() -> Rect {
    Rect::new(672, 488, 826, 532)
}

// ============================================================================
// Status Bar
// ============================================================================

pub const fn status_rect() -> Rect {
    Rect::new(1, STATUS_TOP, (WIN_W as i32) - 1, STATUS_BOT)
}

// ============================================================================
// Unified Hit-Testing
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub fn hit_test(
    x: i32,
    y: i32,
    mode: ViewMode,
    has_search_query: bool,
    has_tag_filter: bool,
    visible_notes: usize,
    visible_tags: usize,
    visible_backlinks: usize,
    visible_outgoing: usize,
    visible_outline: usize,
) -> Option<HitTarget> {
    // Top toolbar
    if nav_back_rect().contains_point(x, y) {
        return Some(HitTarget::NavBack);
    }
    if nav_forward_rect().contains_point(x, y) {
        return Some(HitTarget::NavForward);
    }
    if new_note_rect().contains_point(x, y) {
        return Some(HitTarget::NewNote);
    }
    if save_note_rect().contains_point(x, y) {
        return Some(HitTarget::SaveNote);
    }
    if pin_note_rect().contains_point(x, y) {
        return Some(HitTarget::PinNote);
    }
    if delete_note_rect().contains_point(x, y) {
        return Some(HitTarget::DeleteNote);
    }
    for tab in ViewMode::ALL {
        if view_tab_rect(tab).contains_point(x, y) {
            return Some(HitTarget::ViewTab(tab));
        }
    }
    for ins in QuickInsert::ALL {
        if quick_insert_rect(ins).contains_point(x, y) {
            return Some(HitTarget::QuickInsert(ins));
        }
    }

    // Left sidebar
    if has_search_query && search_clear_rect().contains_point(x, y) {
        return Some(HitTarget::SearchClear);
    }
    if search_input_rect().contains_point(x, y) {
        return Some(HitTarget::SearchInput);
    }
    for row in 0..visible_notes.min(SIDEBAR_VISIBLE_NOTES) {
        if note_row_rect(row).contains_point(x, y) {
            return Some(HitTarget::NoteRow(row));
        }
    }
    if has_tag_filter && tag_clear_rect().contains_point(x, y) {
        return Some(HitTarget::TagClear);
    }
    for idx in 0..visible_tags.min(SIDEBAR_VISIBLE_TAGS) {
        if tag_pill_rect(idx).contains_point(x, y) {
            return Some(HitTarget::TagPill(idx));
        }
    }

    // Center workspace
    if mode == ViewMode::Graph {
        if graph_open_selected_rect().contains_point(x, y) {
            return Some(HitTarget::GraphOpenSelected);
        }
        if graph_canvas_rect().contains_point(x, y) {
            return Some(HitTarget::GraphCanvas);
        }
    } else {
        if title_input_rect().contains_point(x, y) {
            return Some(HitTarget::TitleInput);
        }
        if undo_rect().contains_point(x, y) {
            return Some(HitTarget::Undo);
        }
        if redo_rect().contains_point(x, y) {
            return Some(HitTarget::Redo);
        }
        if editor_pane_rect(mode).contains_point(x, y) {
            return Some(HitTarget::EditorBody);
        }
        if preview_pane_rect(mode).contains_point(x, y) {
            return Some(HitTarget::PreviewBody);
        }
    }

    // Right inspector
    for row in 0..visible_backlinks.min(INSPECTOR_VISIBLE_BACKLINKS) {
        if backlink_row_rect(row).contains_point(x, y) {
            return Some(HitTarget::BacklinkRow(row));
        }
    }
    for row in 0..visible_outgoing.min(INSPECTOR_VISIBLE_OUTGOING) {
        if outgoing_row_rect(row).contains_point(x, y) {
            return Some(HitTarget::OutgoingRow(row));
        }
    }
    for row in 0..visible_outline.min(INSPECTOR_VISIBLE_OUTLINE) {
        if outline_row_rect(row).contains_point(x, y) {
            return Some(HitTarget::OutlineRow(row));
        }
    }

    None
}
